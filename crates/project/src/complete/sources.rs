//! The core's sources: what a specification's `known` and `template` markers stand for, and the history.

use absinthe_i18n::tr;
use std::path::{Component, Path};

use super::parse::Line;
use super::{CompletionCtx, Kind, Need};
use crate::detect::ScriptSource;

/// A suggestion before ranking: `keys` are matched against the word typed (a subcommand's aliases), `insert` is its
/// unquoted value.
pub(crate) struct Candidate {
    pub keys: Vec<String>,
    pub label: String,
    pub insert: String,
    pub kind: Kind,
    pub detail: Option<String>,
    /// Quoted for the shell when accepted (paths, names from the project); the specification's names are not.
    pub quoted: bool,
}

impl Candidate {
    pub fn new(label: &str, kind: Kind, detail: Option<&str>) -> Self {
        Candidate { keys: vec![label.to_string()], label: label.into(), insert: label.into(), kind, detail: detail.map(str::to_string), quoted: true }
    }
}

/// `template` (`filepaths`, `folders`): the entries of the word's folder.
pub(crate) fn paths(templates: &[String], line: &Line, ctx: &CompletionCtx) -> Vec<Candidate> {
    let files = templates.iter().any(|t| t == "filepaths");
    if !files && !templates.iter().any(|t| t == "folders") {
        return Vec::new();
    }
    let name = &line.word.text[line.word.dir.len()..];
    let mut entries: Vec<_> = ctx.entries.iter().filter(|e| (files || e.is_dir) && (name.starts_with('.') || !e.name.starts_with('.'))).collect();
    entries.sort_by_key(|e| e.name.to_lowercase());
    entries
        .into_iter()
        .map(|e| {
            let label = if e.is_dir { format!("{}/", e.name) } else { e.name.clone() };
            let value = format!("{}{label}", line.word.dir);
            Candidate { keys: vec![value.clone()], label, insert: value, kind: Kind::Path, detail: None, quoted: true }
        })
        .collect()
}

/// The project's commands that extend the line typed (the rest of each, from the word being typed), newest first.
pub(crate) fn history(line: &Line, ctx: &CompletionCtx) -> Vec<Candidate> {
    let typed = format!("{}{}", line.before, line.word.raw);
    ctx.history
        .iter()
        .rev()
        .filter(|h| h.starts_with(&typed) && h.len() > typed.len())
        .map(|h| {
            let rest = &h[line.before.len()..];
            Candidate { keys: vec![rest.to_string()], label: h.clone(), insert: rest.to_string(), kind: Kind::History, detail: Some("historique".into()), quoted: false }
        })
        .collect()
}

/// What the core knows for the marker `known` (a converted generator), the command's `words` typed before.
pub(crate) fn known(known: &str, words: &[String], line: &Line, ctx: &CompletionCtx) -> Vec<Candidate> {
    let profile = ctx.profile;
    let git = ctx.git;
    let names = |v: Option<&Vec<String>>, kind, detail: Option<&str>| -> Vec<Candidate> { v.into_iter().flatten().map(|n| Candidate::new(n, kind, detail)).collect() };
    let targets = |kind: &str, detail| -> Vec<Candidate> {
        profile.and_then(|p| p.cargo.as_ref()).map_or_else(Vec::new, |c| c.targets.iter().filter(|t| t.kind == kind).map(|t| Candidate::new(&t.name, Kind::Argument, Some(detail))).collect())
    };
    match known {
        "scripts" => scripts(words, ctx),
        "cargo:packages" => names(profile.and_then(|p| p.cargo.as_ref()).map(|c| &c.members), Kind::Argument, Some("paquet Cargo")),
        "cargo:bins" => targets("bin", "binaire"),
        "cargo:examples" => targets("example", "exemple"),
        "cargo:tests" => targets("test", "test"),
        "cargo:benches" => targets("bench", "bench"),
        "git:branches" => names(git.map(|g| &g.branches), Kind::Branch, None),
        "git:tags" => names(git.map(|g| &g.tags), Kind::Branch, Some(tr!("rs.project.sources.tag"))),
        "git:remotes" => names(git.map(|g| &g.remotes), Kind::Argument, Some("remote")),
        "git:changed" => git
            .into_iter()
            .flat_map(|g| &g.changed)
            .filter_map(|f| relative(ctx.cwd, f))
            .map(|f| Candidate { keys: vec![f.clone()], label: f.clone(), insert: f, kind: Kind::Path, detail: Some(tr!("rs.project.sources.modified").into()), quoted: true })
            .collect(),
        _ => {
            let need = Need { known, words };
            ctx.sources
                .iter()
                .flat_map(|s| s.suggest(&need, &line.word.text))
                .map(|s| Candidate { keys: vec![s.label.clone()], label: s.label, insert: s.insert, kind: s.kind, detail: s.detail, quoted: true })
                .collect()
        }
    }
}

