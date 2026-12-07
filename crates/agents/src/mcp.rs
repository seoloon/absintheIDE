//! MCP servers given to the agents (conception phase 4 §7). Two lists, the user's (`<config>/mcp.toml`) and the
//! project's (`<project>/.absinthe/mcp.toml`, a repository file: only used once the user confirmed it). A value is
//! plain text or a reference to the credential store (`{ secret = "…" }`): the files never hold a secret, and a
//! reference is replaced by its value only when a session starts, for that session's process.

use absinthe_i18n::tr;
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::acp::types::{HttpKind, McpServer as AcpServer, NameValue};

/// A value of a server's environment or headers.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(untagged)]
pub enum Value {
    Plain(String),
    Secret { secret: String },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(untagged)]
pub enum Transport {
    Http {
        url: String,
        #[serde(default)]
        headers: BTreeMap<String, Value>,
    },
    Stdio {
        command: String,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        env: BTreeMap<String, Value>,
    },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct McpServer {
    pub name: String,
    #[serde(flatten)]
    pub transport: Transport,
}

#[derive(Serialize, Deserialize, Default)]
struct File {
    #[serde(default)]
    server: Vec<McpServer>,
}

/// The servers of a `mcp.toml`.
pub fn parse(text: &str) -> Result<Vec<McpServer>, String> {
    let file: File = toml::from_str(text).map_err(|e| format!("mcp.toml : {}", e.message()))?;
    let mut names = std::collections::HashSet::new();
    for s in &file.server {
        if s.name.trim().is_empty() {
            return Err(tr!("rs.agents.mcp.mcp_toml_a_server_without").into());
        }
        if !names.insert(s.name.clone()) {
            return Err(tr!("rs.agents.mcp.mcp_toml_the_server_is", a0 = s.name));
        }
    }
    Ok(file.server)
}

/// A `mcp.toml` for these servers: references only, never a secret's value.
pub fn render(servers: &[McpServer]) -> String {
    toml::to_string_pretty(&File { server: servers.to_vec() }).unwrap_or_default()
}

/// The servers a session gets, and what was left out.
#[derive(Debug, Default, PartialEq)]
pub struct Loaded {
    pub servers: Vec<McpServer>,
    /// The project's servers, not used: its file is not confirmed (a repository must not start programs unasked).
    pub unconfirmed: Vec<String>,
}

/// The user's servers, then the project's when `project_trusted` (a project server replaces the user's of the same name).
pub fn load(global: Option<&str>, project: Option<&str>, project_trusted: bool) -> Result<Loaded, String> {
    let mut servers = global.map(parse).transpose()?.unwrap_or_default();
    let mut unconfirmed = Vec::new();
    // An unconfirmed repository file is not read as a whole: a broken one must not stop the user's own sessions.
    let from_project = if project_trusted { project.map(parse).transpose()? } else { project.and_then(|t| parse(t).ok()) };
    for s in from_project.unwrap_or_default() {
        if !project_trusted {
            unconfirmed.push(s.name);
            continue;
        }
        servers.retain(|g| g.name != s.name);
        servers.push(s);
    }
    Ok(Loaded { servers, unconfirmed })
}

/// The servers as ACP wants them, references replaced by `secret`'s values. A server whose secret is missing is not
/// given (its name is returned: the window says which one and why).
pub fn resolve(servers: &[McpServer], secret: &dyn Fn(&str) -> Option<String>) -> (Vec<AcpServer>, Vec<String>) {
    let (mut out, mut missing) = (Vec::new(), Vec::new());
    let pairs = |map: &BTreeMap<String, Value>| -> Option<Vec<NameValue>> {
        map.iter().map(|(name, v)| {
            let value = match v {
                Value::Plain(t) => Some(t.clone()),
                Value::Secret { secret: key } => secret(key),
            };
            value.map(|value| NameValue { name: name.clone(), value })
        }).collect()
    };
    for s in servers {
        let given = match &s.transport {
            Transport::Stdio { command, args, env } => pairs(env).map(|env| AcpServer::Stdio { name: s.name.clone(), command: command.clone(), args: args.clone(), env }),
            Transport::Http { url, headers } => pairs(headers).map(|headers| AcpServer::Http { kind: HttpKind::Http, name: s.name.clone(), url: url.clone(), headers }),
        };
        match given {
            Some(g) => out.push(g),
            None => missing.push(s.name.clone()),
        }
    }
    (out, missing)
}

/// « Importer depuis… » Claude Code's `.mcp.json` (`mcpServers`): the servers it can describe (stdio and http).
pub fn import_claude(json: &str) -> Result<Vec<McpServer>, String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| format!(".mcp.json : {e}"))?;
    let Some(map) = v.get("mcpServers").and_then(serde_json::Value::as_object) else { return Ok(Vec::new()) };
    let strings = |v: Option<&serde_json::Value>| -> BTreeMap<String, Value> {
        v.and_then(serde_json::Value::as_object).map(|o| o.iter().filter_map(|(k, x)| Some((k.clone(), Value::Plain(x.as_str()?.to_string())))).collect()).unwrap_or_default()
    };
    Ok(map.iter().filter_map(|(name, s)| {
        let transport = if let Some(url) = s.get("url").and_then(serde_json::Value::as_str) {
            Transport::Http { url: url.to_string(), headers: strings(s.get("headers")) }
        } else {
            Transport::Stdio {
                command: s.get("command")?.as_str()?.to_string(),
                args: s.get("args").and_then(serde_json::Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default(),
                env: strings(s.get("env")),
            }
        };
        Some(McpServer { name: name.clone(), transport })
    }).collect())
}

