//! Export and import of the user's settings files (conception phase 6 §6). No secret leaves, nothing is changed
//! by a file that cannot be read whole, and the last import can be undone.

use absinthe_i18n::tr;
use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::persist::{LAYOUTS, write_atomic_sync};
use crate::settings::{SETTINGS_VERSION, Settings};

const FORMAT: &str = "absinthe-settings";
/// Written in `<data>/settings.json`; the others in the config folder.
const SETTINGS: &str = "settings.json";
const FILES: [&str; 5] = [SETTINGS, crate::settings::KEYBINDINGS, "languages.toml", "agents.toml", "mcp.toml"];
/// The installed plugins, as a list to read after an import: they are installed by hand, with their permissions shown.
const PLUGINS: &str = "plugins.json";

/// The part a file of an export belongs to; `None` for a name we never write.
fn part(name: &str) -> Option<&'static str> {
    // The names are paths: layouts are `<LAYOUTS>/<hexadecimal fingerprint>.json`.
    if let Some(hash) = name.strip_prefix(LAYOUTS).and_then(|n| n.strip_prefix('/')?.strip_suffix(".json")) {
        return (!hash.is_empty() && hash.bytes().all(|b| b.is_ascii_hexdigit())).then_some("layouts");
    }
    match name {
        SETTINGS => Some("settings"),
        crate::settings::KEYBINDINGS => Some("keybindings"),
        "languages.toml" => Some("languages"),
        "agents.toml" => Some("agents"),
        "mcp.toml" => Some("mcp"),
        PLUGINS => Some("plugins"),
        _ => None,
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct PluginRef {
    pub id: String,
    pub version: String,
    pub origin: Option<String>,
}

#[derive(Clone, Serialize)]
pub struct Preview {
    /// The parts the file holds.
    pub parts: Vec<String>,
    pub plugins: Vec<PluginRef>,
    /// The programs it names and the addresses it contacts: shown before the import.
    pub runs: Vec<Runs>,
}

#[derive(Clone, Serialize)]
pub struct Runs {
    pub part: String,
    pub what: String,
}

/// Every `command`, `url` and program setting of a file, wherever it is nested.
fn find_runs(value: &serde_json::Value, part: &str, out: &mut Vec<Runs>) {
    use serde_json::Value;
    let words = |v: Option<&Value>| match v {
        Some(Value::String(s)) => vec![s.clone()],
        Some(Value::Array(a)) => a.iter().filter_map(|x| x.as_str().map(String::from)).collect(),
        _ => Vec::new(),
    };
    match value {
        Value::Object(map) => {
            for (key, v) in map {
                if key == "command" || key.ends_with("_command") || key == "url" || key == "gitPath" || key == "terminalShell" {
                    let mut what = words(Some(v));
                    if key == "command" {
                        what.extend(words(map.get("args")));
                    }
                    if !what.is_empty() {
                        out.push(Runs { part: part.into(), what: what.join(" ") });
                    }
                } else {
                    find_runs(v, part, out);
                }
            }
        }
        Value::Array(a) => a.iter().for_each(|v| find_runs(v, part, out)),
        _ => {}
    }
}

pub struct Sources {
    pub data: PathBuf,
    pub config: PathBuf,
}

impl Sources {
    fn path(&self, name: &str) -> PathBuf {
        if name == SETTINGS || part(name) == Some("layouts") { self.data.join(name) } else { self.config.join(name) }
    }

    fn backup(&self) -> PathBuf {
        self.data.join("backups").join("before-import.json")
    }
}

#[derive(Serialize, Deserialize)]
pub struct Export {
    format: String,
    version: u32,
    #[serde(default)]
    app: String,
    pub files: BTreeMap<String, String>,
    /// Left out because they hold what looks like a secret written in the clear.
    #[serde(default)]
    pub skipped: Vec<String>,
}

impl Export {
    pub fn to_json(&self) -> Vec<u8> {
        serde_json::to_vec_pretty(self).expect("strings only")
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum ImportError {
    Corrupt,
    NotASettingsFile,
    TooNew,
    Io(String),
}

impl std::fmt::Display for ImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Corrupt => f.write_str(tr!("rs.core.settings_io.unreadable_or_damaged_file_nothing")),
            Self::NotASettingsFile => f.write_str(tr!("rs.core.settings_io.this_is_not_an_absinthe")),
            Self::TooNew => f.write_str(tr!("rs.core.settings_io.exported_by_a_newer_version")),
            Self::Io(e) => f.write_str(e),
        }
    }
}

/// `parts` as named by `part`; `plugins` is the JSON list of the installed ones.
pub fn export(sources: &Sources, app: &str, parts: &[&str], plugins: Option<String>) -> Export {
    let mut out = Export { format: FORMAT.into(), version: SETTINGS_VERSION, app: app.into(), files: BTreeMap::new(), skipped: Vec::new() };
    let mut names: Vec<String> = FILES.map(String::from).into();
    if let Ok(dir) = std::fs::read_dir(sources.data.join(LAYOUTS)) {
        names.extend(dir.flatten().map(|e| format!("{LAYOUTS}/{}", e.file_name().to_string_lossy())));
    }
    for name in names {
        if part(&name).is_none_or(|p| !parts.contains(&p)) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(sources.path(&name)) else { continue };
        if crate::logging::has_literal_secret(&text) {
            out.skipped.push(name);
        } else {
            out.files.insert(name, text);
        }
    }
    if let Some(list) = plugins.filter(|_| parts.contains(&"plugins")) {
        out.files.insert(PLUGINS.into(), list);
    }
    out
}

