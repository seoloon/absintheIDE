//! Agent configuration shipped by the project's repository (conception §8). In programmatic mode the agents run the
//! hooks of `.claude/settings.json` and the servers of `.mcp.json` with no trust box of their own: before a session
//! starts, the files are listed with what they run, and the user confirms them. The confirmation is kept per
//! fingerprint of those files in the approval store (`Store::approve`, preflight F4), asked again when they change.
//! Named `repo_config`: `absinthe_core::trust::Trust` is the project's trust (restricted mode), a separate gate.

use absinthe_i18n::tr;
use std::collections::{BTreeSet, HashSet};
use std::io;
use std::path::Path;

use absinthe_core::persist::{Store, fingerprint};
use serde::Serialize;
use serde_json::Value;

/// The approval kind in the store.
pub const APPROVED: &str = "agent-config-approved";

/// The files the agents read from the project, relative to its root, and the folders all of whose files count
/// (settings, hooks and their scripts, plugins, extensions, rules): any of them present needs a confirmation (review I4).
const FILES: [&str; 5] = [".mcp.json", "opencode.json", "opencode.jsonc", ".env", ".absinthe/mcp.toml"];
const FOLDERS: [&str; 5] = [".claude", ".codex", ".gemini", ".opencode", ".agents"];
/// The default file systems of Windows and macOS ignore case (`.Claude/` is `.claude/`): the guards do too.
pub(crate) const CASELESS: bool = cfg!(any(windows, target_os = "macos"));

/// Whether `rel` (relative, `/`-separated) is agent configuration: one of `FILES` at the root, or anything under one
/// of `FOLDERS` at any depth (nested skills). Case-insensitive where file names are (`CASELESS`).
pub fn is_agent_config(rel: &str) -> bool {
    let is = |a: &str, b: &str| if CASELESS { a.eq_ignore_ascii_case(b) } else { a == b };
    let parts: Vec<&str> = rel.split('/').collect();
    FILES.iter().any(|f| is(rel, f)) || parts[..parts.len() - 1].iter().any(|p| FOLDERS.iter().any(|f| is(p, f)))
}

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

/// The settings files proper, read by the agents even when git ignores them (`settings.local.json` is, by default).
const SETTINGS: [&str; 7] = [".claude/settings.json", ".claude/settings.local.json", ".codex/config.toml", ".gemini/settings.json", ".gemini/.env", ".opencode/opencode.json", ".opencode/opencode.jsonc"];

/// Loaded by Gemini and opencode from where they run, the session copy: judged there only. A tracked one reaches the
/// copy even when ignored; an untracked ignored one is never copied (and, private, is not shown).
const ENV: [&str; 2] = [".env", ".gemini/.env"];

/// The project's agent configuration files, sorted by path. Blocking (walks the tree once).
pub fn scan(project: &Path) -> Vec<AgentConfigFile> {
    scan_in(project, false)
}

/// `FILES`, and every file of the root `FOLDERS` (all of them; in a session copy only `SETTINGS`, the rest being
/// what the agent generates there: opencode's `node_modules`, caches), plus `FOLDERS` nested anywhere (skills). The
/// project is walked with no ignore file, so a repository cannot hide its own configuration (re-review 2, N3); the
/// copy as git sees it. `.git` and `node_modules` are never walked. `ENV` only in the copy.
fn scan_in(root: &Path, copy: bool) -> Vec<AgentConfigFile> {
    let mut paths: BTreeSet<String> = FILES.iter().map(|f| f.to_string()).collect();
    if copy {
        paths.extend(SETTINGS.iter().map(|f| f.to_string()));
    } else {
        FOLDERS.iter().for_each(|folder| files_of(root, folder, &mut paths));
    }
    // One tree walk per launch: 0.66 s warm (1.7 s cold) on AbsintheIDE with its 35 GB `target/` (Task 5), so a
    // build output is not walked when it never reaches a copy: ignored by git with nothing tracked under it. Any
    // other (a tracked `build/.claude/skills/…`) is walked: a repository cannot hide from this gate (review S4); so is
    // one inside an agent folder (a skill named `build`).
    let (root_dir, pruned) = (root.to_path_buf(), ignored_untracked_dirs(root));
    let walk = ignore::WalkBuilder::new(root)
        .standard_filters(copy)
        .hidden(false)
        .parents(false)
        .require_git(false)
        .filter_entry(move |e| match e.file_name().to_str() {
            Some(".git" | "node_modules") => false,
            Some("target" | ".venv" | "dist" | "build") if e.file_type().is_some_and(|t| t.is_dir()) => {
                let rel = e.path().strip_prefix(&root_dir).map(|r| r.to_string_lossy().replace('\\', "/")).unwrap_or_default();
                !pruned.contains(&rel) || is_agent_config(&format!("{rel}/x"))
            }
            _ => true,
        })
        .build();
    for e in walk.flatten() {
        let Ok(rel) = e.path().strip_prefix(root) else { continue };
        let rel = rel.to_string_lossy().replace('\\', "/");
        if !e.file_type().is_some_and(|t| t.is_dir()) && is_agent_config(&rel) {
            paths.insert(rel);
        }
    }
    // One entry per file where names ignore case (`.ENV` found by the walk, `.env` from `FILES`).
    let fold = |p: &str| if CASELESS { p.to_lowercase() } else { p.to_string() };
    let mut seen = BTreeSet::new();
    let paths = paths.into_iter().filter(|p| seen.insert(fold(p)) && (copy || !ENV.contains(&fold(p).as_str())));
    paths.filter_map(|path| read(root, path)).collect()
}

