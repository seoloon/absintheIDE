//! The IDE's permission rules (conception §6): before a card is shown, the core decides what it can. A rule is a kind
//! of tool and a pattern: words for a command, where a `*` word matches any run of words (preflight F30), or a glob on
//! the path relative to the session copy. « Jamais » applies if any command of the line matches; « Toujours » only to
//! one simple command (`&&`, `|`, `$(`, `>`… are always asked: preflight F3). A command that cannot be read is asked.
//! Rules live in `<config>/agent-rules.toml` (global) and the data folder (per project), never in the repository: a
//! cloned project cannot grant itself anything.

use std::io;
use std::path::{Path, PathBuf};

use absinthe_core::persist::{Store, write_atomic_sync};
use absinthe_core::project::normalize;
use absinthe_core::quote::shell_quote_for;
use absinthe_core::terminal::launch::ShellKind;
use absinthe_project::complete::{command_parts, commands};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::acp::types::{ToolCallContent, ToolCallUpdate, ToolKind};
use crate::repo_config;

/// The project's rules in the data folder (`Store::save_project`, preflight F4).
pub const PROJECT_RULES: &str = "agent-rules";
/// The global rules' file, in the config folder.
pub const GLOBAL_FILE: &str = "agent-rules.toml";

/// Agents' commands come from either shell (Claude Code uses Git Bash on Windows): a line is read by both.
const SHELLS: [ShellKind; 2] = [ShellKind::PowerShell, ShellKind::Bash];

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    Always,
    Ask,
    Never,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    Global,
    #[default]
    Project,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Rule {
    pub kind: ToolKind,
    pub pattern: String,
    pub verdict: Verdict,
    /// Set by where the rule was read from.
    #[serde(default)]
    pub scope: Scope,
}

/// What a permission request asks, as far as the rules are concerned.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct PermissionRequestView {
    pub kind: ToolKind,
    /// The command line of an `execute` request; `None` when the request carries none the IDE can read.
    pub command: Option<String>,
    /// Absolute, or relative to the session copy.
    pub paths: Vec<PathBuf>,
}

impl PermissionRequestView {
    /// Read from the request's tool call (merged with what the agent announced of that call before).
    pub fn of(call: &ToolCallUpdate) -> Self {
        let raw = call.raw_input.as_ref();
        let command = raw.and_then(|r| r.get("command")).and_then(command_text);
        let mut paths: Vec<PathBuf> = call.locations.iter().flatten().map(|l| PathBuf::from(&l.path)).collect();
        paths.extend(call.content.iter().flatten().filter_map(|c| match c {
            ToolCallContent::Diff(d) => Some(PathBuf::from(&d.path)),
            _ => None,
        }));
        paths.extend(["file_path", "path", "notebook_path"].iter().filter_map(|k| raw?.get(*k)?.as_str()).map(PathBuf::from));
        paths.sort();
        paths.dedup();
        PermissionRequestView { kind: call.kind.unwrap_or_default(), command, paths }
    }
}

/// `rawInput.command`: a line, or `[shell, "-c", line]`. Another argument list is not read: its quoting is lost.
/// shortcut: the request's `title` is never read as a command (adapters decorate it); read it if an agent sends
/// commands only there.
fn command_text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Array(a) => match a.iter().map(Value::as_str).collect::<Option<Vec<_>>>()?.as_slice() {
            [_, flag, line] if matches!(*flag, "-c" | "-lc") => Some(line.to_string()),
            _ => None,
        },
        _ => None,
    }
}

/// The verdict for `req`: « Jamais » first, then « Demander », then « Toujours »; none matches: ask.
pub fn evaluate(rules: &[Rule], req: &PermissionRequestView, copy_root: &Path) -> Verdict {
    decide(rules, req, copy_root).0
}

