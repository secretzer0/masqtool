use std::collections::HashMap;
use std::fs;
use std::process::exit;
use std::time::Duration;

use anyhow::Result;
use crossterm::event::{self, Event, KeyCode};
use masq_proto::v1::control_client::ControlClient;
use masq_proto::v1::ListNodesRequest;
use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Cell, Row, Table};
use tonic::transport::{Certificate, Channel, ClientTlsConfig, Identity};

struct Node {
    name: String,
    version: u64,
    applied: u64,
    last_seen: i64,
}

fn flags(a: &[String]) -> HashMap<String, String> {
    let mut m = HashMap::new();
    let mut i = 1;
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

async fn fetch(master: &str, tls: &ClientTlsConfig) -> Result<Vec<Node>> {
    let ch = Channel::from_shared(format!("https://{master}"))?
        .tls_config(tls.clone())?
        .connect()
        .await?;
    let mut cli = ControlClient::new(ch);
    let resp = cli
        .list_nodes(tonic::Request::new(ListNodesRequest {}))
        .await?
        .into_inner();
    Ok(resp
        .nodes
        .into_iter()
        .map(|n| Node {
            name: n.name,
            version: n.version,
            applied: n.applied_version,
            last_seen: n.last_seen,
        })
        .collect())
}

fn draw(f: &mut Frame, nodes: &[Node]) {
    let header = Row::new(vec![
        Cell::from("NODE"),
        Cell::from("DESIRED"),
        Cell::from("APPLIED"),
        Cell::from("STATUS"),
        Cell::from("LAST SEEN"),
    ])
    .style(Style::new().bold());

    let rows: Vec<Row> = nodes
        .iter()
        .map(|n| {
            let (status, color) = if n.applied == n.version && n.version > 0 {
                ("in-sync", Color::Green)
            } else if n.version == 0 {
                ("no-rules", Color::Yellow)
            } else {
                ("pending", Color::Red)
            };
            Row::new(vec![
                Cell::from(n.name.clone()),
                Cell::from(format!("v{}", n.version)),
                Cell::from(format!("v{}", n.applied)),
                Cell::from(status).style(Style::new().fg(color)),
                Cell::from(n.last_seen.to_string()),
            ])
        })
        .collect();

    let widths = [
        Constraint::Percentage(30),
        Constraint::Length(10),
        Constraint::Length(10),
        Constraint::Length(10),
        Constraint::Length(14),
    ];
    let table = Table::new(rows, widths).header(header).block(
        Block::default()
            .borders(Borders::ALL)
            .title("masqtool  (q quit, r refresh)"),
    );
    f.render_widget(table, f.area());
}

fn run_tui(
    terminal: &mut ratatui::DefaultTerminal,
    rt: &tokio::runtime::Runtime,
    master: &str,
    tls: &ClientTlsConfig,
) -> Result<()> {
    let mut nodes = rt.block_on(fetch(master, tls)).unwrap_or_default();
    loop {
        terminal.draw(|f| draw(f, &nodes))?;
        if event::poll(Duration::from_millis(1500))? {
            if let Event::Key(k) = event::read()? {
                match k.code {
                    KeyCode::Char('q') => break,
                    KeyCode::Char('r') => {
                        nodes = rt.block_on(fetch(master, tls)).unwrap_or_default()
                    }
                    _ => {}
                }
            }
        } else {
            nodes = rt.block_on(fetch(master, tls)).unwrap_or_default();
        }
    }
    Ok(())
}

fn main() {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let a: Vec<String> = std::env::args().collect();
    let f = flags(&a);
    let master = match f.get("master") {
        Some(m) => m.clone(),
        None => {
            eprintln!("usage: masqtool --master <host:port> --dir <cert-dir>");
            exit(2);
        }
    };
    let dir = f.get("dir").cloned().unwrap_or_else(|| ".".into());

    let res = (|| -> Result<()> {
        let ca = fs::read(format!("{dir}/ca.pem"))?;
        let cert = fs::read(format!("{dir}/operator.pem"))?;
        let key = fs::read(format!("{dir}/operator.key"))?;
        let tls = ClientTlsConfig::new()
            .ca_certificate(Certificate::from_pem(&ca))
            .identity(Identity::from_pem(&cert, &key))
            .domain_name("masqtoold");
        let rt = tokio::runtime::Runtime::new()?;
        let mut terminal = ratatui::init();
        let r = run_tui(&mut terminal, &rt, &master, &tls);
        ratatui::restore();
        r
    })();

    if let Err(e) = res {
        eprintln!("error: {e}");
        exit(1);
    }
}
