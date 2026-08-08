use std::collections::HashMap;
use std::fs;
use std::process::exit;
use std::time::Duration;

use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use masq_proto::v1::control_client::ControlClient;
use masq_proto::v1::{
    AddRuleRequest, DeleteRuleRequest, ListNodesRequest, ListRulesRequest, RuleInfo,
};
use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Cell, Paragraph, Row, Table};
use tonic::transport::{Certificate, Channel, ClientTlsConfig, Identity};

struct Node {
    name: String,
    version: u64,
    applied: u64,
    last_seen: i64,
}

struct RuleRow {
    id: u64,
    label: String,
}

#[derive(PartialEq)]
enum Focus {
    Nodes,
    Rules,
}

#[derive(PartialEq)]
enum Mode {
    Browse,
    Input,
}

struct App {
    nodes: Vec<Node>,
    node_idx: usize,
    rules: Vec<RuleRow>,
    rule_idx: usize,
    focus: Focus,
    mode: Mode,
    input: String,
    msg: String,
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

async fn client(master: &str, tls: &ClientTlsConfig) -> Result<ControlClient<Channel>> {
    let ch = Channel::from_shared(format!("https://{master}"))?
        .tls_config(tls.clone())?
        .connect()
        .await?;
    Ok(ControlClient::new(ch))
}

async fn fetch_nodes(master: &str, tls: &ClientTlsConfig) -> Result<Vec<Node>> {
    let mut c = client(master, tls).await?;
    let resp = c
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

fn rule_label(r: &RuleInfo) -> String {
    let sp = r.sport.map(|p| format!(":{p}")).unwrap_or_default();
    let dp = r.dport.map(|p| format!(":{p}")).unwrap_or_default();
    format!("{:<4} {}{}  ->  {}{}", r.proto, r.saddr, sp, r.daddr, dp)
}

async fn fetch_rules(master: &str, tls: &ClientTlsConfig, node: &str) -> Result<Vec<RuleRow>> {
    let mut c = client(master, tls).await?;
    let resp = c
        .list_rules(tonic::Request::new(ListRulesRequest {
            node: node.to_string(),
        }))
        .await?
        .into_inner();
    Ok(resp
        .rules
        .into_iter()
        .map(|r| RuleRow {
            id: r.id,
            label: rule_label(&r),
        })
        .collect())
}

async fn add_rule(
    master: &str,
    tls: &ClientTlsConfig,
    node: String,
    proto: String,
    saddr: String,
    sport: Option<u32>,
    daddr: String,
    dport: Option<u32>,
) -> Result<u64> {
    let mut c = client(master, tls).await?;
    let v = c
        .add_rule(tonic::Request::new(AddRuleRequest {
            node,
            proto,
            saddr,
            sport,
            daddr,
            dport,
        }))
        .await?
        .into_inner()
        .version;
    Ok(v)
}

async fn delete_rule(master: &str, tls: &ClientTlsConfig, id: u64) -> Result<u64> {
    let mut c = client(master, tls).await?;
    let v = c
        .delete_rule(tonic::Request::new(DeleteRuleRequest { id }))
        .await?
        .into_inner()
        .version;
    Ok(v)
}

fn parse_port(s: &str) -> Result<Option<u32>, String> {
    if s == "-" {
        Ok(None)
    } else {
        s.parse().map(Some).map_err(|_| format!("bad port: {s}"))
    }
}

impl App {
    fn selected_node(&self) -> Option<String> {
        self.nodes.get(self.node_idx).map(|n| n.name.clone())
    }

    fn reload_rules(&mut self, rt: &tokio::runtime::Runtime, master: &str, tls: &ClientTlsConfig) {
        self.rules = match self.selected_node() {
            Some(n) => rt.block_on(fetch_rules(master, tls, &n)).unwrap_or_default(),
            None => Vec::new(),
        };
        if self.rule_idx >= self.rules.len() {
            self.rule_idx = self.rules.len().saturating_sub(1);
        }
    }

    fn reload_all(&mut self, rt: &tokio::runtime::Runtime, master: &str, tls: &ClientTlsConfig) {
        self.nodes = rt.block_on(fetch_nodes(master, tls)).unwrap_or_default();
        if self.node_idx >= self.nodes.len() {
            self.node_idx = self.nodes.len().saturating_sub(1);
        }
        self.reload_rules(rt, master, tls);
    }
}

fn draw(f: &mut Frame, app: &App) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage(45),
            Constraint::Percentage(45),
            Constraint::Length(3),
        ])
        .split(f.area());

    let nfocus = app.focus == Focus::Nodes;
    let node_rows: Vec<Row> = app
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let (status, color) = if n.applied == n.version && n.version > 0 {
                ("in-sync", Color::Green)
            } else if n.version == 0 {
                ("no-rules", Color::Yellow)
            } else {
                ("pending", Color::Red)
            };
            let mut row = Row::new(vec![
                Cell::from(n.name.clone()),
                Cell::from(format!("v{}", n.version)),
                Cell::from(format!("v{}", n.applied)),
                Cell::from(status).style(Style::new().fg(color)),
                Cell::from(n.last_seen.to_string()),
            ]);
            if i == app.node_idx {
                row = row.style(Style::new().add_modifier(Modifier::REVERSED));
            }
            row
        })
        .collect();
    let node_tbl = Table::new(
        node_rows,
        [
            Constraint::Percentage(30),
            Constraint::Length(8),
            Constraint::Length(8),
            Constraint::Length(10),
            Constraint::Length(14),
        ],
    )
    .header(
        Row::new(vec!["NODE", "DESIRED", "APPLIED", "STATUS", "LAST SEEN"])
            .style(Style::new().bold()),
    )
    .block(pane_block("Nodes", nfocus));
    f.render_widget(node_tbl, chunks[0]);

    let node_name = app.selected_node().unwrap_or_default();
    let rule_rows: Vec<Row> = app
        .rules
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let mut row = Row::new(vec![
                Cell::from(format!("#{}", r.id)),
                Cell::from(r.label.clone()),
            ]);
            if i == app.rule_idx {
                row = row.style(Style::new().add_modifier(Modifier::REVERSED));
            }
            row
        })
        .collect();
    let rule_tbl = Table::new(rule_rows, [Constraint::Length(6), Constraint::Min(20)])
        .header(Row::new(vec!["ID", "RULE"]).style(Style::new().bold()))
        .block(pane_block(&format!("Rules: {node_name}"), !nfocus));
    f.render_widget(rule_tbl, chunks[1]);

    let footer = if app.mode == Mode::Input {
        format!("add rule> {}_   [proto saddr sport daddr dport ; - for no port ; Enter=ok Esc=cancel]", app.input)
    } else if app.msg.is_empty() {
        "Tab focus | Up/Down move | a add | d delete | r refresh | q quit".to_string()
    } else {
        format!(
            "{}    |    Tab focus | Up/Down | a add | d delete | r refresh | q quit",
            app.msg
        )
    };
    f.render_widget(
        Paragraph::new(footer).block(Block::default().borders(Borders::ALL)),
        chunks[2],
    );
}

