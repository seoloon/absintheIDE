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
        unsafe { std::env::set_var("GIT_CEILING_DIRECTORIES", ceiling) };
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
    let autocrlf = if autocrlf { "true" } else { "false" };
    for (key, value) in [
        ("user.name", "Test"),
        ("user.email", "test@example.invalid"),
        ("commit.gpgsign", "false"),
        ("tag.gpgsign", "false"),
        ("credential.helper", ""),
        ("core.autocrlf", autocrlf),
    ] {
        git(dir, &["config", key, value]);
    }
}

/// Writes `file` and commits it.
pub fn commit(dir: &Path, file: &str, content: &str, message: &str) {
    std::fs::write(dir.join(file), content).unwrap();
    git(dir, &["add", "--", file]);
    git(dir, &["commit", "-q", "-m", message]);
}

pub async fn runner() -> Arc<dyn GitRunner> {
    let found = find_git(None, Path::new("no-modules")).await.expect("git on the PATH");
    Arc::new(LocalGit { program: found.program })
}

pub async fn open(dir: &Path) -> Repo {
    Repo::discover(runner().await, dir).await.unwrap().expect("a repository")
}

/// The same file or folder (git writes `C:/x`, Rust `C:\x`).
pub fn same(a: &Path, b: &Path) -> bool {
    a.canonicalize().unwrap() == b.canonicalize().unwrap()
}