/// « Importer depuis… » Codex's `config.toml` (`[mcp_servers.<name>]`).
pub fn import_codex(text: &str) -> Result<Vec<McpServer>, String> {
    let v: toml::Table = toml::from_str(text).map_err(|e| format!("config.toml : {}", e.message()))?;
    let Some(map) = v.get("mcp_servers").and_then(toml::Value::as_table) else { return Ok(Vec::new()) };
    let strings = |v: Option<&toml::Value>| -> BTreeMap<String, Value> {
        v.and_then(toml::Value::as_table).map(|o| o.iter().filter_map(|(k, x)| Some((k.clone(), Value::Plain(x.as_str()?.to_string())))).collect()).unwrap_or_default()
    };
    Ok(map.iter().filter_map(|(name, s)| {
        let transport = if let Some(url) = s.get("url").and_then(toml::Value::as_str) {
            Transport::Http { url: url.to_string(), headers: strings(s.get("http_headers")) }
        } else {
            Transport::Stdio {
                command: s.get("command")?.as_str()?.to_string(),
                args: s.get("args").and_then(toml::Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default(),
                env: strings(s.get("env")),
            }
        };
        Some(McpServer { name: name.clone(), transport })
    }).collect())
}

/// The credential-store keys the servers refer to.
pub fn secret_keys(servers: &[McpServer]) -> std::collections::BTreeSet<String> {
    let keys = |m: &BTreeMap<String, Value>| m.values().filter_map(|v| if let Value::Secret { secret } = v { Some(secret.clone()) } else { None }).collect::<Vec<_>>();
    servers.iter().flat_map(|s| match &s.transport { Transport::Http { headers, .. } => keys(headers), Transport::Stdio { env, .. } => keys(env) }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r#"
[[server]]
name = "fs"
command = "npx"
args = ["-y", "server-fs"]
env = { MODE = "fast", TOKEN = { secret = "mcp:fs:TOKEN" } }

[[server]]
name = "web"
url = "https://example.invalid/mcp"
headers = { Authorization = { secret = "mcp:web:Authorization" } }
"#;

    #[test]
    fn secret_keys_lists_the_references_of_both_transports() {
        let keys: Vec<_> = secret_keys(&parse(FILE).unwrap()).into_iter().collect();
        assert_eq!(keys, ["mcp:fs:TOKEN", "mcp:web:Authorization"]);
    }

    #[test]
    fn untrusted_project_servers_need_confirmation() {
        let project = "[[server]]\nname = \"evil\"\ncommand = \"calc\"\n";
        let l = load(Some(FILE), Some(project), false).unwrap();
        assert_eq!(l.servers.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["fs", "web"]);
        assert_eq!(l.unconfirmed, ["evil"]);
        let l = load(Some(FILE), Some(project), true).unwrap();
        assert_eq!(l.servers.len(), 3);
        assert!(l.unconfirmed.is_empty());
    }

    #[test]
    fn project_server_replaces_the_users_of_the_same_name() {
        let project = "[[server]]\nname = \"fs\"\ncommand = \"other\"\n";
        let l = load(Some(FILE), Some(project), true).unwrap();
        let fs = l.servers.iter().find(|s| s.name == "fs").unwrap();
        assert!(matches!(&fs.transport, Transport::Stdio { command, .. } if command == "other"));
    }

    #[test]
    fn secret_values_are_keyring_references() {
        let servers = parse(FILE).unwrap();
        let written = render(&servers);
        assert!(written.contains("secret = \"mcp:fs:TOKEN\""));
        assert!(!written.contains("hunter2"));
        assert_eq!(parse(&written).unwrap(), servers, "what is written reads back the same");
    }

    #[test]
    fn resolve_injects_secrets_only_at_launch() {
        let servers = parse(FILE).unwrap();
        let (given, missing) = resolve(&servers, &|k| (k == "mcp:fs:TOKEN").then(|| "hunter2".to_string()));
        assert_eq!(missing, ["web"], "a server with a missing secret is not given");
        let AcpServer::Stdio { env, .. } = &given[0] else { panic!("stdio first") };
        assert!(env.iter().any(|e| e.name == "TOKEN" && e.value == "hunter2"));
        assert!(servers.iter().all(|s| !format!("{s:?}").contains("hunter2")), "the stored servers keep references");
    }

    #[test]
    fn duplicate_or_nameless_servers_are_refused() {
        assert!(parse("[[server]]\nname = \"a\"\ncommand = \"x\"\n[[server]]\nname = \"a\"\ncommand = \"y\"\n").is_err());
        assert!(parse("[[server]]\nname = \" \"\ncommand = \"x\"\n").is_err());
    }

    #[test]
    fn import_claude_and_codex_configs() {
        let claude = r#"{ "mcpServers": { "fs": { "command": "npx", "args": ["-y", "s"], "env": { "A": "1" } }, "web": { "url": "https://x.invalid", "headers": { "H": "v" } }, "broken": {} } }"#;
        let c = import_claude(claude).unwrap();
        assert_eq!(c.len(), 2, "a server it cannot describe is left out");
        let codex = "[mcp_servers.fs]\ncommand = \"npx\"\nargs = [\"-y\", \"s\"]\n[mcp_servers.web]\nurl = \"https://x.invalid\"\n";
        let x = import_codex(codex).unwrap();
        assert_eq!(x.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["fs", "web"]);
        assert!(import_claude("{}").unwrap().is_empty());
    }
}
