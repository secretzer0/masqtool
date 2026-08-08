use crate::model::{Proto, Rule, Ruleset};

pub fn render(rs: &Ruleset) -> String {
    let mut out = String::new();
    out.push_str("flush ruleset\n");
    out.push_str("table inet masq {\n");
    out.push_str("\tchain forward {\n");
    out.push_str("\t\ttype filter hook forward priority filter; policy drop;\n");
    out.push_str("\t\tct state established,related accept\n");
    for r in &rs.rules {
        out.push_str("\t\t");
        out.push_str(&render_rule(r));
        out.push('\n');
    }
    out.push_str("\t}\n");
    out.push_str("\tchain postrouting {\n");
    out.push_str("\t\ttype nat hook postrouting priority srcnat; policy accept;\n");
    out.push_str(&format!("\t\toifname \"{}\" masquerade\n", rs.wan_if));
    out.push_str("\t}\n");
    out.push_str("}\n");
    out
}

fn render_rule(r: &Rule) -> String {
    let mut p = String::new();
    if r.saddr != "0.0.0.0/0" {
        p.push_str(&format!("ip saddr {} ", r.saddr));
    }
    if r.daddr != "0.0.0.0/0" {
        p.push_str(&format!("ip daddr {} ", r.daddr));
    }
    if r.proto != Proto::All {
        p.push_str(r.proto.as_str());
        if let Some(dp) = r.dport {
            p.push_str(&format!(" dport {}", dp));
        }
        if let Some(sp) = r.sport {
            p.push_str(&format!(" sport {}", sp));
        }
        p.push(' ');
    }
    p.push_str("accept");
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Proto, Rule, Ruleset};

    #[test]
    fn renders_masquerade_and_rule() {
        let rs = Ruleset {
            version: 1,
            wan_if: "wan0".into(),
            rules: vec![Rule {
                proto: Proto::Tcp,
                saddr: "10.0.0.0/24".into(),
                sport: None,
                daddr: "0.0.0.0/0".into(),
                dport: Some(22),
            }],
        };
        let s = render(&rs);
        assert!(s.starts_with("flush ruleset\n"));
        assert!(s.contains("oifname \"wan0\" masquerade"));
        assert!(s.contains("ip saddr 10.0.0.0/24 tcp dport 22 accept"));
        assert!(s.contains("policy drop"));
        assert!(!s.contains("ip daddr 0.0.0.0/0"));
    }

    #[test]
    fn all_proto_has_no_port() {
        let rs = Ruleset {
            version: 2,
            wan_if: "eth0".into(),
            rules: vec![Rule {
                proto: Proto::All,
                saddr: "192.168.1.0/24".into(),
                sport: None,
                daddr: "0.0.0.0/0".into(),
                dport: None,
            }],
        };
        let s = render(&rs);
        assert!(s.contains("ip saddr 192.168.1.0/24 accept"));
    }
}