/// `evaluate`, with the rule that decided (`None`: no rule, or the shipped refusal of paths outside the copy).
pub fn decide<'a>(rules: &'a [Rule], req: &PermissionRequestView, copy_root: &Path) -> (Verdict, Option<&'a Rule>) {
    let of_kind = || rules.iter().filter(|r| r.kind == req.kind);
    let first = |verdict: Verdict, matches: &dyn Fn(&Rule) -> bool| of_kind().find(|r| r.verdict == verdict && matches(r)).map(|r| (verdict, Some(r)));
    if req.kind == ToolKind::Execute {
        let Some(line) = &req.command else { return (Verdict::Ask, None) };
        let parts: Vec<Vec<String>> = SHELLS.iter().flat_map(|s| command_parts(line, *s)).collect();
        if let Some(d) = first(Verdict::Never, &|r| pattern_words(&r.pattern).is_some_and(|p| parts.iter().any(|w| loose_match(&p, w)))) {
            return d;
        }
        let Some(simple) = simple_command(line) else { return (Verdict::Ask, None) };
        let matches = |r: &Rule| pattern_words(&r.pattern).is_some_and(|p| simple.iter().all(|w| wild(&p, w)));
        return first(Verdict::Ask, &matches).or_else(|| first(Verdict::Always, &matches)).unwrap_or((Verdict::Ask, None));
    }
    let located: Vec<(bool, String)> = req.paths.iter().map(|p| locate(copy_root, p)).collect();
    let outside = located.iter().any(|(inside, _)| !inside);
    if outside && matches!(req.kind, ToolKind::Edit | ToolKind::Delete | ToolKind::Move) {
        return (Verdict::Never, None);
    }
    if located.is_empty() {
        return (Verdict::Ask, None);
    }
    let globs = |r: &Rule| globset::GlobBuilder::new(&r.pattern).literal_separator(true).case_insensitive(crate::repo_config::CASELESS).build().ok().map(|g| g.compile_matcher());
    let any = |r: &Rule| globs(r).is_some_and(|g| located.iter().any(|(_, k)| g.is_match(k)));
    let all = |r: &Rule| globs(r).is_some_and(|g| located.iter().all(|(_, k)| g.is_match(k)));
    if let Some(d) = first(Verdict::Never, &any) {
        return d;
    }
    // Outside the copy no rule grants anything (review S2): the user sees it.
    if outside {
        return (Verdict::Ask, None);
    }
    if located.iter().any(|(_, k)| guarded(req.kind, k)) {
        return (Verdict::Ask, None);
    }
    first(Verdict::Ask, &all).or_else(|| first(Verdict::Always, &all)).unwrap_or((Verdict::Ask, None))
}

/// The rule « Toujours pour ce projet » creates for `req`: its exact command when it is one simple command (and no
/// word is `*`, which would become a wildcard), or its one path in the copy. `None`: nothing to grant for good.
pub fn rule_for(req: &PermissionRequestView, copy_root: &Path) -> Option<Rule> {
    let pattern = if req.kind == ToolKind::Execute {
        let words = simple_command(req.command.as_deref()?)?;
        // The same words in both shells, or the rule would not say what the user saw.
        if words.iter().any(|w| *w != words[0]) || words[0].iter().any(|w| w == "*") {
            return None;
        }
        words[0].iter().map(|w| shell_quote_for(ShellKind::Bash, w).ok()).collect::<Option<Vec<_>>>()?.join(" ")
    } else {
        let [path] = req.paths.as_slice() else { return None };
        let (inside, rel) = locate(copy_root, path);
        if !inside || rel.is_empty() || guarded(req.kind, &rel) {
            return None;
        }
        globset::escape(&rel)
    };
    Some(Rule { kind: req.kind, pattern, verdict: Verdict::Always, scope: Scope::Project })
}

/// A change to the agent's own configuration in the copy, which its process may reload mid-session: always asked.
fn guarded(kind: ToolKind, rel: &str) -> bool {
    // A short (8.3) name of a missing file may stand for any long one (N2).
    let short = cfg!(windows) && rel.as_bytes().windows(2).any(|w| w[0] == b'~' && w[1].is_ascii_digit());
    matches!(kind, ToolKind::Edit | ToolKind::Delete | ToolKind::Move) && (short || repo_config::is_agent_config(rel))
}

