use masq_proto::v1::control_client::ControlClient;
use masq_proto::v1::{AddRuleRequest, DeleteRuleRequest, ListNodesRequest, ListRulesRequest};
use tonic::transport::{Certificate, Channel, ClientTlsConfig, Identity};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let a: Vec<String> = std::env::args().collect();
    let (master, dir, node) = (&a[1], &a[2], &a[3]);

    let ca = std::fs::read(format!("{dir}/ca.pem"))?;
    let cert = std::fs::read(format!("{dir}/operator.pem"))?;
    let key = std::fs::read(format!("{dir}/operator.key"))?;
    let tls = ClientTlsConfig::new()
        .ca_certificate(Certificate::from_pem(&ca))
        .identity(Identity::from_pem(&cert, &key))
        .domain_name("masqtoold");
    let ch = Channel::from_shared(format!("https://{master}"))?
        .tls_config(tls)?
        .connect()
        .await?;
    let mut c = ControlClient::new(ch);

    let v = c
        .add_rule(AddRuleRequest {
            node: node.clone(),
            proto: "udp".into(),
            saddr: "10.9.0.0/24".into(),
            sport: None,
            daddr: "0.0.0.0/0".into(),
            dport: Some(53),
        })
        .await?
        .into_inner()
        .version;
    println!("AddRule    -> node now v{v}");

    let rules = c
        .list_rules(ListRulesRequest { node: node.clone() })
        .await?
        .into_inner()
        .rules;
    println!("ListRules  -> {} rule(s)", rules.len());
    for r in &rules {
        println!("             #{} {} {} -> {}", r.id, r.proto, r.saddr, r.daddr);
    }

    let id = rules.last().unwrap().id;
    let v = c
        .delete_rule(DeleteRuleRequest { id })
        .await?
        .into_inner()
        .version;
    println!("DeleteRule -> removed #{id}, node now v{v}");

    let n = c
        .list_rules(ListRulesRequest { node: node.clone() })
        .await?
        .into_inner()
        .rules
        .len();
    println!("ListRules  -> {n} rule(s) after delete");

    let nodes = c
        .list_nodes(ListNodesRequest {})
        .await?
        .into_inner()
        .nodes;
    println!("ListNodes  -> {} node(s)", nodes.len());
    Ok(())
}
