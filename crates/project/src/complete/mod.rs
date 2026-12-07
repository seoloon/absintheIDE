//! The terminal's suggestions (conception phase 3 §7): what can follow the command line being typed, from the
//! converted Fig specifications (`spec`), the project's profile (scripts, Cargo members and targets), Git's names, the
//! folder's entries and the project's history.
//!
//! Pure Rust with no way to start a program (author's rule: a specification's « generators » are never run). The
//! folder's entries are listed by the caller through `Fs` (async) and handed in `CompletionCtx::entries`.

use absinthe_i18n::tr;
mod parse;
mod sources;
pub mod spec;

use std::cmp::Reverse;
use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use absinthe_core::fs::DirEntry;
use absinthe_core::quote::shell_quote_for;
use absinthe_core::terminal::launch::ShellKind;
use nucleo_matcher::pattern::{AtomKind, CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};
use serde::Serialize;

use crate::ProjectProfile;
use parse::Line;
pub use parse::{command_parts, commands, current_word, Word};
use sources::Candidate;
use spec::{Arg, Choice, Opt};
pub use spec::Spec;

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Subcommand,
    Option,
    Argument,
    Script,
    Path,
    Branch,
    History,
}

/// `insert` replaces the word being typed (`Word::raw`), quoted for the shell when needed.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    pub label: String,
    pub insert: String,
    pub kind: Kind,
    pub detail: Option<String>,
}

/// What a `CompletionSource` is asked for: a `known` marker of a specification the core does not list itself
/// (`docker:containers`, Phase 5), and the command's words before the one being typed.
pub struct Need<'a> {
    pub known: &'a str,
    pub words: &'a [String],
}

/// More suggestions, from outside the engine (Docker in Phase 5). Called on the completion's path: keep it quick.
/// A suggestion's `insert` is the bare value (a container's name): the engine quotes it for the terminal's shell, and
/// drops it if it holds a control character. A source never quotes, and nothing it returns is run.
pub trait CompletionSource: Send + Sync {
    fn suggest(&self, need: &Need, prefix: &str) -> Vec<Suggestion>;
}

/// Git's names, as last read for the project (never read for a completion).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GitNames {
    /// Local and remote (`origin/main`) branches.
    pub branches: Vec<String>,
    pub remotes: Vec<String>,
    pub tags: Vec<String>,
    /// Modified, staged and untracked files, absolute.
    pub changed: Vec<std::path::PathBuf>,
}

pub struct CompletionCtx<'a> {
    /// The project's root (the profile's folders are relative to it).
    pub root: &'a Path,
    /// The shell's folder.
    pub cwd: &'a Path,
    pub profile: Option<&'a ProjectProfile>,
    pub git: Option<&'a GitNames>,
    /// The project's commands, oldest first.
    pub history: &'a [String],
    /// The entries of the folder of the word being typed (`Word::dir`, from `cwd`).
    pub entries: &'a [DirEntry],
    pub sources: &'a [Arc<dyn CompletionSource>],
}

/// At most this many suggestions.
pub const MAX: usize = 50;

/// What can replace the word before `cursor` (in characters) of `line`, the input typed at the prompt of a `shell`:
/// prefix matches first, then fuzzy ones (`nucleo-matcher`), `MAX` at most. A command without specification gets
/// paths and the history.
pub fn complete(line: &str, cursor: usize, shell: ShellKind, ctx: &CompletionCtx) -> Vec<Suggestion> {
    let l = parse::parse(line, cursor, shell);
    let spec = l.words.first().and_then(|c| spec::get(&command_name(c)));
    suggest(spec, &l, shell, ctx)
}

/// `complete`, the line's command being described by `spec` (whatever its name).
pub fn complete_with_spec(spec: &Spec, line: &str, cursor: usize, shell: ShellKind, ctx: &CompletionCtx) -> Vec<Suggestion> {
    suggest(Some(spec), &parse::parse(line, cursor, shell), shell, ctx)
}

/// The specification's name for a command word: `pnpm.cmd`, `C:\…\git.exe`, `./node_modules/.bin/vite` → `pnpm`,
/// `git`, `vite`; `python3` → `python`.
fn command_name(word: &str) -> String {
    let file = word.rsplit(['/', '\\']).next().unwrap_or(word).to_lowercase();
    let stem = [".exe", ".cmd", ".bat", ".ps1"].iter().find_map(|e| file.strip_suffix(e)).unwrap_or(&file);
    match stem {
        "python3" | "py" => "python",
        "pip3" => "pip",
        s => s,
    }
    .to_string()
}

fn suggest(spec: Option<&Spec>, l: &Line, shell: ShellKind, ctx: &CompletionCtx) -> Vec<Suggestion> {
    let mut out = Vec::new();
    match spec {
        _ if l.words.is_empty() => command_names(&mut out),
        Some(s) => walk(s, &l.words, l, ctx, &mut out),
        None => out.extend(sources::paths(&["filepaths".into(), "folders".into()], l, ctx)),
    }
    if l.words.is_empty() || spec.is_none() {
        out.extend(sources::history(l, ctx));
    }
    rank(out, l, shell)
}