/// The one command of `line` as each shell reads it; `None` if either reads more than one, or more than commands.
fn simple_command(line: &str) -> Option<Vec<Vec<String>>> {
    // A `.cmd`/`.bat` shim hands the line to cmd.exe, which reads these even inside quotes (re-review): `'a"&b'`.
    if cfg!(windows) && line.contains(['&', '|', '<', '>', '^', '%', '"']) {
        return None;
    }
    SHELLS.iter().map(|s| commands(line, *s).filter(|c| c.len() == 1).map(|mut c| c.remove(0))).collect()
}

/// A command pattern's words (read as a POSIX line); `None` if it is not one command.
fn pattern_words(pattern: &str) -> Option<Vec<String>> {
    commands(pattern, ShellKind::Bash).filter(|c| c.len() == 1).map(|mut c| c.remove(0))
}

/// `words` against `pattern`, where a `*` word matches any run of words (none included).
fn wild(pattern: &[String], words: &[String]) -> bool {
    match pattern.split_first() {
        None => words.is_empty(),
        Some((p, rest)) if p == "*" => (0..=words.len()).any(|i| wild(rest, &words[i..])),
        Some((p, rest)) => words.split_first().is_some_and(|(w, more)| w == p && wild(rest, more)),
    }
}

/// For a refusal: case, the program's folder and extension, and variables set before it do not hide the command.
fn loose_match(pattern: &[String], words: &[String]) -> bool {
    let fold = |w: &[String]| -> Vec<String> {
        let skip = w.iter().take_while(|w| is_assignment(w)).count();
        let mut out: Vec<String> = w[skip..].iter().map(|w| w.to_lowercase()).collect();
        if let Some(first) = out.first_mut().filter(|f| *f != "*") {
            *first = program_name(first);
        }
        out
    };
    wild(&fold(pattern), &fold(words))
}

/// `C:\…\git.exe`, `./git`, `git.cmd` → `git`.
fn program_name(word: &str) -> String {
    let file = word.rsplit(['/', '\\']).next().unwrap_or(word);
    [".exe", ".cmd", ".bat", ".ps1"].iter().find_map(|e| file.strip_suffix(e)).unwrap_or(file).to_string()
}

/// `NAME=value`, set for the command that follows.
fn is_assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        name.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

/// `p` (relative: to the copy), resolved: whether it is inside the copy, and the text globs match (relative to the
/// copy, else absolute), `/`-separated, case-folded where file names ignore case. A link or junction in the copy that leads outside, or
/// that cannot be resolved (dangling), is outside (review S2).
fn locate(copy_root: &Path, p: &Path) -> (bool, String) {
    let text = |p: &Path| {
        let s = p.to_string_lossy().replace('\\', "/");
        if crate::repo_config::CASELESS { s.to_lowercase() } else { s }
    };
    let full = copy_root.join(p);
    let (Some(path), Some(root)) = (resolve(&full), resolve(copy_root)) else { return (false, text(&normalize(&full))) };
    let (path, root) = (text(&path), text(&root));
    let root = root.trim_end_matches('/');
    match path.strip_prefix(root) {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => (true, rest.trim_start_matches('/').to_string()),
        _ => (false, path),
    }
}

/// `p` as the file system reaches it, component by component: each existing one resolved (links, junctions), missing
/// ones kept as written. `None`, which the caller reads as outside, for a `..`, a Windows alias (`:`, trailing dot or
/// space), or an existing component that cannot be resolved (a dangling link, no access). Without Windows' verbatim
/// prefix.
fn resolve(p: &Path) -> Option<PathBuf> {
    use std::path::Component;
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            // Applied before links by Windows and lexical agents, after them by the file system (re-review 2, N1).
            Component::ParentDir => return None,
            Component::Prefix(_) | Component::RootDir => out.push(c),
            // Windows drops trailing dots and spaces, and `:` names a stream: an alias of another name (N2).
            Component::Normal(name) if cfg!(windows) && name.to_str().is_none_or(|n| n.contains(':') || n.ends_with(['.', ' '])) => return None,
            Component::Normal(name) => {
                out.push(name);
                match std::fs::symlink_metadata(&out) {
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    Err(_) => return None,
                    Ok(_) => {
                        let found = std::fs::canonicalize(&out).ok()?.to_string_lossy().into_owned();
                        out = PathBuf::from(match (found.strip_prefix(r"\\?\UNC\"), found.strip_prefix(r"\\?\")) {
                            (Some(unc), _) => format!(r"\\{unc}"),
                            (None, Some(local)) => local.to_string(),
                            _ => found.clone(),
                        });
                    }
                }
            }
        }
    }
    Some(out)
}

