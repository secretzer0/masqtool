use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::pin::Pin;
use std::process::exit;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::Result;
use masq_core::certs::{self, Ca};
use masq_core::model::{Proto, Rule};
use masq_core::{nft, store::Store};
use masq_proto::v1::control_server::{Control, ControlServer};
use masq_proto::v1::enrollment_server::{Enrollment, EnrollmentServer};
use masq_proto::v1::{
    AddRuleRequest, AddRuleResponse, DeleteRuleRequest, DeleteRuleResponse, Desired, EnrollRequest,
    EnrollResponse, ListNodesRequest, ListNodesResponse, ListRulesRequest, ListRulesResponse,
    NodeStatus, ReportRequest, ReportResponse, RuleInfo, WatchRequest,
};
use rand::Rng;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use tonic::transport::{Certificate, Identity, Server, ServerTlsConfig};
use tonic::{Request, Response, Status};

fn epoch() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

fn err<E: std::fmt::Display>(e: E) -> Status {
    Status::internal(e.to_string())
}

fn usage() -> ! {
    eprintln!(
        "usage:\n  masqtoold init <db>\n  masqtoold ca-init <dir>\n  masqtoold enroll-token <db> <node>\n  masqtoold add-rule <db> <node> <tcp|udp|all> <saddr/cidr> <sport|-> <daddr/cidr> <dport|->\n  masqtoold render <db> <node>\n  masqtoold nodes <db>\n  masqtoold serve <db> <cert-dir> [enroll-addr] [control-addr]"
    );
    exit(2);
}

fn port(s: &str) -> Option<u16> {
    if s == "-" {
        None
    } else {
        Some(s.parse().unwrap_or_else(|_| usage()))
    }
}

fn write_secret(path: &str, data: &str) -> Result<()> {
    fs::write(path, data)?;
    let mut p = fs::metadata(path)?.permissions();
    p.set_mode(0o600);
    fs::set_permissions(path, p)?;
    Ok(())
}

fn ca_init(dir: &str) -> Result<()> {
    fs::create_dir_all(dir)?;
    let ca = certs::new_ca()?;
    let server = certs::server_cert(&ca, "masqtoold")?;
    let operator = certs::client_cert(&ca, "operator")?;
    fs::write(format!("{dir}/ca.pem"), &ca.cert_pem)?;
    write_secret(&format!("{dir}/ca.key"), &ca.key_pem)?;
    fs::write(format!("{dir}/server.pem"), &server.cert_pem)?;
    write_secret(&format!("{dir}/server.key"), &server.key_pem)?;
    fs::write(format!("{dir}/operator.pem"), &operator.cert_pem)?;
    write_secret(&format!("{dir}/operator.key"), &operator.key_pem)?;
    println!("wrote ca/server/operator certs to {dir}");
    Ok(())
}

fn enroll_token(db: &str, node: &str) -> Result<()> {
    let s = Store::open(db)?;
    let otp = format!("{:08X}", rand::thread_rng().gen::<u32>());
    s.mint_token(node, &otp, epoch() + 900)?;
    println!("enrollment PIN for {node}: {otp}  (valid 15 minutes)");
    Ok(())
}

struct EnrollSvc {
    db: String,
    ca: Ca,
}

#[tonic::async_trait]
impl Enrollment for EnrollSvc {
    async fn enroll(
        &self,
        req: Request<EnrollRequest>,
    ) -> Result<Response<EnrollResponse>, Status> {
        let r = req.into_inner();
        let s = Store::open(&self.db).map_err(err)?;
        let ok = s.consume_token(&r.otp, &r.node_name, epoch()).map_err(err)?;
        if !ok {
            return Err(Status::permission_denied("invalid or expired otp"));
        }
        s.ensure_node(&r.node_name).map_err(err)?;
        let csr_pem =
            String::from_utf8(r.csr).map_err(|_| Status::invalid_argument("csr not utf-8"))?;
        let cert = certs::sign_csr(&self.ca, &csr_pem)
            .map_err(|e| Status::invalid_argument(format!("bad csr: {e}")))?;
        Ok(Response::new(EnrollResponse {
            cert: cert.into_bytes(),
            ca: self.ca.cert_pem.clone().into_bytes(),
        }))
    }
}

