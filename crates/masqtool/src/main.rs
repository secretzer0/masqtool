use masq_core::store::Store;
use std::process::exit;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.len() != 2 {
        eprintln!("usage: masqtool <db>");
        eprintln!("(ratatui TUI pending; lists registered nodes for now)");
        exit(2);
    }
    let s = Store::open(&a[1]).expect("open");
    let nodes = s.nodes().expect("nodes");
    if nodes.is_empty() {
        println!("no nodes registered");
        return;
    }
    for (name, version) in nodes {
        println!("{}  v{}", name, version);
    }
}