/// Shipped with the IDE, editable in the global list: refusals only, never a grant (conception §6). They guard
/// against « Toujours » rules and modes, they are not a sandbox (`rm -fr`, `ri -r` differ from them).
pub fn shipped() -> Vec<Rule> {
    ["git push *", "git reset --hard *", "rm -rf *", "Remove-Item * -Recurse *"]
        .into_iter()
        .map(|p| Rule { kind: ToolKind::Execute, pattern: p.into(), verdict: Verdict::Never, scope: Scope::Global })
        .collect()
}

#[derive(Serialize, Deserialize, Default)]
struct RulesFile {
    #[serde(default)]
    rules: Vec<Rule>,
}

/// The global rules: the shipped ones until the user saves a list (an unreadable file too: refusals stay on).
pub fn load_global(config_dir: &Path) -> Vec<Rule> {
    let read = std::fs::read_to_string(config_dir.join(GLOBAL_FILE)).ok().map(|t| toml::from_str::<RulesFile>(&t));
    match read {
        Some(Ok(f)) => f.rules.into_iter().map(|r| Rule { scope: Scope::Global, ..r }).collect(),
        _ => shipped(),
    }
}

pub fn save_global(config_dir: &Path, rules: &[Rule]) -> io::Result<()> {
    let text = toml::to_string(&RulesFile { rules: rules.iter().map(|r| Rule { scope: Scope::Global, ..r.clone() }).collect() }).map_err(io::Error::other)?;
    write_atomic_sync(&config_dir.join(GLOBAL_FILE), text.as_bytes())
}

/// The project's rules, from the data folder only.
pub fn load_project(store: &Store, root: &Path) -> Vec<Rule> {
    store.load_project::<Vec<Rule>>(root, PROJECT_RULES).unwrap_or_default().into_iter().map(|r| Rule { scope: Scope::Project, ..r }).collect()
}

pub fn save_project(store: &Store, root: &Path, rules: &[Rule]) -> io::Result<()> {
    store.save_project(root, PROJECT_RULES, &rules)
}

/// Global and project rules together.
pub fn load(config_dir: &Path, store: &Store, root: &Path) -> Vec<Rule> {
    let mut all = load_global(config_dir);
    all.extend(load_project(store, root));
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn request_view_reads_command_and_paths() {
        let call: ToolCallUpdate = serde_json::from_value(json!({
            "toolCallId": "t1", "kind": "edit", "locations": [{"path": "/c/src/a.rs"}],
            "content": [{"type": "diff", "path": "/c/src/b.rs", "newText": "x"}], "rawInput": {"file_path": "/c/src/a.rs"}
        }))
        .unwrap();
        let v = PermissionRequestView::of(&call);
        assert_eq!((v.kind, v.command, v.paths), (ToolKind::Edit, None, vec![PathBuf::from("/c/src/a.rs"), PathBuf::from("/c/src/b.rs")]));
        assert_eq!(command_text(&json!("cargo check")).as_deref(), Some("cargo check"));
        assert_eq!(command_text(&json!(["bash", "-lc", "cargo check && ls"])).as_deref(), Some("cargo check && ls"));
        assert_eq!(command_text(&json!(["cargo", "check"])), None);
        assert!(is_assignment("RUSTFLAGS=-D") && !is_assignment("--x=1") && !is_assignment("=x"));
    }
}