struct ControlSvc {
    db: String,
}

#[tonic::async_trait]
impl Control for ControlSvc {
    type WatchStream = Pin<Box<dyn tokio_stream::Stream<Item = Result<Desired, Status>> + Send>>;

    async fn watch(
        &self,
        req: Request<WatchRequest>,
    ) -> Result<Response<Self::WatchStream>, Status> {
        let r = req.into_inner();
        let db = self.db.clone();
        let node = r.node_name;
        let mut have = r.have_version;
        let (tx, rx) = mpsc::channel(4);
        tokio::spawn(async move {
            loop {
                if let Ok(s) = Store::open(&db) {
                    if let Ok(rs) = s.desired(&node) {
                        if rs.version > have {
                            have = rs.version;
                            let d = Desired {
                                version: rs.version,
                                nft_ruleset: nft::render(&rs),
                            };
                            if tx.send(Ok(d)).await.is_err() {
                                break;
                            }
                        }
                    }
                }
                tokio::time::sleep(Duration::from_secs(3)).await;
            }
        });
        Ok(Response::new(Box::pin(ReceiverStream::new(rx))))
    }

    async fn report(
        &self,
        req: Request<ReportRequest>,
    ) -> Result<Response<ReportResponse>, Status> {
        let r = req.into_inner();
        if let Ok(s) = Store::open(&self.db) {
            let _ = s.set_applied(&r.node_name, r.applied_version, epoch());
        }
        Ok(Response::new(ReportResponse {}))
    }

    async fn list_nodes(
        &self,
        _req: Request<ListNodesRequest>,
    ) -> Result<Response<ListNodesResponse>, Status> {
        let s = Store::open(&self.db).map_err(err)?;
        let rows = s.node_status().map_err(err)?;
        let nodes = rows
            .into_iter()
            .map(|(name, version, applied_version, last_seen)| NodeStatus {
                name,
                version,
                applied_version,
                last_seen,
            })
            .collect();
        Ok(Response::new(ListNodesResponse { nodes }))
    }

    async fn add_rule(
        &self,
        req: Request<AddRuleRequest>,
    ) -> Result<Response<AddRuleResponse>, Status> {
        let r = req.into_inner();
        let proto = Proto::parse(&r.proto).ok_or_else(|| Status::invalid_argument("bad proto"))?;
        let rule = Rule {
            proto,
            saddr: r.saddr,
            sport: r.sport.map(|v| v as u16),
            daddr: r.daddr,
            dport: r.dport.map(|v| v as u16),
        };
        let s = Store::open(&self.db).map_err(err)?;
        let v = s.add_rule(&r.node, &rule).map_err(err)?;
        Ok(Response::new(AddRuleResponse { version: v }))
    }

    async fn list_rules(
        &self,
        req: Request<ListRulesRequest>,
    ) -> Result<Response<ListRulesResponse>, Status> {
        let r = req.into_inner();
        let s = Store::open(&self.db).map_err(err)?;
        let rules = s
            .list_rules(&r.node)
            .map_err(err)?
            .into_iter()
            .map(|(id, rule)| RuleInfo {
                id,
                proto: rule.proto.as_str().to_string(),
                saddr: rule.saddr,
                sport: rule.sport.map(|v| v as u32),
                daddr: rule.daddr,
                dport: rule.dport.map(|v| v as u32),
            })
            .collect();
        Ok(Response::new(ListRulesResponse { rules }))
    }

