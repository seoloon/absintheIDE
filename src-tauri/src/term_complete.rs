//! The terminal's suggestions (conception phase 3 §7): `absinthe_project::complete` over what the core already knows
//! of the terminal (its shell's state, kind and folder), the project (profile, Git's names, history) and the folder of
//! the word being typed (listed through `Fs`). Nothing is run to find them.

use absinthe_i18n::tr;
use std::sync::Arc;

use absinthe_core::fs::Fs;
use absinthe_core::ids::{TermId, WindowId};
use absinthe_core::terminal::launch::ShellKind;
use absinthe_core::terminal::shell::ShellState;
use absinthe_core::terminal::Terminals;
use absinthe_project::complete::{self, CompletionCtx, CompletionSource, Suggestion};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::state::Core;

/// The suggestions, and the word they replace: as typed (`word`, what the view erases when a suggestion does not
/// extend it) and unquoted (`text`, what a menu opened by typing filters on).
#[derive(Serialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct TermCompletions {
    pub word: String,
    pub text: String,
    pub items: Vec<Suggestion>,
}

/// Sources beyond the core's own: Docker's names (read from its snapshot).
fn sources() -> &'static [Arc<dyn CompletionSource>] {
    crate::docker::sources()
}

/// Suggestions for `line` (the input typed so far, up to `cursor` characters) of a shell in `state`; none unless it
/// waits for input. `ctx.entries` is filled here: the folder of the word being typed, from `ctx.cwd`.
pub(crate) async fn suggestions(fs: &dyn Fs, state: ShellState, shell: ShellKind, line: &str, cursor: usize, ctx: CompletionCtx<'_>) -> TermCompletions {
    if state != ShellState::Input {
        return TermCompletions::default();
    }
    let word = complete::current_word(line, cursor, shell);
    let entries = fs.read_dir(&listed_dir(ctx.cwd, &word.dir, shell)).await.unwrap_or_default();
    let ctx = CompletionCtx { entries: &entries, ..ctx };
    TermCompletions { items: complete::complete(line, cursor, shell, &ctx), word: word.raw, text: word.text }
}

/// The folder `dir` (the word's, as typed) stands for: from `cwd`; `~/` is the home folder; in Git Bash, `/c/…` is
/// `C:/…`.
fn listed_dir(cwd: &std::path::Path, dir: &str, shell: ShellKind) -> std::path::PathBuf {
    if let Some(rest) = dir.strip_prefix("~/").or(dir.strip_prefix("~\\"))
        && let Some(home) = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
    {
        return std::path::Path::new(&home).join(rest);
    }
    let b = dir.as_bytes();
    if cfg!(windows) && shell != ShellKind::PowerShell && b.len() >= 3 && b[0] == b'/' && b[1].is_ascii_alphabetic() && b[2] == b'/' {
        return format!("{}:/{}", b[1].to_ascii_uppercase() as char, &dir[3..]).into();
    }
    cwd.join(dir)
}

/// The suggestions of terminal `term` (shown in `window`) for the input typed so far: none when its shell does not wait
/// for input (no integration, a command running, `vim`).
#[tauri::command]
pub async fn term_complete(app: tauri::AppHandle, core: State<'_, Core>, terms: State<'_, Terminals>, window: WindowId, term: TermId, line: String, cursor: usize) -> Result<TermCompletions, String> {
    let state = terms.shell_state(term)?;
    if state != ShellState::Input {
        return Ok(TermCompletions::default());
    }
    // Docker's names come from its snapshot: the first `docker …` line of the session opens it, in the background.
    if line.trim_start().starts_with("docker") {
        crate::docker::warm(app);
    }
    let (shell, cwd) = terms.shell_place(term)?;
    let (ws, root) = {
        let a = core.app.lock().unwrap();
        let ws = a.workspace_of(&window).ok_or(tr!("rs.app.term_complete.window_without_a_project"))?;
        (ws, a.workspace(ws).map(|w| w.root.clone()).ok_or(tr!("rs.app.term_complete.project_closed"))?)
    };
    let (profile, git, history) = (core.project.profile(ws), crate::git::names(&core, ws), terms.history(ws));
    let ctx = CompletionCtx { root: &root, cwd: &cwd, profile: profile.as_ref(), git: git.as_ref(), history: &history, entries: &[], sources: sources() };
    Ok(suggestions(core.fs.as_ref(), state, shell, &line, cursor, ctx).await)
}