/// The commands that have a specification.
fn command_names(out: &mut Vec<Candidate>) {
    out.extend(spec::commands().map(|n| Candidate { quoted: false, ..Candidate::new(n, Kind::Subcommand, Some(tr!("rs.project.complete.command"))) }));
}

/// Follows `words` (the command first) through `spec`, then lists what the specification allows next.
fn walk(spec: &Spec, words: &[String], l: &Line, ctx: &CompletionCtx, out: &mut Vec<Candidate>) {
    let mut node = spec;
    // The options of the commands above that stay valid below.
    let mut persistent: Vec<&Opt> = Vec::new();
    let mut used: Vec<&Opt> = Vec::new();
    // The positional argument the next word fills; an option's arguments still expected.
    let mut arg_at = 0;
    let mut pending: Option<(&[Arg], usize)> = None;
    for (i, w) in words.iter().enumerate().skip(1) {
        if let Some((args, k)) = pending.take() {
            if args.get(k + 1).is_some_and(|a| !a.is_optional) {
                pending = Some((args, k + 1));
            }
            continue;
        }
        if w.len() > 1 && w.starts_with('-') {
            let name = w.split('=').next().unwrap_or(w);
            if let Some(o) = node.options.iter().chain(persistent.iter().copied()).find(|o| o.name.0.iter().any(|n| n == name)) {
                used.push(o);
                if o.args.0.first().is_some_and(|a| !a.is_optional) && !w.contains('=') {
                    pending = Some((&o.args.0, 0));
                }
            }
            continue;
        }
        if arg_at == 0
            && let Some(sub) = node.subcommands.iter().find(|s| s.name.0.iter().any(|n| n == w))
        {
            persistent.extend(node.options.iter().filter(|o| o.is_persistent));
            node = sub.load_spec.as_deref().and_then(spec::get).unwrap_or(sub);
            used.clear();
            continue;
        }
        match node.args.0.get(arg_at) {
            // The rest is a command line of its own (`npx vite …`).
            Some(a) if a.is_command => {
                return match spec::get(&command_name(w)) {
                    Some(s) => walk(s, &words[i..], l, ctx, out),
                    None => out.extend(sources::paths(&["filepaths".into(), "folders".into()], l, ctx)),
                };
            }
            Some(a) if !a.is_variadic => arg_at += 1,
            _ => {}
        }
    }
    if let Some((args, k)) = pending {
        return argument(&args[k], words, l, ctx, out);
    }
    if l.word.text.starts_with('-') {
        for o in node.options.iter().chain(persistent.iter().copied()) {
            if o.hidden || (!o.is_repeatable && used.iter().any(|u| std::ptr::eq(*u, o))) {
                continue;
            }
            for n in &o.name.0 {
                out.push(Candidate { quoted: false, detail: o.description.clone(), ..Candidate::new(n, Kind::Option, None) });
            }
        }
        return;
    }
    // The argument first: the project's own names (`pnpm ` → its scripts) before the subcommands.
    if let Some(a) = node.args.0.get(arg_at) {
        argument(a, words, l, ctx, out);
    }
    if arg_at == 0 {
        for s in node.subcommands.iter().filter(|s| !s.hidden && !s.name.0.is_empty()) {
            out.push(Candidate { keys: s.name.0.clone(), quoted: false, detail: s.description.clone(), ..Candidate::new(&s.name.0[0], Kind::Subcommand, None) });
        }
    }
}

/// What can fill argument `a`: what the core knows for its generators, then its fixed values, then paths.
fn argument(a: &Arg, words: &[String], l: &Line, ctx: &CompletionCtx, out: &mut Vec<Candidate>) {
    if a.is_command {
        command_names(out);
    }
    let mut templates = a.template.0.clone();
    for g in &a.generators.0 {
        if let Some(k) = &g.known {
            out.extend(sources::known(k, words, l, ctx));
        }
        templates.extend(g.template.0.iter().cloned());
    }
    for c in &a.suggestions {
        if let Choice::Full { name, description, hidden: false } = c
            && let Some(first) = name.0.first()
        {
            out.push(Candidate { keys: name.0.clone(), quoted: false, detail: description.clone(), ..Candidate::new(first, Kind::Argument, None) });
        } else if let Choice::Name(n) = c {
            out.push(Candidate { quoted: false, ..Candidate::new(n, Kind::Argument, None) });
        }
    }
    if templates.iter().any(|t| t == "history") {
        out.extend(sources::history(l, ctx));
    }
    out.extend(sources::paths(&templates, l, ctx));
}

/// `value` as one word for the terminal's `shell` (`shell_quote_for`); `None` with a control character (a file or
/// branch named so would type keys into the shell). POSIX: `~/` stays outside the quotes. A quote the user opened
/// (`opened`) is kept around a plain value (nothing in it that either quote would change).
fn quote(value: &str, shell: ShellKind, opened: Option<char>) -> Option<String> {
    let word = match value.strip_prefix("~/") {
        Some(rest) if shell != ShellKind::PowerShell && !rest.is_empty() => return Some(format!("~/{}", shell_quote_for(shell, rest).ok()?)),
        _ => shell_quote_for(shell, value).ok()?,
    };
    Some(match opened {
        Some(q) if word == value => format!("{q}{word}{q}"),
        _ => word,
    })
}