    async fn delete_rule(
        &self,
        req: Request<DeleteRuleRequest>,
    ) -> Result<Response<DeleteRuleResponse>, Status> {
        let r = req.into_inner();
        let s = Store::open(&self.db).map_err(err)?;
        let v = s.delete_rule(r.id).map_err(err)?;
        Ok(Response::new(DeleteRuleResponse { version: v }))
    }
}

async fn serve(db: String, dir: String, enroll_addr: String, control_addr: String) -> Result<()> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let ca_pem = fs::read_to_string(format!("{dir}/ca.pem"))?;
    let ca_key = fs::read_to_string(format!("{dir}/ca.key"))?;
    let srv_cert = fs::read_to_string(format!("{dir}/server.pem"))?;
    let srv_key = fs::read_to_string(format!("{dir}/server.key"))?;
    let ca = Ca {
        cert_pem: ca_pem.clone(),
        key_pem: ca_key,
    };

    let identity = Identity::from_pem(srv_cert.as_bytes(), srv_key.as_bytes());
    let enroll_tls = ServerTlsConfig::new().identity(identity.clone());
    let control_tls = ServerTlsConfig::new()
        .identity(identity)
        .client_ca_root(Certificate::from_pem(ca_pem.as_bytes()));

    let esvc = EnrollSvc {
        db: db.clone(),
        ca,
    };
    let csvc = ControlSvc { db };

    let e_addr = enroll_addr.parse()?;
    let c_addr = control_addr.parse()?;

    println!("masqtoold: enroll {enroll_addr} (server-TLS), control {control_addr} (mTLS)");
    let e = Server::builder()
        .tls_config(enroll_tls)?
        .add_service(EnrollmentServer::new(esvc))
        .serve(e_addr);
    let c = Server::builder()
        .tls_config(control_tls)?
        .add_service(ControlServer::new(csvc))
        .serve(c_addr);
    tokio::try_join!(e, c)?;
    Ok(())
}

fn need(a: &[String], n: usize) {
    if a.len() < n {
        usage();
    }
}

fn run(a: &[String]) -> Result<()> {
    if a.len() < 2 {
        usage();
    }
    match a[1].as_str() {
        "init" => {
            need(a, 3);
            Store::open(&a[2])?;
            println!("initialized {}", a[2]);
        }
        "ca-init" => {
            need(a, 3);
            ca_init(&a[2])?;
        }
        "enroll-token" => {
            need(a, 4);
            enroll_token(&a[2], &a[3])?;
        }
        "add-rule" => {
            if a.len() != 9 {
                usage();
            }
            let proto = Proto::parse(&a[4]).unwrap_or_else(|| usage());
            let rule = Rule {
                proto,
                saddr: a[5].clone(),
                sport: port(&a[6]),
                daddr: a[7].clone(),
                dport: port(&a[8]),
            };
            let s = Store::open(&a[2])?;
            let v = s.add_rule(&a[3], &rule)?;
            println!("node {} now at version {}", a[3], v);
        }
        "render" => {
            need(a, 4);
            let s = Store::open(&a[2])?;
            let rs = s.desired(&a[3])?;
            print!("{}", nft::render(&rs));
        }
        "nodes" => {
            need(a, 3);
            let s = Store::open(&a[2])?;
            for (name, version, applied, seen) in s.node_status()? {
                println!("{name}  desired v{version}  applied v{applied}  last_seen {seen}");
            }
        }
        "serve" => {
            need(a, 4);
            let db = a[2].clone();
            let dir = a[3].clone();
            let enroll_addr = a.get(4).cloned().unwrap_or_else(|| "0.0.0.0:9443".into());
            let control_addr = a.get(5).cloned().unwrap_or_else(|| "0.0.0.0:9444".into());
            let rt = tokio::runtime::Runtime::new()?;
            rt.block_on(serve(db, dir, enroll_addr, control_addr))?;
        }
        _ => usage(),
    }
    Ok(())
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if let Err(e) = run(&a) {
        eprintln!("error: {e}");
        exit(1);
    }
}