fn pane_block(title: &str, focused: bool) -> Block<'static> {
    let b = Block::default().borders(Borders::ALL);
    if focused {
        b.title(format!("[ {title} ]"))
            .border_style(Style::new().fg(Color::Cyan))
    } else {
        b.title(title.to_string())
    }
}

fn run_tui(
    terminal: &mut ratatui::DefaultTerminal,
    rt: &tokio::runtime::Runtime,
    master: &str,
    tls: &ClientTlsConfig,
) -> Result<()> {
    let mut app = App {
        nodes: Vec::new(),
        node_idx: 0,
        rules: Vec::new(),
        rule_idx: 0,
        focus: Focus::Nodes,
        mode: Mode::Browse,
        input: String::new(),
        msg: String::new(),
    };
    app.reload_all(rt, master, tls);

    loop {
        terminal.draw(|f| draw(f, &app))?;
        if !event::poll(Duration::from_millis(1500))? {
            if app.mode == Mode::Browse {
                app.reload_all(rt, master, tls);
            }
            continue;
        }
        let Event::Key(k) = event::read()? else {
            continue;
        };
        if k.kind != KeyEventKind::Press {
            continue;
        }

        if app.mode == Mode::Input {
            match k.code {
                KeyCode::Esc => {
                    app.mode = Mode::Browse;
                    app.input.clear();
                }
                KeyCode::Backspace => {
                    app.input.pop();
                }
                KeyCode::Char(c) => app.input.push(c),
                KeyCode::Enter => {
                    app.msg = submit_add(&app, rt, master, tls);
                    app.mode = Mode::Browse;
                    app.input.clear();
                    app.reload_all(rt, master, tls);
                }
                _ => {}
            }
            continue;
        }

        match k.code {
            KeyCode::Char('q') => break,
            KeyCode::Char('r') => app.reload_all(rt, master, tls),
            KeyCode::Tab => {
                app.focus = if app.focus == Focus::Nodes {
                    Focus::Rules
                } else {
                    Focus::Nodes
                }
            }
            KeyCode::Up => match app.focus {
                Focus::Nodes => {
                    if app.node_idx > 0 {
                        app.node_idx -= 1;
                        app.rule_idx = 0;
                        app.reload_rules(rt, master, tls);
                    }
                }
                Focus::Rules => {
                    if app.rule_idx > 0 {
                        app.rule_idx -= 1;
                    }
                }
            },
            KeyCode::Down => match app.focus {
                Focus::Nodes => {
                    if app.node_idx + 1 < app.nodes.len() {
                        app.node_idx += 1;
                        app.rule_idx = 0;
                        app.reload_rules(rt, master, tls);
                    }
                }
                Focus::Rules => {
                    if app.rule_idx + 1 < app.rules.len() {
                        app.rule_idx += 1;
                    }
                }
            },
            KeyCode::Char('a') => {
                if app.selected_node().is_some() {
                    app.mode = Mode::Input;
                    app.input.clear();
                    app.msg.clear();
                } else {
                    app.msg = "no node selected".into();
                }
            }
            KeyCode::Char('d') => {
                if let Some(r) = app.rules.get(app.rule_idx) {
                    let id = r.id;
                    match rt.block_on(delete_rule(master, tls, id)) {
                        Ok(v) => app.msg = format!("deleted rule #{id} (node now v{v})"),
                        Err(e) => app.msg = format!("delete failed: {e}"),
                    }
                    app.reload_all(rt, master, tls);
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn submit_add(
    app: &App,
    rt: &tokio::runtime::Runtime,
    master: &str,
    tls: &ClientTlsConfig,
) -> String {
    let node = match app.selected_node() {
        Some(n) => n,
        None => return "no node selected".into(),
    };
    let t: Vec<&str> = app.input.split_whitespace().collect();
    if t.len() != 5 {
        return "need: proto saddr sport daddr dport".into();
    }
    let sport = match parse_port(t[2]) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let dport = match parse_port(t[4]) {
        Ok(v) => v,
        Err(e) => return e,
    };
    match rt.block_on(add_rule(
        master,
        tls,
        node.clone(),
        t[0].to_string(),
        t[1].to_string(),
        sport,
        t[3].to_string(),
        dport,
    )) {
        Ok(v) => format!("added rule to {node} (now v{v})"),
        Err(e) => format!("add failed: {e}"),
    }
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
