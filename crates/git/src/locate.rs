//! Which `git` runs (conception §2.1): the path set in « Réglages › Git », then `git` on the `PATH`, then the MinGit
//! the IDE installed. The system's git comes first: it is the user's tool, with their config, credentials and hooks.

use std::path::{Path, PathBuf};
use std::process::Stdio;

use serde::Serialize;

pub const MIN_VERSION: (u32, u32, u32) = (2, 40, 0);

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    User,
    System,
    /// MinGit installed by the IDE in `<data>/servers/git` (Windows).
    Module,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Located {
    pub program: PathBuf,
    pub version: (u32, u32, u32),
    pub source: Source,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum GitMissing {
    NotFound,
    /// The first git found is older than `MIN_VERSION` (and no other is recent enough).
    TooOld { program: PathBuf, version: (u32, u32, u32) },
}

/// `git version 2.45.1.windows.1`, `git version 2.39.3 (Apple Git-146)` → (2, 45, 1), (2, 39, 3).
pub fn parse_version(out: &str) -> Option<(u32, u32, u32)> {
    let mut n = out.trim().strip_prefix("git version ")?.split(['.', ' ']).map(|p| p.parse::<u32>().ok());
    Some((n.next()??, n.next()??, n.next().flatten().unwrap_or(0)))
}

/// `program`, if `git --version` printed a version at least `MIN_VERSION`.
fn accept(program: PathBuf, source: Source, out: &str) -> Result<Located, GitMissing> {
    match parse_version(out) {
        Some(version) if version >= MIN_VERSION => Ok(Located { program, version, source }),
        Some(version) => Err(GitMissing::TooOld { program, version }),
        None => Err(GitMissing::NotFound),
    }
}

/// `modules_dir`: `<data>/servers`, where « Réglages › Modules » installs MinGit.
pub async fn find_git(user: Option<&Path>, modules_dir: &Path) -> Result<Located, GitMissing> {
    let exe = format!("git{}", std::env::consts::EXE_SUFFIX);
    let system = std::env::var_os("PATH").and_then(|p| std::env::split_paths(&p).map(|d| d.join(&exe)).find(|f| f.is_file()));
    let candidates = [
        user.map(|p| (p.to_path_buf(), Source::User)),
        system.map(|p| (p, Source::System)),
        cfg!(windows).then(|| (modules_dir.join("git").join("cmd").join(&exe), Source::Module)),
    ];
    let mut first = GitMissing::NotFound;
    for (program, source) in candidates.into_iter().flatten() {
        // macOS: `/usr/bin/git` without the developer tools opens their install dialog instead of running.
        if cfg!(target_os = "macos") && program == Path::new("/usr/bin/git") && !succeeds(Path::new("xcode-select"), "-p").await {
            continue;
        }
        let Ok(out) = absinthe_core::process::command(&program).arg("--version").stdin(Stdio::null()).output().await else { continue };
        match accept(program, source, &String::from_utf8_lossy(&out.stdout)) {
            Ok(found) => return Ok(found),
            Err(old @ GitMissing::TooOld { .. }) if first == GitMissing::NotFound => first = old,
            Err(_) => {}
        }
    }
    Err(first)
}

async fn succeeds(program: &Path, arg: &str) -> bool {
    let mut cmd = absinthe_core::process::command(program);
    cmd.arg(arg).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    cmd.status().await.is_ok_and(|s| s.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_windows_and_apple_versions() {
        assert_eq!(parse_version("git version 2.45.1.windows.1\n"), Some((2, 45, 1)));
        assert_eq!(parse_version("git version 2.39.3 (Apple Git-146)"), Some((2, 39, 3)));
        assert_eq!(parse_version("git version 2.50.0"), Some((2, 50, 0)));
        assert_eq!(parse_version("bash: git: command not found"), None);
    }

    #[test]
    fn too_old_version_is_refused() {
        let git = PathBuf::from("git");
        assert_eq!(accept(git.clone(), Source::System, "git version 2.39.3 (Apple Git-146)"), Err(GitMissing::TooOld { program: git.clone(), version: (2, 39, 3) }));
        assert_eq!(accept(git.clone(), Source::System, "git version 2.40.0").map(|l| l.version), Ok((2, 40, 0)));
        assert_eq!(accept(git, Source::Module, "garbage"), Err(GitMissing::NotFound));
    }
}
