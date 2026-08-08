use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::process::{exit, Command, Stdio};
use std::time::Duration;

use anyhow::{anyhow, Result};
use masq_proto::v1::control_client::ControlClient;
use masq_proto::v1::enrollment_client::EnrollmentClient;
use masq_proto::v1::{EnrollRequest, ReportRequest, WatchRequest};
use tokio_stream::StreamExt;
use tonic::transport::{Certificate, Channel, ClientTlsConfig, Identity};
use tonic::Request;

fn usage() -> ! {
    eprintln!(
        "usage:\n  masqd enroll --master <host:port> --name <node> --token <otp> --ca <ca.pem> [--dir <dir>]\n  masqd run --master <host:port> [--dir <dir>] [--dry-run]"
    );
    exit(2);
}

fn flags(a: &[String]) -> HashMap<String, String> {
    let mut m = HashMap::new();
    let mut i = 2;
    while i < a.len() {
        if let Some(k) = a[i].strip_prefix("--") {
            if i + 1 < a.len() && !a[i + 1].starts_with("--") {
                m.insert(k.to_string(), a[i + 1].clone());
                i += 2;
            } else {
                m.insert(k.to_string(), "true".to_string());
                i += 1;
            }
        } else {
            i += 1;
        }
    }
    m
}

fn generate_csr(name: &str) -> Result<(String, String)> {
    use rcgen::{
        CertificateParams, DnType, ExtendedKeyUsagePurpose, KeyPair, KeyUsagePurpose, SanType,
    };
    let key = KeyPair::generate()?;
    let mut p = CertificateParams::new(vec![name.to_string()])?;
    p.distinguished_name.push(DnType::CommonName, name);
    p.subject_alt_names = vec![SanType::DnsName(name.try_into()?)];
    p.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    p.extended_key_usages = vec![ExtendedKeyUsagePurpose::ClientAuth];
    let csr = p.serialize_request(&key)?;
    Ok((key.serialize_pem(), csr.pem()?))
}

fn write_secret(path: &str, data: &[u8]) -> Result<()> {
    fs::write(path, data)?;
    let mut p = fs::metadata(path)?.permissions();
    p.set_mode(0o600);
    fs::set_permissions(path, p)?;
    Ok(())
}

fn apply_nft(script: &str, dry: bool) -> Result<()> {
    if dry {
        print!("{script}");
        return Ok(());
    }
    let mut c = Command::new("nft")
        .arg("-f")
        .arg("-")
        .stdin(Stdio::piped())
        .spawn()?;
    c.stdin
        .take()
        .unwrap()
        .write_all(script.as_bytes())?;
    if !c.wait()?.success() {
        return Err(anyhow!("nft apply failed"));
    }
    Ok(())
}

async fn enroll(a: &[String]) -> Result<()> {
    let f = flags(a);
    let master = f.get("master").ok_or_else(|| anyhow!("--master required"))?;
    let name = f.get("name").ok_or_else(|| anyhow!("--name required"))?;
    let token = f.get("token").ok_or_else(|| anyhow!("--token required"))?;
    let ca_path = f.get("ca").ok_or_else(|| anyhow!("--ca required"))?;
    let dir = f
        .get("dir")
        .cloned()
        .unwrap_or_else(|| "/var/lib/masqd".into());
    fs::create_dir_all(&dir)?;

    let (key_pem, csr_pem) = generate_csr(name)?;

    let ca = fs::read(ca_path)?;
    let tls = ClientTlsConfig::new()
        .ca_certificate(Certificate::from_pem(&ca))
        .domain_name("masqtoold");
    let ch = Channel::from_shared(format!("https://{master}"))?
        .tls_config(tls)?
        .connect()
        .await?;
    let mut cli = EnrollmentClient::new(ch);
    let resp = cli
        .enroll(Request::new(EnrollRequest {
            node_name: name.clone(),
            otp: token.clone(),
            csr: csr_pem.into_bytes(),
        }))
        .await?
        .into_inner();

    write_secret(&format!("{dir}/key.pem"), key_pem.as_bytes())?;
    fs::write(format!("{dir}/cert.pem"), &resp.cert)?;
    fs::write(format!("{dir}/ca.pem"), &resp.ca)?;
    fs::write(format!("{dir}/name"), name)?;
    println!("enrolled {name}; key stayed local, cert signed by master ({dir})");
    Ok(())
}

async fn connect_watch(master: &str, tls: &ClientTlsConfig, dir: &str, dry: bool) -> Result<()> {
    let name = fs::read_to_string(format!("{dir}/name"))?.trim().to_string();
    let cache = format!("{dir}/current.nft");
    let vfile = format!("{dir}/version");

    let ch = Channel::from_shared(format!("https://{master}"))?
        .tls_config(tls.clone())?
        .connect()
        .await?;
    let mut cli = ControlClient::new(ch);
    let have: u64 = fs::read_to_string(&vfile)
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0);
    let mut stream = cli
        .watch(Request::new(WatchRequest {
            node_name: name.clone(),
            have_version: have,
        }))
        .await?
        .into_inner();
    eprintln!("watching master {master}; have version {have}");

    while let Some(item) = stream.next().await {
        let d = item?;
        eprintln!("received ruleset version {}", d.version);
        fs::write(&cache, &d.nft_ruleset)?;
        fs::write(&vfile, d.version.to_string())?;
        let ok = apply_nft(&d.nft_ruleset, dry).is_ok();
        let _ = cli
            .report(Request::new(ReportRequest {
                node_name: name.clone(),
                applied_version: d.version,
                ok,
                detail: String::new(),
            }))
            .await;
    }
    Ok(())
}

async fn run(a: &[String]) -> Result<()> {
    let f = flags(a);
    let master = f
        .get("master")
        .ok_or_else(|| anyhow!("--master required"))?
        .clone();
    let dir = f
        .get("dir")
        .cloned()
        .unwrap_or_else(|| "/var/lib/masqd".into());
    let dry = f.contains_key("dry-run");

    let cert = fs::read(format!("{dir}/cert.pem"))?;
    let key = fs::read(format!("{dir}/key.pem"))?;
    let ca = fs::read(format!("{dir}/ca.pem"))?;

    if let Ok(script) = fs::read_to_string(format!("{dir}/current.nft")) {
        eprintln!("applying local clone on boot");
        let _ = apply_nft(&script, dry);
    }

    let tls = ClientTlsConfig::new()
        .ca_certificate(Certificate::from_pem(&ca))
        .identity(Identity::from_pem(&cert, &key))
        .domain_name("masqtoold");

    loop {
        if let Err(e) = connect_watch(&master, &tls, &dir, dry).await {
            eprintln!("control link down: {e}; retry in 5s");
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

#[tokio::main]
async fn main() {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let a: Vec<String> = std::env::args().collect();
    let r = match a.get(1).map(|s| s.as_str()) {
        Some("enroll") => enroll(&a).await,
        Some("run") => run(&a).await,
        _ => usage(),
    };
    if let Err(e) = r {
        eprintln!("error: {e}");
        exit(1);
    }
}