/// The folders git ignores with nothing tracked under them, `/`-separated from `root` (git lists them whole and does
/// not walk them). A read: no `core.fsmonitor` (an untrusted clone's config runs nothing), no optional lock. No git or
/// not a repository: none, everything is walked. The IDE's own `GIT_DIR` / `GIT_WORK_TREE` / `GIT_INDEX_FILE`
/// (started from a hook) would point git at another repository: removed.
fn ignored_untracked_dirs(root: &Path) -> HashSet<String> {
    let mut cmd = absinthe_core::process::command(Path::new("git"));
    cmd.env_remove("GIT_DIR").env_remove("GIT_WORK_TREE").env_remove("GIT_INDEX_FILE");
    cmd.args(["-c", "core.fsmonitor=false", "ls-files", "-z", "--others", "--ignored", "--exclude-standard", "--directory"]).current_dir(root).env("GIT_OPTIONAL_LOCKS", "0");
    match cmd.as_std_mut().output() {
        Ok(out) if out.status.success() => out.stdout.split(|b| *b == 0).filter_map(|p| std::str::from_utf8(p).ok()?.strip_suffix('/')).map(str::to_string).collect(),
        _ => HashSet::new(),
    }
}

/// Every file under `rel`; a link is one entry (not followed into: no loop).
fn files_of(project: &Path, rel: &str, out: &mut BTreeSet<String>) {
    let Ok(dir) = std::fs::read_dir(project.join(rel)) else { return };
    for e in dir.flatten() {
        let path = format!("{rel}/{}", e.file_name().to_string_lossy());
        match e.file_type() {
            Ok(t) if t.is_dir() => files_of(project, &path, out),
            _ => {
                out.insert(path);
            }
        }
    }
}

/// `None` only when nothing is there; a file that cannot be read is shown as such (fail closed).
fn read(project: &Path, path: String) -> Option<AgentConfigFile> {
    let file = project.join(&path);
    std::fs::symlink_metadata(&file).ok()?;
    // A link that reads as nothing (to a folder, or dangling) is still shown, by its target.
    let bytes = match std::fs::read(&file).or_else(|e| std::fs::read_link(&file).map(|t| t.to_string_lossy().into_owned().into_bytes()).map_err(|_| e)) {
        Ok(b) => b,
        Err(e) => {
            let hash = fingerprint(format!("\0illisible\0{e}").as_bytes());
            return Some(AgentConfigFile { path, keys: vec![tr!("rs.agents.repo_config.unreadable", e = e)], hooks: vec![], servers: vec![], hash });
        }
    };
    let doc = if path.ends_with(".toml") {
        toml::from_slice::<toml::Value>(&bytes).ok().and_then(|t| serde_json::to_value(t).ok())
    } else if path.ends_with(".json") || path.ends_with(".jsonc") {
        serde_json::from_slice::<Value>(&bytes).ok().or_else(|| serde_json::from_str(&plain_json(&String::from_utf8_lossy(&bytes))).ok())
    } else {
        None
    };
    let (mut keys, mut hooks, mut servers) = (Vec::new(), Vec::new(), Vec::new());
    if let Some(doc) = doc {
        for (k, v) in doc.as_object().into_iter().flatten() {
            keys.push(match v.as_object() {
                Some(m) if !m.is_empty() => {
                    let mut inner: Vec<&str> = m.keys().map(String::as_str).collect();
                    inner.sort_unstable();
                    format!("{k} : {}", inner.join(", "))
                }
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
        hooks.extend(allow.map(|a| tr!("rs.agents.repo_config.allowed_without_asking", a = a)));
        list_servers(doc.get("mcpServers").or_else(|| doc.get("mcp")).or_else(|| doc.get("mcp_servers")), &mut servers);
    }
    // serde_json keeps the file's order when a crate of the app asks for it (`preserve_order`).
    keys.sort_unstable();
    servers.sort_unstable();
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

/// JSON with comments and trailing commas (opencode.jsonc, Gemini's settings) as plain JSON; strings kept as written.
fn plain_json(text: &str) -> String {
    let c: Vec<char> = text.chars().collect();
    let (mut out, mut i, mut comma) = (String::with_capacity(text.len()), 0, None::<usize>);
    while i < c.len() {
        match (c[i], c.get(i + 1)) {
            ('/', Some('/')) => {
                while i < c.len() && c[i] != '\n' {
                    i += 1;
                }
                continue;
            }
            ('/', Some('*')) => {
                i += 2;
                while i < c.len() && !(c[i] == '*' && c.get(i + 1) == Some(&'/')) {
                    i += 1;
                }
                i += 2;
                continue;
            }
            (ch, _) if ch.is_whitespace() => out.push(ch),
            (ch @ ('}' | ']'), _) => {
                if let Some(k) = comma.take() {
                    out.remove(k);
                }
                out.push(ch);
            }
            (',', _) => {
                comma = Some(out.len());
                out.push(',');
            }
            ('"', _) => {
                comma = None;
                out.push('"');
                i += 1;
                while i < c.len() && c[i] != '"' {
                    if c[i] == '\\' {
                        out.push('\\');
                        i += 1;
                    }
                    if let Some(&ch) = c.get(i) {
                        out.push(ch);
                    }
                    i += 1;
                }
                if i < c.len() {
                    out.push('"');
                }
            }
            (ch, _) => {
                comma = None;
                out.push(ch);
            }
        }
        i += 1;
    }
    out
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
    for mut f in scan_in(copy, true) {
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