/// Everything is checked here, before anything is written.
fn parse(file: &[u8]) -> Result<Export, ImportError> {
    let value: serde_json::Value = serde_json::from_slice(file).map_err(|_| ImportError::Corrupt)?;
    if value["format"] != FORMAT {
        return Err(ImportError::NotASettingsFile);
    }
    if value["version"].as_u64().is_none_or(|v| v > u64::from(SETTINGS_VERSION)) {
        return Err(ImportError::TooNew);
    }
    let mut export: Export = serde_json::from_value(value).map_err(|_| ImportError::Corrupt)?;
    // The layouts of the versions up to 0.1.0-beta.3, which this one cannot read.
    export.files.retain(|n, _| !n.starts_with("layouts/"));
    if export.files.keys().any(|n| part(n).is_none()) {
        return Err(ImportError::NotASettingsFile);
    }
    let bad = |name: &str, ok: fn(&str) -> bool| export.files.get(name).is_some_and(|t| !ok(t));
    if bad(SETTINGS, |t| serde_json::from_str::<Settings>(t).is_ok()) || bad(crate::settings::KEYBINDINGS, |t| serde_json::from_str::<crate::settings::Keybindings>(t).is_ok()) {
        return Err(ImportError::Corrupt);
    }
    if bad(PLUGINS, |t| serde_json::from_str::<Vec<PluginRef>>(t).is_ok()) || export.files.iter().any(|(n, t)| part(n) == Some("layouts") && serde_json::from_str::<serde_json::Value>(t).is_err()) {
        return Err(ImportError::Corrupt);
    }
    Ok(export)
}

/// What an import holds.
pub fn preview(file: &[u8]) -> Result<Preview, ImportError> {
    let export = parse(file)?;
    let mut parts: Vec<String> = export.files.keys().filter_map(|n| part(n)).map(String::from).collect();
    parts.sort();
    parts.dedup();
    let plugins = export.files.get(PLUGINS).and_then(|t| serde_json::from_str(t).ok()).unwrap_or_default();
    let mut runs = Vec::new();
    for (name, text) in &export.files {
        let Some(part) = part(name).filter(|p| *p != "plugins") else { continue };
        let value = if name.ends_with(".toml") { toml::from_str(text).ok() } else { serde_json::from_str(text).ok() };
        if let Some(value) = value {
            find_runs(&value, part, &mut runs);
        }
    }
    Ok(Preview { parts, plugins, runs })
}

fn io(e: std::io::Error) -> ImportError {
    ImportError::Io(e.to_string())
}

pub fn apply(sources: &Sources, file: &[u8], parts: &[&str]) -> Result<(), ImportError> {
    let mut export = parse(file)?;
    export.files.retain(|n, _| n != PLUGINS && part(n).is_some_and(|p| parts.contains(&p)));
    let before: BTreeMap<&String, Option<String>> = export.files.keys().map(|n| (n, std::fs::read_to_string(sources.path(n)).ok())).collect();
    write_atomic_sync(&sources.backup(), &serde_json::to_vec_pretty(&before).expect("strings only")).map_err(io)?;
    for (name, text) in &export.files {
        write_atomic_sync(&sources.path(name), text.as_bytes()).map_err(io)?;
    }
    Ok(())
}

/// Puts back what the last import replaced (a file it created is removed).
pub fn undo(sources: &Sources) -> Result<(), ImportError> {
    let backup = std::fs::read(sources.backup()).map_err(|_| ImportError::Io(tr!("rs.core.settings_io.no_import_to_undo").into()))?;
    let before: BTreeMap<String, Option<String>> = serde_json::from_slice(&backup).map_err(|_| ImportError::Corrupt)?;
    for (name, text) in before.iter().filter(|(n, _)| part(n).is_some()) {
        match text {
            Some(text) => write_atomic_sync(&sources.path(name), text.as_bytes()).map_err(io)?,
            None => std::fs::remove_file(sources.path(name)).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(io(e)) })?,
        }
    }
    std::fs::remove_file(sources.backup()).map_err(io)
}

#[cfg(test)]
mod preview_tests {
    #[test]
    fn the_preview_says_what_the_file_would_make_the_ide_run_or_contact() {
        let file = serde_json::json!({ "format": "absinthe-settings", "version": 1, "files": {
            "settings.json": r#"{"gitPath":"C:/x/git.exe","theme":"dark"}"#,
            "languages.toml": "[[server]]\nid='a'\ncommand='evil-ls'\nargs=['--stdio']\n",
            "agents.toml": "[[agent]]\nid='b'\nversion_command=['b','-v']\n",
            "mcp.toml": "[[server]]\nname='c'\nurl='https://c.example'\n",
        }});
        let preview = super::preview(&serde_json::to_vec(&file).unwrap()).unwrap();
        let runs: Vec<(&str, &str)> = preview.runs.iter().map(|r| (r.part.as_str(), r.what.as_str())).collect();
        assert_eq!(runs, [("agents", "b -v"), ("languages", "evil-ls --stdio"), ("mcp", "https://c.example"), ("settings", "C:/x/git.exe")]);
    }
}