/// `value` unless it holds a control character.
fn typeable(value: String) -> Option<String> {
    (!value.chars().any(|c| c < ' ' || c == '\x7f')).then_some(value)
}

/// Keeps the candidates that match the word typed, best first: the same, then extended by it, then the same ignoring
/// case, then fuzzy (by score); each kind in the order the sources gave. Once each, `MAX` at most.
fn rank(candidates: Vec<Candidate>, l: &Line, shell: ShellKind) -> Vec<Suggestion> {
    let typed = l.word.text.as_str();
    let lower = typed.to_lowercase();
    let opened = l.word.raw.chars().next().filter(|c| matches!(c, '\'' | '"'));
    let pattern = Pattern::new(typed, CaseMatching::Smart, Normalization::Smart, AtomKind::Fuzzy);
    let mut matcher = Matcher::new(Config::DEFAULT);
    let mut buf = Vec::new();
    let mut ranked: Vec<(u8, Reverse<u32>, usize, Candidate)> = Vec::new();
    for (i, c) in candidates.into_iter().enumerate() {
        let rank = if typed.is_empty() || c.keys.iter().any(|k| k == typed) {
            Some((0, 0))
        } else if c.keys.iter().any(|k| k.starts_with(typed)) {
            Some((1, 0))
        } else if c.keys.iter().any(|k| k.to_lowercase().starts_with(&lower)) {
            Some((2, 0))
        } else if c.kind != Kind::History {
            c.keys.iter().filter_map(|k| pattern.score(Utf32Str::new(k, &mut buf), &mut matcher)).max().map(|s| (3, s))
        } else {
            None
        };
        if let Some((tier, score)) = rank {
            ranked.push((tier, Reverse(score), i, c));
        }
    }
    ranked.sort_by_key(|(tier, score, i, _)| (*tier, *score, *i));
    let mut seen = HashSet::new();
    ranked
        .into_iter()
        .filter_map(|(.., c)| Some(Suggestion { insert: if c.quoted { quote(&c.insert, shell, opened)? } else { typeable(c.insert)? }, label: c.label, kind: c.kind, detail: c.detail }))
        .filter(|s| seen.insert(s.insert.clone()))
        .take(MAX)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(line: &str) -> Vec<String> {
        let ctx = CompletionCtx { root: Path::new("/p"), cwd: Path::new("/p"), profile: None, git: None, history: &[], entries: &[], sources: &[] };
        complete(line, line.chars().count(), ShellKind::Bash, &ctx).into_iter().map(|s| s.label).collect()
    }

    #[test]
    fn specs_hand_over_to_other_specs() {
        // `loadSpec`: `docker compose` is `docker-compose`.
        assert!(labels("docker compose ").contains(&"up".to_string()));
        // `isCommand`: `npx` runs a command, whose specification follows.
        assert!(labels("npx vite ").contains(&"build".to_string()));
        // Command names as typed on Windows.
        assert!(labels("cargo.exe t").first().is_some_and(|l| l == "test"));
        // The command itself.
        assert!(labels("pn").contains(&"pnpm".to_string()));
    }

    #[test]
    fn home_stays_outside_the_quotes() {
        assert_eq!(quote("~/my dir/", ShellKind::Bash, None).as_deref(), Some("~/'my dir/'"));
        assert_eq!(quote("~/docs/", ShellKind::Bash, None).as_deref(), Some("~/docs/"));
        assert_eq!(quote("a b", ShellKind::PowerShell, None).as_deref(), Some("'a b'"));
        assert_eq!(quote("a\nb", ShellKind::PowerShell, None), None);
        // The user's quote around a plain value; a value that needs quoting gets the shell's own.
        assert_eq!(quote("docs/design/", ShellKind::Bash, Some('"')).as_deref(), Some("\"docs/design/\""));
        assert_eq!(quote("docs/a b/", ShellKind::PowerShell, Some('"')).as_deref(), Some("'docs/a b/'"));
    }

    #[test]
    fn quoted_names_stay_one_word_in_every_shell() {
        // Read back by the parser, on every platform: one word, the same name.
        for shell in [ShellKind::PowerShell, ShellKind::Bash] {
            for name in ["x'; calc; '", "it's here", "a $b `c` \"d\"", "a b"] {
                let q = quote(name, shell, None).unwrap();
                let l = parse::parse(&q, q.chars().count(), shell);
                assert!(l.words.is_empty() && l.word.text == name, "{shell:?} {name:?} → {q:?}: {:?}", l.word.text);
            }
        }
    }

    #[test]
    fn at_most_max_and_once_each() {
        let all = labels("docker ");
        assert_eq!(all.len(), MAX);
        let unique: HashSet<_> = all.iter().collect();
        assert_eq!(unique.len(), all.len());
    }
}