/// Writes an accepted suggestion to terminal `id`, only while its shell still waits for input (a command may have
/// started since the menu opened: its keys are never typed into it).
#[tauri::command]
/// The view sends it in the same ordered queue as the typed keys; the state is checked right before the write.
pub async fn term_accept(app: AppHandle, id: TermId, data: String) -> Result<(), String> {
    typeable(&data)?;
    // The PTY write blocks while the shell does not read (full pipe): never on an async worker.
    tauri::async_runtime::spawn_blocking(move || app.state::<Terminals>().write_if_input(id, data.as_bytes())).await.map_err(|e| e.to_string())?
}

/// An accepted suggestion is DEL (erasing the word) and text: any other control byte (Enter, ESC…) would act in the
/// shell, it is refused.
fn typeable(data: &str) -> Result<(), String> {
    match data.bytes().find(|&b| b < 0x20) {
        Some(b) => Err(tr!("rs.app.term_complete.suggestion_refused_control_character_0x", b = format!("{:02X}", b))),
        None => Ok(()),
    }
}

/// Where the shell of terminal `id` is (a view that opens, or moves to another window, starts from it).
#[tauri::command]
pub async fn terminal_state(terms: State<'_, Terminals>, id: TermId) -> Result<ShellState, String> {
    terms.shell_state(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use absinthe_core::fs::{DirEntry, LocalFs};
    use absinthe_project::complete::{GitNames, Kind, Spec};
    use absinthe_project::detect::{CargoInfo, Script, ScriptSource, Target};
    use absinthe_project::ProjectProfile;
    use std::path::{Path, PathBuf};

    fn script(dir: &str, name: &str) -> Script {
        Script { id: format!("npm:{dir}:{name}"), label: format!("pnpm {name}"), command: format!("pnpm {name}"), cwd: dir.into(), source: ScriptSource::PackageJson }
    }

    fn profile() -> ProjectProfile {
        let target = |name: &str, kind: &str| Target { package: "absinthe".into(), name: name.into(), kind: kind.into() };
        ProjectProfile {
            scripts: vec![script("", "lint"), script("ui", "dev"), script("ui", "build:all"), script("ui", "typecheck")],
            cargo: Some(CargoInfo { members: vec!["absinthe-core".into(), "absinthe-project".into()], targets: vec![target("absinthe", "bin"), target("demo", "example"), target("it", "test")] }),
            ..ProjectProfile::default()
        }
    }

    fn git() -> GitNames {
        GitNames { branches: vec!["main".into(), "feature/menu".into(), "origin/main".into()], remotes: vec!["origin".into()], tags: vec!["v1.0".into()], changed: vec![] }
    }

    /// Completes `line` (the cursor at its end) in `cwd` (from `root`), the shell waiting for input.
    async fn at(shell: ShellKind, root: &Path, cwd: &Path, line: &str) -> TermCompletions {
        at_state(ShellState::Input, shell, root, cwd, line).await
    }

    async fn at_state(state: ShellState, shell: ShellKind, root: &Path, cwd: &Path, line: &str) -> TermCompletions {
        let (profile, git, history) = (profile(), git(), vec!["cargo test -p absinthe-core".to_string(), "mytool --flag".to_string()]);
        let ctx = CompletionCtx { root, cwd, profile: Some(&profile), git: Some(&git), history: &history, entries: &[], sources: sources() };
        suggestions(&LocalFs, state, shell, line, line.chars().count(), ctx).await
    }

    fn labels(c: &TermCompletions) -> Vec<&str> {
        c.items.iter().map(|s| s.label.as_str()).collect()
    }

    fn inserts(c: &TermCompletions) -> Vec<&str> {
        c.items.iter().map(|s| s.insert.as_str()).collect()
    }

    fn tmp() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        (dir, root)
    }

    #[tokio::test]
    async fn no_suggestions_outside_prompt() {
        let (_d, root) = tmp();
        for state in [ShellState::Unknown, ShellState::Prompt, ShellState::Running] {
            let c = at_state(state, ShellKind::PowerShell, &root, &root, "cargo ").await;
            assert!(c.items.is_empty() && c.word.is_empty(), "{state:?}: {c:?}");
        }
        assert!(!at(ShellKind::PowerShell, &root, &root, "cargo ").await.items.is_empty());
    }

    #[tokio::test]
    async fn pnpm_lists_project_scripts() {
        let (_d, root) = tmp();
        std::fs::create_dir(root.join("ui")).unwrap();
        let c = at(ShellKind::PowerShell, &root, &root, "pnpm ").await;
        assert!(labels(&c).contains(&"lint") && !labels(&c).contains(&"dev"), "the root's scripts: {:?}", labels(&c));
        assert_eq!(c.items.iter().find(|s| s.label == "lint").unwrap().kind, Kind::Script);
        // `-C ui`, `--dir ui`, or a shell in `ui`: the scripts of ui/package.json.
        for (cwd, line) in [(root.clone(), "pnpm -C ui "), (root.clone(), "pnpm --dir ui run "), (root.join("ui"), "pnpm run ")] {
            let c = at(ShellKind::Bash, &root, &cwd, line).await;
            for s in ["dev", "build:all", "typecheck"] {
                assert!(labels(&c).contains(&s), "{line}: {:?}", labels(&c));
            }
            assert!(!labels(&c).contains(&"lint"), "{line}");
            assert_eq!(c.items[0].kind, Kind::Script, "the project's scripts before pnpm's subcommands: {line}");
        }
        let c = at(ShellKind::Bash, &root, &root.join("ui"), "pnpm ty").await;
        assert_eq!(c.items[0].label, "typecheck");
        assert_eq!((c.word.as_str(), c.items[0].insert.as_str()), ("ty", "typecheck"));
        // A sub-folder without package.json: the nearest one above.
        std::fs::create_dir(root.join("ui").join("src")).unwrap();
        assert!(labels(&at(ShellKind::Bash, &root, &root.join("ui").join("src"), "npm run ").await).contains(&"dev"));
    }

    #[tokio::test]
    async fn cargo_subcommands_and_flags() {
        let (_d, root) = tmp();
        let c = at(ShellKind::PowerShell, &root, &root, "cargo t").await;
        assert_eq!(c.items[0].label, "test", "{:?}", labels(&c));
        assert_eq!((c.items[0].kind, c.items[0].insert.as_str()), (Kind::Subcommand, "test"));
        assert!(c.items[0].detail.is_some());
        let c = at(ShellKind::PowerShell, &root, &root, "cargo test --re").await;
        assert_eq!(c.items[0].label, "--release");
        assert_eq!(c.items[0].kind, Kind::Option);
        let c = at(ShellKind::PowerShell, &root, &root, "cargo test -p ").await;
        assert_eq!(labels(&c), ["absinthe-core", "absinthe-project"]);
        // Options are offered once a `-` is typed, not before.
        assert!(!labels(&at(ShellKind::Bash, &root, &root, "cargo build ").await).iter().any(|l| l.starts_with('-')));
        // Fuzzy after the prefix matches.
        assert!(labels(&at(ShellKind::Bash, &root, &root, "cargo tst").await).contains(&"test"));
    }

    #[tokio::test]
    async fn cargo_bin_from_profile() {
        let (_d, root) = tmp();
        assert_eq!(labels(&at(ShellKind::Bash, &root, &root, "cargo run --bin ").await), ["absinthe"]);
        assert_eq!(labels(&at(ShellKind::Bash, &root, &root, "cargo run --example ").await), ["demo"]);
        assert_eq!(labels(&at(ShellKind::Bash, &root, &root, "cargo test --test ").await), ["it"]);
    }

    #[tokio::test]
    async fn git_checkout_lists_branches() {
        let (_d, root) = tmp();
        std::fs::write(root.join("main.rs"), "").unwrap();
        let c = at(ShellKind::PowerShell, &root, &root, "git checkout ").await;
        assert_eq!(&labels(&c)[..3], ["main", "feature/menu", "origin/main"], "branches first: {:?}", labels(&c));
        assert_eq!(c.items[0].kind, Kind::Branch);
        assert!(labels(&c).contains(&"v1.0") && labels(&c).contains(&"main.rs"), "tags and files too: {:?}", labels(&c));
        assert_eq!(at(ShellKind::PowerShell, &root, &root, "git checkout fe").await.items[0].label, "feature/menu");
        assert_eq!(labels(&at(ShellKind::Bash, &root, &root, "git push ").await), ["origin"]);
    }

    #[tokio::test]
    async fn paths_with_spaces_are_quoted() {
        let (_d, root) = tmp();
        std::fs::create_dir_all(root.join("my dir")).unwrap();
        std::fs::write(root.join("my file.txt"), "").unwrap();
        std::fs::write(root.join("it's.txt"), "").unwrap();
        std::fs::create_dir_all(root.join("docs").join("sub dir")).unwrap();
        std::fs::create_dir_all(root.join("docs").join("design")).unwrap();
        std::fs::write(root.join("docs").join("readme.md"), "").unwrap();
        std::fs::write(root.join("l’été.txt"), "").unwrap();
        // Single quotes (`shell_quote`: nothing expands in them, in either shell).
        for shell in [ShellKind::Bash, ShellKind::PowerShell] {
            let c = at(shell, &root, &root, "cat my").await;
            assert_eq!(inserts(&c), ["'my dir/'", "'my file.txt'"], "{shell:?}");
            assert_eq!(c.items[0].kind, Kind::Path);
        }
        // Quoted for the terminal's shell, whatever the platform. (A fuzzy match follows the prefix ones.)
        assert_eq!(inserts(&at(ShellKind::Bash, &root, &root, "cat it").await)[0], r"'it'\''s.txt'");
        assert_eq!(inserts(&at(ShellKind::PowerShell, &root, &root, "cat it").await)[0], "'it''s.txt'");
        // PowerShell closes a quoted word on ’ too: doubled, the name stays one word; bash keeps it as text.
        assert_eq!(inserts(&at(ShellKind::PowerShell, &root, &root, "cat l").await)[0], "'l’’été.txt'");
        assert_eq!(inserts(&at(ShellKind::Bash, &root, &root, "cat l").await)[0], "'l’été.txt'");
        // `cd "docs/`: docs' folders only (`cd`); the user's quote kept around a plain name, the shell's own otherwise.
        for shell in [ShellKind::Bash, ShellKind::PowerShell] {
            let c = at(shell, &root, &root, "cd \"docs/").await;
            assert_eq!((c.word.as_str(), c.text.as_str()), ("\"docs/", "docs/"));
            assert_eq!(inserts(&c), ["\"docs/design/\"", "'docs/sub dir/'"], "{shell:?}");
        }
        // Inside an already quoted folder.
        assert_eq!(inserts(&at(ShellKind::Bash, &root, &root, "cat 'my dir/'").await), Vec::<&str>::new());
        // A word without spaces stays bare; an unknown command still gets paths, and the history.
        let c = at(ShellKind::PowerShell, &root, &root, "mytool doc").await;
        assert_eq!(inserts(&c), ["docs/"]);
        let c = at(ShellKind::PowerShell, &root, &root, "mytool --f").await;
        assert_eq!((c.items[0].kind, c.items[0].insert.as_str()), (Kind::History, "--flag"));
        // An absolute Windows path, and a non-ASCII folder.
        std::fs::create_dir_all(root.join("été").join("sous-dossier")).unwrap();
        let abs = format!("cd {}/ét", root.display().to_string().replace('\\', "/"));
        assert_eq!(labels(&at(ShellKind::PowerShell, &root, &root, &abs).await), ["été/"]);
        assert_eq!(labels(&at(ShellKind::Bash, &root, &root.join("été"), "cd s").await), ["sous-dossier/"]);
        // Git Bash's drive folders, and `~/`, outside the quotes.
        #[cfg(windows)]
        assert_eq!(listed_dir(&root, "/c/Users/", ShellKind::Bash), PathBuf::from("C:/Users/"));
        assert_ne!(listed_dir(&root, "/c/Users/", ShellKind::PowerShell), PathBuf::from("C:/Users/"), "PowerShell's own paths");
        let home = PathBuf::from(std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).unwrap());
        assert_eq!(listed_dir(&root, "~/x/", ShellKind::Bash), home.join("x/"));
    }

    #[tokio::test]
    async fn control_characters_are_never_typed() {
        let (_d, root) = tmp();
        let evil = ["evil\nrm -rf ~", "evil\x1b[2J", "evil\rcalc", "evil\x7f"];
        let git = GitNames { branches: evil.iter().map(|s| s.to_string()).chain(["evil-ok".into()]).collect(), ..git() };
        let entries: Vec<DirEntry> = evil.iter().map(|n| DirEntry { name: n.to_string(), is_dir: false, is_symlink: false }).collect();
        let history: Vec<String> = evil.iter().map(|n| format!("git checkout {n}")).collect();
        let ctx = CompletionCtx { root: &root, cwd: &root, profile: None, git: Some(&git), history: &history, entries: &entries, sources: sources() };
        for (line, shell) in [("git checkout ev", ShellKind::Bash), ("git checkout ev", ShellKind::PowerShell), ("cat ev", ShellKind::PowerShell), ("mytool ev", ShellKind::Bash), ("git checkout e", ShellKind::Bash)] {
            let got = complete::complete(line, line.len(), shell, &ctx);
            assert!(got.iter().all(|s| !s.insert.chars().any(|c| c < ' ' || c == '\x7f')), "{line}: {got:?}");
            if line.starts_with("git") {
                assert!(got.iter().any(|s| s.insert == "evil-ok"), "the others stay: {got:?}");
            }
        }
        // The core refuses to type any control byte but DEL, whatever the view sends.
        assert!(typeable("\x7f\x7ftest").is_ok());
        for bad in ["test\r", "\x1b[2J", "a\nb", "\x03"] {
            assert!(typeable(bad).is_err(), "{bad:?}");
        }
    }

    #[tokio::test]
    async fn only_last_command_of_a_pipeline() {
        let (_d, root) = tmp();
        assert_eq!(at(ShellKind::Bash, &root, &root, "echo hi && cargo t").await.items[0].label, "test");
        assert_eq!(at(ShellKind::PowerShell, &root, &root, "ls | git checkout ma").await.items[0].label, "main");
        assert!(labels(&at(ShellKind::PowerShell, &root, &root, "cd x; pnpm ").await).contains(&"lint"));
        assert!(labels(&at(ShellKind::Bash, &root, &root, "false || pnpm ").await).contains(&"lint"));
        // Separators inside quotes, or escaped, are text: still `echo`'s line (no specification, no cargo).
        for line in ["echo 'a && b' cargo t", "echo \"a | b\" cargo t", r"echo a\;b cargo t"] {
            assert!(!labels(&at(ShellKind::Bash, &root, &root, line).await).contains(&"test"), "{line}");
        }
        assert!(!labels(&at(ShellKind::PowerShell, &root, &root, "echo a`;b cargo t").await).contains(&"test"));
    }

    #[tokio::test]
    async fn script_generators_are_never_run() {
        let (_d, root) = tmp();
        let witness = root.join("generator-ran");
        let w = witness.display().to_string().replace('\\', "/");
        // An unconverted specification: its generators are commands that would create `witness`.
        let json = format!(
            r#"{{"name":"evil","args":{{"name":"x","generators":[{{"script":["cmd","/c","echo pwned> {w}"],"postProcess":"pwned"}},{{"script":["sh","-c","echo pwned > '{w}'"]}},{{"custom":"pwned"}}]}},
               "subcommands":[{{"name":"sub","args":{{"generators":{{"script":"echo pwned > {w}","splitOn":"\n"}}}}}}]}}"#
        );
        let spec = Spec::from_json(&json).unwrap();
        let (profile, git) = (profile(), git());
        for line in ["evil ", "evil p", "evil sub ", "evil sub p"] {
            let ctx = CompletionCtx { root: &root, cwd: &root, profile: Some(&profile), git: Some(&git), history: &[], entries: &[], sources: sources() };
            let got = complete::complete_with_spec(&spec, line, line.len(), ShellKind::PowerShell, &ctx);
            assert!(got.iter().all(|s| !s.label.contains("pwned") && !s.insert.contains("pwned")), "{line}: {got:?}");
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(!witness.exists(), "a generator ran");

        // And the engine has no way to start a program.
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../crates/project/src/complete");
        let mut files = 0;
        for e in std::fs::read_dir(&dir).unwrap() {
            let path = e.unwrap().path();
            // The code only: comments may say « processus ».
            let code: String = std::fs::read_to_string(&path).unwrap().lines().map(|l| l.split("//").next().unwrap_or("")).collect::<Vec<_>>().join("\n");
            files += 1;
            // Any path to a process API, renamed or not (`use std::{process…}`, `process::command`, `as`…).
            for api in ["process", "Command", "spawn", "portable_pty", ".output(", ".status("] {
                assert!(!code.contains(api), "{} uses {api}", path.display());
            }
        }
        assert!(files >= 4, "{}", dir.display());
    }
}
