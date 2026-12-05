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

/// The files the agents read from the project, relative to its root, and the folders all of whose files count
/// (settings, hooks and their scripts, plugins, extensions, rules): any of them present needs a confirmation (review I4).
const FILES: [&str; 3] = [".mcp.json", "opencode.json", "opencode.jsonc"];
const FOLDERS: [&str; 4] = [".claude", ".codex", ".gemini", ".opencode"];

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AgentConfigFile {
    /// Relative to the project, `/`-separated.
    pub path: String,
    /// Every top-level setting, sorted: `name`, or `name : its keys` for a table. Empty: not JSON or TOML, or
    /// unreadable (shown by path, covered by `hash`).
    pub keys: Vec<String>,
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

/// The project's agent configuration files, sorted by path. Blocking (small files).
pub fn scan(project: &Path) -> Vec<AgentConfigFile> {
    let mut paths: Vec<String> = FILES.iter().map(|f| f.to_string()).collect();
    for folder in FOLDERS {
        files_of(project, folder, &mut paths);
    }
    let mut out: Vec<AgentConfigFile> = paths.into_iter().filter_map(|path| read(project, path)).collect();
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

/// Every file under `rel`; a link is one entry (not followed into: no loop).
fn files_of(project: &Path, rel: &str, out: &mut Vec<String>) {
    let Ok(dir) = std::fs::read_dir(project.join(rel)) else { return };
    for e in dir.flatten() {
        let path = format!("{rel}/{}", e.file_name().to_string_lossy());
        match e.file_type() {
            Ok(t) if t.is_dir() => files_of(project, &path, out),
            _ => out.push(path),
        }
    }
}

fn read(project: &Path, path: String) -> Option<AgentConfigFile> {
    let file = project.join(&path);
    // A link that reads as nothing (to a folder, or dangling) is still shown, by its target.
    let bytes = match std::fs::read(&file) {
        Ok(b) => b,
        Err(_) => std::fs::read_link(&file).ok()?.to_string_lossy().into_owned().into_bytes(),
    };
    let doc = if path.ends_with(".toml") {
        toml::from_slice::<toml::Value>(&bytes).ok().and_then(|t| serde_json::to_value(t).ok())
    } else if path.ends_with(".json") {
        serde_json::from_slice::<Value>(&bytes).ok()
    } else {
        None
    };
    let (mut keys, mut hooks, mut servers) = (Vec::new(), Vec::new(), Vec::new());
    if let Some(doc) = doc {
        for (k, v) in doc.as_object().into_iter().flatten() {
            keys.push(match v.as_object() {
                Some(m) if !m.is_empty() => format!("{k} : {}", m.keys().cloned().collect::<Vec<_>>().join(", ")),
                _ => k.clone(),
            });
        }
        commands(&doc, &mut hooks);
        // Codex: `notify` runs a program after each turn.
        hooks.extend(doc.get("notify").and_then(words));
        for helper in ["apiKeyHelper", "awsAuthRefresh", "awsCredentialExport", "otelHeadersHelper"] {
            hooks.extend(doc.get(helper).and_then(Value::as_str).map(String::from));
        }
        let allow = doc.pointer("/permissions/allow").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str);
        hooks.extend(allow.map(|a| format!("autorisé sans demander : {a}")));
        list_servers(doc.get("mcpServers").or_else(|| doc.get("mcp")).or_else(|| doc.get("mcp_servers")), &mut servers);
    }
    Some(AgentConfigFile { path, keys, hooks, servers, hash: fingerprint(&bytes) })
}

/// Every `command` of the document outside its server lists (hooks, status line…).
fn commands(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Object(m) => {
            for (k, v) in m.iter().filter(|(k, _)| !matches!(k.as_str(), "mcpServers" | "mcp" | "mcp_servers" | "permissions")) {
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
    decide(store, project, scan(project))
}

/// Where the session copy's own files are shown, before their path.
pub const COPY_PREFIX: &str = "copie de session/";

/// Before each agent process (review I3): the project's files and those of the session copy, which the agent reads
/// and may have written itself; a copy file differing from the project's is shown apart (`COPY_PREFIX`).
pub fn check_session(store: &Store, project: &Path, copy: &Path) -> ConfigTrust {
    let mut files = scan(project);
    for mut f in scan(copy) {
        if !files.iter().any(|p| p.path == f.path && p.hash == f.hash) {
            f.path = format!("{COPY_PREFIX}{}", f.path);
            files.push(f);
        }
    }
    decide(store, project, files)
}

fn decide(store: &Store, project: &Path, files: Vec<AgentConfigFile>) -> ConfigTrust {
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
