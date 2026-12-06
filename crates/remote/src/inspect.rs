//! What runs on a host: its busiest processes and the ports listening (for the « Hôtes » dialog, to forward one).
//! shortcut: procps `ps` and iproute2 `ss` (Linux hosts); other systems answer with an empty list.
use serde::Serialize;

use crate::connection::Connection;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Proc {
    pub pid: u32,
    pub cpu: f32,
    pub mem: f32,
    pub command: String,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Port {
    pub port: u16,
    /// The listening address (`127.0.0.1`, `0.0.0.0`, `::`…).
    pub address: String,
    pub process: Option<String>,
}

pub fn parse_ps(out: &str) -> Vec<Proc> {
    out.lines()
        .filter_map(|l| {
            let mut f = l.split_whitespace();
            Some(Proc { pid: f.next()?.parse().ok()?, cpu: f.next()?.parse().ok()?, mem: f.next()?.parse().ok()?, command: f.collect::<Vec<_>>().join(" ") })
        })
        .collect()
}

/// `ss -ltnpH` lines: `LISTEN 0 511 127.0.0.1:3000 0.0.0.0:* users:(("node",pid=12,fd=19))`.
pub fn parse_ss(out: &str) -> Vec<Port> {
    let mut ports: Vec<Port> = out
        .lines()
        .filter_map(|l| {
            let cols: Vec<&str> = l.split_whitespace().collect();
            let local = cols.get(3)?;
            let (address, port) = local.rsplit_once(':')?;
            let process = l.split("((\"").nth(1).and_then(|r| r.split('"').next()).map(String::from);
            Some(Port { port: port.parse().ok()?, address: address.trim_matches(['[', ']']).to_string(), process })
        })
        .collect();
    ports.sort_by_key(|p| p.port);
    ports.dedup_by(|a, b| a.port == b.port && a.address == b.address);
    ports
}

pub async fn processes(conn: &Connection) -> Vec<Proc> {
    let out = conn.exec("ps -eo pid=,pcpu=,pmem=,args= --sort=-pcpu 2>/dev/null | head -n 30").await;
    out.map(|o| parse_ps(&o.stdout_text())).unwrap_or_default()
}

pub async fn ports(conn: &Connection) -> Vec<Port> {
    let out = conn.exec("ss -ltnpH 2>/dev/null").await;
    out.map(|o| parse_ss(&o.stdout_text())).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ps_and_ss() {
        let ps = parse_ps("  101  12.5  1.0 node server.js --port 3000
  7  0.0  0.1 /sbin/init
");
        assert_eq!((ps[0].pid, ps[0].cpu, ps[0].command.as_str()), (101, 12.5, "node server.js --port 3000"));
        let ss = "LISTEN 0 511 127.0.0.1:3000 0.0.0.0:* users:((\"node\",pid=12,fd=19))
LISTEN 0 128 [::]:22 [::]:*
LISTEN 0 128 0.0.0.0:22 0.0.0.0:*
";
        let ports = parse_ss(ss);
        assert_eq!(ports.len(), 3);
        assert_eq!((ports[0].port, ports[0].process.as_deref()), (22, None));
        assert_eq!((ports[2].port, ports[2].address.as_str(), ports[2].process.as_deref()), (3000, "127.0.0.1", Some("node")));
    }
}
