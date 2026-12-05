//! Protocol trace for debugging (conception §8, §12): `ABSINTHE_AGENT_TRACE=<file>` appends every line exchanged with
//! an agent, with its direction and time. Its lines are the fake agent's scenario format, so a real session recorded
//! by the author replays without an account. Secrets never reach the file: `env` and `headers` values (MCP servers)
//! and the session's key values are masked.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const ENV: &str = "ABSINTHE_AGENT_TRACE";
const MASK: &str = "***";

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Client,
    Agent,
}

pub struct Trace {
    file: Mutex<File>,
    secrets: Vec<String>,
}

impl Trace {
    /// The trace `ABSINTHE_AGENT_TRACE` asks for, if any. `secrets`: values to mask wherever they appear (API keys
    /// given to the process).
    pub fn from_env(secrets: Vec<String>) -> Option<Trace> {
        let path = std::env::var_os(ENV)?;
        Trace::open(Path::new(&path), secrets).ok()
    }

    pub fn open(path: &Path, secrets: Vec<String>) -> io::Result<Trace> {
        let file = OpenOptions::new().create(true).append(true).open(path)?;
        Ok(Trace { file: Mutex::new(file), secrets: secrets.into_iter().filter(|s| !s.is_empty()).collect() })
    }

    pub fn line(&self, from: Side, msg: &Value) {
        let ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        let line = masked(&json!({"from": from, "ms": ms, "msg": msg}), &self.secrets);
        // Debugging aid: a write error is not the session's problem.
        let _ = writeln!(self.file.lock().unwrap_or_else(|e| e.into_inner()), "{line}");
    }
}

/// `v` on one line, secrets masked.
pub fn masked(v: &Value, secrets: &[String]) -> String {
    let mut v = v.clone();
    mask(&mut v);
    let mut line = v.to_string();
    for s in secrets {
        line = line.replace(s.as_str(), MASK);
    }
    line
}

fn mask(v: &mut Value) {
    match v {
        Value::Object(m) => {
            for (k, child) in m.iter_mut() {
                if k == "env" || k == "headers" { mask_values(child) } else { mask(child) }
            }
        }
        Value::Array(a) => a.iter_mut().for_each(mask),
        _ => {}
    }
}

/// `[{name, value}]` (ACP) or `{name: value}`: every value.
fn mask_values(v: &mut Value) {
    match v {
        Value::Array(a) => {
            for item in a {
                if let Some(value) = item.get_mut("value") {
                    *value = MASK.into();
                }
            }
        }
        Value::Object(m) => m.values_mut().for_each(|value| *value = MASK.into()),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_values_are_masked() {
        let msg = json!({"jsonrpc": "2.0", "id": 2, "method": "session/new", "params": {"cwd": "/p", "mcpServers": [
            {"name": "github", "command": "gh-mcp", "args": [], "env": [{"name": "GITHUB_TOKEN", "value": "ghp_s3cr3t"}]},
            {"type": "http", "name": "docs", "url": "https://docs.example", "headers": [{"name": "Authorization", "value": "Bearer tok-123"}]},
            {"name": "map", "command": "x", "args": [], "env": {"API_KEY": "map-key-9"}}
        ]}});
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("trace.ndjson");
        let trace = Trace::open(&path, vec!["sk-ant-777".into(), String::new()]).unwrap();
        trace.line(Side::Client, &msg);
        trace.line(Side::Agent, &json!({"method": "session/update", "params": {"text": "ma clé est sk-ant-777"}}));
        let text = std::fs::read_to_string(&path).unwrap();
        for secret in ["ghp_s3cr3t", "tok-123", "map-key-9", "sk-ant-777"] {
            assert!(!text.contains(secret), "{secret} in {text}");
        }
        let lines: Vec<Value> = text.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        assert_eq!(lines.len(), 2);
        assert_eq!((lines[0]["from"].as_str(), lines[1]["from"].as_str()), (Some("client"), Some("agent")));
        assert!(lines[0]["ms"].as_u64().unwrap() > 0);
        // What is not secret stays readable: names, commands, URLs.
        let servers = &lines[0]["msg"]["params"]["mcpServers"];
        assert_eq!(servers[0]["env"][0], json!({"name": "GITHUB_TOKEN", "value": "***"}));
        assert_eq!(servers[1]["headers"][0]["name"], "Authorization");
        assert_eq!(servers[1]["url"], "https://docs.example");
        assert_eq!(lines[1]["msg"]["params"]["text"], "ma clé est ***");
    }
}
