use crate::model::{Proto, Rule, Ruleset};
use rusqlite::{params, Connection};

pub struct Store {
    conn: Connection,
}

impl Store {
    pub fn open(path: &str) -> rusqlite::Result<Store> {
        let conn = Connection::open(path)?;
        conn.execute_batch(include_str!("../migrations.sql"))?;
        Ok(Store { conn })
    }

    pub fn add_rule(&self, node: &str, r: &Rule) -> rusqlite::Result<u64> {
        self.conn.execute(
            "INSERT INTO rules(node,proto,saddr,sport,daddr,dport) VALUES(?1,?2,?3,?4,?5,?6)",
            params![node, r.proto.as_str(), r.saddr, r.sport, r.daddr, r.dport],
        )?;
        self.bump(node)
    }

    pub fn bump(&self, node: &str) -> rusqlite::Result<u64> {
        self.conn.execute(
            "INSERT INTO nodes(name,version,wan_if) VALUES(?1,1,'wan0')
             ON CONFLICT(name) DO UPDATE SET version=version+1",
            params![node],
        )?;
        self.conn
            .query_row("SELECT version FROM nodes WHERE name=?1", params![node], |r| r.get(0))
    }

    pub fn desired(&self, node: &str) -> rusqlite::Result<Ruleset> {
        let (version, wan_if): (u64, String) = self.conn.query_row(
            "SELECT version,wan_if FROM nodes WHERE name=?1",
            params![node],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let mut stmt = self.conn.prepare(
            "SELECT proto,saddr,sport,daddr,dport FROM rules WHERE node=?1 ORDER BY id",
        )?;
        let rows = stmt.query_map(params![node], |row| {
            let proto: String = row.get(0)?;
            Ok(Rule {
                proto: Proto::parse(&proto).unwrap_or(Proto::All),
                saddr: row.get(1)?,
                sport: row.get(2)?,
                daddr: row.get(3)?,
                dport: row.get(4)?,
            })
        })?;
        let rules = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(Ruleset { version, wan_if, rules })
    }

    pub fn nodes(&self) -> rusqlite::Result<Vec<(String, u64)>> {
        let mut stmt = self.conn.prepare("SELECT name,version FROM nodes ORDER BY name")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect()
    }

    pub fn cache(&self, node: &str, rs: &Ruleset) -> rusqlite::Result<()> {
        self.conn.execute("DELETE FROM rules WHERE node=?1", params![node])?;
        for r in &rs.rules {
            self.conn.execute(
                "INSERT INTO rules(node,proto,saddr,sport,daddr,dport) VALUES(?1,?2,?3,?4,?5,?6)",
                params![node, r.proto.as_str(), r.saddr, r.sport, r.daddr, r.dport],
            )?;
        }
        self.conn.execute(
            "INSERT INTO nodes(name,version,wan_if) VALUES(?1,?2,?3)
             ON CONFLICT(name) DO UPDATE SET version=?2, wan_if=?3",
            params![node, rs.version, rs.wan_if],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Proto;

    #[test]
    fn add_and_read_back() {
        let s = Store::open(":memory:").unwrap();
        let r = Rule {
            proto: Proto::Udp,
            saddr: "10.1.0.0/16".into(),
            sport: None,
            daddr: "0.0.0.0/0".into(),
            dport: Some(53),
        };
        let v = s.add_rule("edge1", &r).unwrap();
        assert_eq!(v, 1);
        let rs = s.desired("edge1").unwrap();
        assert_eq!(rs.version, 1);
        assert_eq!(rs.rules.len(), 1);
        assert_eq!(rs.rules[0].dport, Some(53));
    }
}
