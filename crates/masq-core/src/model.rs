use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Proto {
    Tcp,
    Udp,
    All,
}

impl Proto {
    pub fn as_str(&self) -> &'static str {
        match self {
            Proto::Tcp => "tcp",
            Proto::Udp => "udp",
            Proto::All => "all",
        }
    }

    pub fn parse(s: &str) -> Option<Proto> {
        match s {
            "tcp" => Some(Proto::Tcp),
            "udp" => Some(Proto::Udp),
            "all" => Some(Proto::All),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Rule {
    pub proto: Proto,
    pub saddr: String,
    pub sport: Option<u16>,
    pub daddr: String,
    pub dport: Option<u16>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Ruleset {
    pub version: u64,
    pub wan_if: String,
    pub rules: Vec<Rule>,
}
