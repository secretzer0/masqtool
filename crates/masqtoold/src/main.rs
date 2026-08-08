use masq_core::model::{Proto, Rule};
use masq_core::{nft, store::Store};
use std::process::exit;

fn usage() -> ! {
    eprintln!(
        "usage:\n  masqtoold init <db>\n  masqtoold add-rule <db> <node> <tcp|udp|all> <saddr/cidr> <sport|-> <daddr/cidr> <dport|->\n  masqtoold render <db> <node>\n  masqtoold nodes <db>"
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

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.len() < 3 {
        usage();
    }
    let db = a[2].as_str();
    match a[1].as_str() {
        "init" => {
            Store::open(db).expect("open");
            println!("initialized {}", db);
        }
        "add-rule" => {
            if a.len() != 9 {
                usage();
            }
            let node = &a[3];
            let proto = Proto::parse(&a[4]).unwrap_or_else(|| usage());
            let r = Rule {
                proto,
                saddr: a[5].clone(),
                sport: port(&a[6]),
                daddr: a[7].clone(),
                dport: port(&a[8]),
            };
            let s = Store::open(db).expect("open");
            let v = s.add_rule(node, &r).expect("add-rule");
            println!("node {} now at version {}", node, v);
        }
        "render" => {
            if a.len() != 4 {
                usage();
            }
            let s = Store::open(db).expect("open");
            let rs = s.desired(&a[3]).expect("no such node");
            print!("{}", nft::render(&rs));
        }
        "nodes" => {
            let s = Store::open(db).expect("open");
            for (name, version) in s.nodes().expect("nodes") {
                println!("{}  v{}", name, version);
            }
        }
        _ => usage(),
    }
}
