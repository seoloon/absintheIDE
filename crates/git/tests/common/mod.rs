#![allow(dead_code)] // Shared by the test crates, each using a part.
//! Temporary repositories for the tests. Their local config makes them immune to the machine's (commit signing,
//! credential manager, `core.autocrlf`, default branch name).

use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Once};

use absinthe_git::locate::find_git;
use absinthe_git::{GitRunner, LocalGit, Repo};

/// A temporary folder. git (here and in the crate's runner) looks for no repository above the temporary folders,
/// whatever the machine has there.
pub fn tempdir() -> tempfile::TempDir {
    static CEILING: Once = Once::new();
    CEILING.call_once(|| {
        let ceiling = std::env::temp_dir();
        // SAFETY: every test calls this before starting a process; nothing else in them reads the environment.
        unsafe {
            std::env::set_var("GIT_CEILING_DIRECTORIES", ceiling);
            // Git Credential Manager never opens a window during the tests.
            std::env::set_var("GCM_INTERACTIVE", "never");
            // The machine's system config (`pull.rebase`, `autocrlf`, its credential manager) is not read.
            std::env::set_var("GIT_CONFIG_NOSYSTEM", "1");
            // An editor that fails: an operation that opened one would fail instead of passing.
            std::env::set_var("GIT_EDITOR", "false");
        }
    });
    tempfile::tempdir().unwrap()
}

/// `git <args>` in `dir`; panics if it fails unless `may_fail`. Its stdout.
pub fn git_in(dir: &Path, args: &[&str], may_fail: bool) -> String {
    let out = Command::new("git").args(args).current_dir(dir).env("GCM_INTERACTIVE", "never").env("GIT_TERMINAL_PROMPT", "0").output().unwrap();
    assert!(may_fail || out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

pub fn git(dir: &Path, args: &[&str]) -> String {
    git_in(dir, args, false)
}

/// A new repository in `dir` on `main`, with the test config.
pub fn init(dir: &Path, autocrlf: bool) {
    std::fs::create_dir_all(dir).unwrap();
    git(dir, &["init", "-q", "-b", "main"]);
    for (key, value) in config(autocrlf) {
        git(dir, &["config", key, value]);
    }
}

/// The local config of every test repository.
pub fn config(autocrlf: bool) -> [(&'static str, &'static str); 6] {
    let autocrlf = if autocrlf { "true" } else { "false" };
    [
        ("user.name", "Test"),
        ("user.email", "test@example.invalid"),
        ("commit.gpgsign", "false"),
        ("tag.gpgsign", "false"),
        ("credential.helper", ""),
        ("core.autocrlf", autocrlf),
    ]
}

/// A local bare repository in `dir`, with the test config, and its `file://` URL.
pub fn bare(dir: &Path) -> String {
    std::fs::create_dir_all(dir).unwrap();
    git(dir, &["init", "-q", "--bare", "-b", "main"]);
    for (key, value) in config(false) {
        git(dir, &["config", key, value]);
    }
    format!("file://{}", dir.to_string_lossy().replace('\\', "/"))
}

/// A clone of `url` in `dir`, configured before its checkout.
pub fn clone(url: &str, dir: &Path) {
    let mut args = vec!["clone".to_string(), "-q".into()];
    for (key, value) in config(false) {
        args.extend(["-c".into(), format!("{key}={value}")]);
    }
    args.extend([url.into(), dir.to_string_lossy().into_owned()]);
    git(dir.parent().unwrap(), &args.iter().map(String::as_str).collect::<Vec<_>>());
}

/// Writes `file` and commits it.
pub fn commit(dir: &Path, file: &str, content: &str, message: &str) {
    std::fs::write(dir.join(file), content).unwrap();
    git(dir, &["add", "--", file]);
    git(dir, &["commit", "-q", "-m", message]);
}

pub async fn runner() -> Arc<dyn GitRunner> {
    let found = find_git(None, Path::new("no-modules")).await.expect("git on the PATH");
    Arc::new(LocalGit { program: found.program, no_hooks: None })
}

pub async fn open(dir: &Path) -> Repo {
    Repo::discover(runner().await, dir).await.unwrap().expect("a repository")
}

/// The same file or folder (git writes `C:/x`, Rust `C:\x`).
pub fn same(a: &Path, b: &Path) -> bool {
    a.canonicalize().unwrap() == b.canonicalize().unwrap()
}