/// The scripts of the `package.json` the package manager will read: in the folder given by `-C`, `--dir`, `--prefix`
/// or `--cwd`, else the shell's, or the nearest one above with scripts.
fn scripts(words: &[String], ctx: &CompletionCtx) -> Vec<Candidate> {
    let Some(profile) = ctx.profile else { return Vec::new() };
    let mut dir = ctx.cwd.to_path_buf();
    for (i, w) in words.iter().enumerate() {
        let flag = ["-C", "--dir", "--prefix", "--cwd"].into_iter().find_map(|f| {
            if w == f {
                words.get(i + 1).map(String::as_str)
            } else {
                w.strip_prefix(f).and_then(|r| r.strip_prefix('='))
            }
        });
        if let Some(d) = flag {
            dir = ctx.cwd.join(d);
        }
    }
    let Some(mut rel) = relative(ctx.root, &dir).filter(|r| !r.starts_with("../")) else { return Vec::new() };
    rel = rel.trim_end_matches('/').to_string();
    loop {
        let here: Vec<&str> = profile.scripts.iter().filter(|s| s.source == ScriptSource::PackageJson && s.cwd == rel).filter_map(|s| s.id.strip_prefix(&format!("npm:{rel}:"))).collect();
        if !here.is_empty() {
            let detail = if rel.is_empty() { "package.json".to_string() } else { format!("{rel}/package.json") };
            return here.into_iter().map(|n| Candidate::new(n, Kind::Script, Some(&detail))).collect();
        }
        match rel.rsplit_once('/') {
            Some((parent, _)) => rel = parent.to_string(),
            None if !rel.is_empty() => rel.clear(),
            None => return Vec::new(),
        }
    }
}

/// `path` from `base`, `/`-separated (`../` when outside), compared without regard to case on Windows (a shell may
/// report `c:\` for `C:\`). `None` when they share nothing (another drive).
pub(crate) fn relative(base: &Path, path: &Path) -> Option<String> {
    let parts = |p: &Path| -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for c in p.components() {
            match c {
                Component::ParentDir => {
                    out.pop();
                }
                Component::CurDir => {}
                c => out.push(c.as_os_str().to_string_lossy().replace('\\', "/")),
            }
        }
        out
    };
    let same = |a: &String, b: &String| if cfg!(windows) { a.to_lowercase() == b.to_lowercase() } else { a == b };
    let (b, p) = (parts(base), parts(path));
    if b.first().zip(p.first()).is_none_or(|(x, y)| !same(x, y)) {
        return None;
    }
    let common = b.iter().zip(&p).take_while(|(x, y)| same(x, y)).count();
    let mut rel: Vec<String> = std::iter::repeat_n("..".to_string(), b.len() - common).collect();
    rel.extend(p[common..].iter().cloned());
    Some(rel.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_paths() {
        assert_eq!(relative(Path::new("/a/b"), Path::new("/a/b/c/d")).as_deref(), Some("c/d"));
        assert_eq!(relative(Path::new("/a/b"), Path::new("/a/b")).as_deref(), Some(""));
        assert_eq!(relative(Path::new("/a/b"), Path::new("/a/x")).as_deref(), Some("../x"));
        assert_eq!(relative(Path::new("/a/b/ui"), Path::new("/a/b/ui/../x")).as_deref(), Some("../x"));
        #[cfg(windows)]
        {
            assert_eq!(relative(Path::new(r"C:\Dev\P"), Path::new(r"c:\dev\p\ui")).as_deref(), Some("ui"));
            assert_eq!(relative(Path::new(r"C:\Dev"), Path::new(r"D:\x")), None);
        }
    }
}
