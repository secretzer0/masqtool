use masq_core::{nft, store::Store};
use std::io::Write;
use std::process::{exit, Command, Stdio};

fn usage() -> ! {
    eprintln!("usage:\n  masqd apply <cache.db> <node> [--dry-run]");
    exit(2);
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.len() < 4 || a[1] != "apply" {
        usage();
    }
    let db = &a[2];
    let node = &a[3];
    let dry = a.get(4).map(|s| s == "--dry-run").unwrap_or(false);

    let s = Store::open(db).expect("open cache");
    let rs = s.desired(node).expect("no cached ruleset for node");
    let script = nft::render(&rs);

    if dry {
        print!("{}", script);
        return;
    }

    let mut child = Command::new("nft")
        .arg("-f")
        .arg("-")
        .stdin(Stdio::piped())
        .spawn()
        .expect("spawn nft");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(script.as_bytes())
        .expect("write ruleset");
    let st = child.wait().expect("wait nft");
    if !st.success() {
        eprintln!("nft apply failed");
        exit(1);
    }
    println!("applied version {} on {}", rs.version, node);
}
