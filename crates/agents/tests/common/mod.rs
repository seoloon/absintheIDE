#![allow(dead_code)] // Shared by the test crates, each using a part.
//! Temporary repositories for the tests (preflight F7, the helper of `crates/git/tests`). Their local config makes them
//! immune to the machine's (commit signing, credential manager, `core.autocrlf`, default branch name): `-c` flags on
//! the tests' own commands would not reach the `Repo` runner.

use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Once};

use absinthe_git::locate::find_git;
use absinthe_git::{GitRunner, LocalGit, Repo};

/// A temporary folder. git (here and in the crate's runner) looks for no repository above the temporary folders.
pub fn tempdir() -> tempfile::TempDir {
    static CEILING: Once = Once::new();
    CEILING.call_once(|| {
        // SAFETY: every test calls this before starting a process; nothing else in them reads the environment.
        unsafe {
            std::env::set_var("GIT_CEILING_DIRECTORIES", std::env::temp_dir());
            std::env::set_var("GCM_INTERACTIVE", "never");
            std::env::set_var("GIT_CONFIG_NOSYSTEM", "1");
            std::env::set_var("GIT_EDITOR", "false");
        }
    });
    tempfile::tempdir().unwrap()
}

/// `git <args>` in `dir`; panics if it fails unless `may_fail`. Its stdout.
pub fn git_in(dir: &Path, args: &[&str], may_fail: bool) -> String {
    let out = Command::new("git").args(args).current_dir(dir).env("GIT_TERMINAL_PROMPT", "0").output().unwrap();
    assert!(may_fail || out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

pub fn git(dir: &Path, args: &[&str]) -> String {
    git_in(dir, args, false)
}

/// A new repository in `dir` on `main`, with the test config.
pub fn init(dir: &Path) {
    std::fs::create_dir_all(dir).unwrap();
    git(dir, &["init", "-q", "-b", "main"]);
    for (key, value) in [
        ("user.name", "Test"),
        ("user.email", "test@example.invalid"),
        ("commit.gpgsign", "false"),
        ("tag.gpgsign", "false"),
        ("credential.helper", ""),
        ("core.autocrlf", "false"),
    ] {
        git(dir, &["config", key, value]);
    }
}

/// Writes `file` and commits it.
pub fn commit(dir: &Path, file: &str, content: &str, message: &str) {
    write(dir, file, content);
    git(dir, &["add", "--", file]);
    git(dir, &["commit", "-q", "-m", message]);
}

pub fn write(dir: &Path, file: &str, content: &str) {
    let path = dir.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}

pub async fn open(dir: &Path) -> Repo {
    let found = find_git(None, Path::new("no-modules")).await.expect("git on the PATH");
    let runner: Arc<dyn GitRunner> = Arc::new(LocalGit { program: found.program });
    Repo::discover(runner, dir).await.unwrap().expect("a repository")
}
