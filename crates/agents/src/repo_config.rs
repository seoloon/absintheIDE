//! Agent configuration shipped by the project's repository (conception §8). In programmatic mode the agents run the
//! hooks of `.claude/settings.json` and the servers of `.mcp.json` with no trust box of their own: before a session
//! starts, the files are listed with what they run, and the user confirms them. The confirmation is kept per
//! fingerprint of those files in the approval store (`Store::approve`, preflight F4), asked again when they change.
//! Named `repo_config`: `absinthe_core::trust::Trust` is the project's trust (restricted mode), a separate gate.

use std::io;
use std::path::Path;

use absinthe_core::persist::{Store, fingerprint};
use serde::Serialize;
use serde_json::Value;

/// The approval kind in the store.
pub const APPROVED: &str = "agent-config-approved";

/// The files each agent reads from the project, relative to its root. `.codex/`: every file of the folder.
const FILES: [&str; 5] = [".claude/settings.json", ".claude/settings.local.json", ".mcp.json", "opencode.json", ".gemini/settings.json"];

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AgentConfigFile {
    /// Relative to the project, `/`-separated.
    pub path: String,
    /// The commands it runs (hooks, helpers) or lets the agent run unasked (allow-lists), as written.
    pub hooks: Vec<String>,
    /// `name : command args` or `name : url`.
    pub servers: Vec<String>,
    /// SHA-256 of the bytes shown: what a confirmation covers.
    pub hash: String,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "state", content = "files", rename_all = "camelCase")]
pub enum ConfigTrust {
    Trusted,
    NeedsConfirmation(Vec<AgentConfigFile>),
}

/// The project's agent configuration files that run something, sorted by path. Blocking (small files).
pub fn scan(project: &Path) -> Vec<AgentConfigFile> {
    let mut paths: Vec<String> = FILES.iter().map(|f| f.to_string()).collect();
    if let Ok(dir) = std::fs::read_dir(project.join(".codex")) {
        paths.extend(dir.flatten().filter(|e| e.path().is_file()).map(|e| format!(".codex/{}", e.file_name().to_string_lossy())));
    }
    let mut out: Vec<AgentConfigFile> = paths.into_iter().filter_map(|path| read(project, path)).collect();
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

fn read(project: &Path, path: String) -> Option<AgentConfigFile> {
    let bytes = std::fs::read(project.join(&path)).ok()?;
    let (mut hooks, mut servers) = (Vec::new(), Vec::new());
    let claude = path.starts_with(".claude/");
    if path.ends_with(".toml") {
        if let Ok(doc) = toml::from_slice::<toml::Value>(&bytes).map(|t| serde_json::to_value(t).unwrap_or_default()) {
            // Codex: `notify` runs a program after each turn; `[mcp_servers.<name>]`.
            hooks.extend(doc.get("notify").and_then(words));
            list_servers(doc.get("mcp_servers"), &mut servers);
        }
    } else if path.ends_with(".json") {
        match serde_json::from_slice::<Value>(&bytes) {
            Ok(doc) => {
                commands(&doc, &mut hooks);
                for helper in ["apiKeyHelper", "awsAuthRefresh", "awsCredentialExport", "otelHeadersHelper"] {
                    hooks.extend(doc.get(helper).and_then(Value::as_str).map(String::from));
                }
                let allow = doc.pointer("/permissions/allow").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str);
                hooks.extend(allow.map(|a| format!("autorisé sans demander : {a}")));
                list_servers(doc.get("mcpServers").or_else(|| doc.get("mcp")), &mut servers);
            }
            // Unreadable here, maybe not for the agent: shown, with nothing listed.
            Err(_) => return Some(AgentConfigFile { path, hooks, servers, hash: fingerprint(&bytes) }),
        }
    }
    // Claude Code's settings are mostly harmless (model, theme): asked only when they run or allow something.
    if claude && hooks.is_empty() {
        return None;
    }
    Some(AgentConfigFile { path, hooks, servers, hash: fingerprint(&bytes) })
}

/// Every `command` of the document outside its server lists (hooks, status line…).
fn commands(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Object(m) => {
            for (k, v) in m.iter().filter(|(k, _)| !matches!(k.as_str(), "mcpServers" | "mcp" | "permissions")) {
                match (k.as_str(), words(v)) {
                    ("command", Some(c)) => out.push(c),
                    _ => commands(v, out),
                }
            }
        }
        Value::Array(a) => a.iter().for_each(|v| commands(v, out)),
        _ => {}
    }
}

fn list_servers(map: Option<&Value>, out: &mut Vec<String>) {
    for (name, s) in map.and_then(Value::as_object).into_iter().flatten() {
        let command = s.get("command").and_then(words).map(|c| {
            let args = s.get("args").and_then(words).unwrap_or_default();
            if args.is_empty() { c } else { format!("{c} {args}") }
        });
        let what = command.or_else(|| s.get("url").or_else(|| s.get("httpUrl")).and_then(Value::as_str).map(String::from)).unwrap_or_else(|| s.to_string());
        out.push(format!("{name} : {what}"));
    }
}

/// A string, or an array of strings joined by spaces.
fn words(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Array(a) => a.iter().map(Value::as_str).collect::<Option<Vec<_>>>().map(|w| w.join(" ")),
        _ => None,
    }
}

/// The fingerprint of a set of files as shown: each path and the hash of its bytes.
fn set_hash(files: &[AgentConfigFile]) -> String {
    fingerprint(files.iter().map(|f| format!("{}\0{}\n", f.path, f.hash)).collect::<String>().as_bytes())
}

/// Whether a session may start without asking: no file, or the same files the user confirmed.
pub fn check(store: &Store, project: &Path) -> ConfigTrust {
    let files = scan(project);
    if files.is_empty() || store.is_approved(project, APPROVED, &set_hash(&files)) {
        ConfigTrust::Trusted
    } else {
        ConfigTrust::NeedsConfirmation(files)
    }
}

/// « Faire confiance et démarrer »: `files` as they were shown (a later change is asked again).
pub fn approve(store: &Store, project: &Path, files: &[AgentConfigFile]) -> io::Result<()> {
    store.approve(project, APPROVED, &set_hash(files))
}
