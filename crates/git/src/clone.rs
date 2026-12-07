//! `git clone` for the home screen: the user's `git` does the work (its credential helpers, its config); this only picks
//! the folder, refuses to touch anything that exists, and removes the half-cloned folder when cancelled.
use absinthe_i18n::tr;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use absinthe_core::process::command;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio_util::sync::CancellationToken;

/// `https://host/a/b.git` → `b`, `git@host:a/b` → `b`, a local path → its last name.
pub fn folder_name(url: &str) -> Option<String> {
    let last = url.trim().trim_end_matches(['/', '\\']).rsplit(['/', '\\', ':']).next()?;
    let name = last.strip_suffix(".git").unwrap_or(last);
    (!name.is_empty() && name != "." && name != "..").then(|| name.to_string())
}

/// Clones `url` into `parent/<name>` (the name from the address when `name` is `None`); `progress` gets git's
/// progress lines. The folder it returns is the new project.
pub async fn clone(url: &str, parent: &Path, name: Option<&str>, cancel: &CancellationToken, progress: &(dyn Fn(String) + Sync)) -> Result<PathBuf, String> {
    let url = url.trim();
    if url.is_empty() || url.starts_with('-') {
        return Err(tr!("rs.git.clone.repository_address_refused").into());
    }
    let name = name.map(str::to_string).or_else(|| folder_name(url)).ok_or(tr!("rs.git.clone.cannot_derive_the_folder_name"))?;
    if name.contains(['/', '\\']) || name.starts_with("..") {
        return Err(tr!("rs.git.clone.folder_name_refused").into());
    }
    let target = parent.join(&name);
    if std::fs::read_dir(&target).is_ok_and(|mut d| d.next().is_some()) || (target.is_file()) {
        return Err(tr!("rs.git.clone.already_exists_and_is_not", a0 = target.display()));
    }
    let existed = target.exists();
    let mut cmd = command(Path::new("git"));
    cmd.args(["clone", "--progress", "--", url]).arg(&target).env("GIT_TERMINAL_PROMPT", "0").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| tr!("rs.git.clone.git_was_not_found", e = e))?;
    let mut lines = BufReader::new(child.stderr.take().ok_or(tr!("rs.git.clone.git_output_unavailable"))?).split(b'\r');
    let mut last = String::new();
    let result = loop {
        tokio::select! {
            () = cancel.cancelled() => {
                let _ = child.kill().await;
                break Err(tr!("rs.git.clone.clone_cancelled").to_string());
            }
            line = lines.next_segment() => match line {
                Ok(Some(l)) => {
                    let text = String::from_utf8_lossy(&l).trim().to_string();
                    if !text.is_empty() {
                        progress(text.clone());
                        last = text;
                    }
                }
                _ => match child.wait().await {
                    Ok(s) if s.success() => break Ok(()),
                    _ => break Err(last.clone()),
                },
            },
        }
    };
    if result.is_err() && !existed {
        let _ = std::fs::remove_dir_all(&target);
    }
    result.map(|()| target)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn git(dir: &Path, args: &[&str]) {
        assert!(std::process::Command::new("git").args(["-c", "user.name=t", "-c", "user.email=t@t"]).args(args).current_dir(dir).output().unwrap().status.success(), "{args:?}");
    }

    fn source() -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        git(d.path(), &["init", "-q"]);
        std::fs::write(d.path().join("a.txt"), "x").unwrap();
        git(d.path(), &["add", "."]);
        git(d.path(), &["commit", "-q", "-m", "one"]);
        d
    }

    #[test]
    fn names_from_addresses() {
        assert_eq!(folder_name("https://github.com/a/b.git").as_deref(), Some("b"));
        assert_eq!(folder_name("git@host:a/c").as_deref(), Some("c"));
        assert_eq!(folder_name("D:\\x\\d\\").as_deref(), Some("d"));
        assert_eq!(folder_name(".."), None);
    }

    #[tokio::test]
    async fn clones_local_bare_repo() {
        let (src, dst) = (source(), tempfile::tempdir().unwrap());
        let got = clone(src.path().to_str().unwrap(), dst.path(), Some("copy"), &CancellationToken::new(), &|_| {}).await.unwrap();
        assert!(got.join("a.txt").is_file());
    }

    #[tokio::test]
    async fn cancel_removes_partial_folder() {
        let (src, dst) = (source(), tempfile::tempdir().unwrap());
        let token = CancellationToken::new();
        token.cancel();
        assert!(clone(src.path().to_str().unwrap(), dst.path(), Some("copy"), &token, &|_| {}).await.is_err());
        assert!(!dst.path().join("copy").exists());
    }

    #[tokio::test]
    async fn existing_non_empty_target_refused() {
        let (src, dst) = (source(), tempfile::tempdir().unwrap());
        std::fs::create_dir(dst.path().join("copy")).unwrap();
        std::fs::write(dst.path().join("copy/keep"), "1").unwrap();
        assert!(clone(src.path().to_str().unwrap(), dst.path(), Some("copy"), &CancellationToken::new(), &|_| {}).await.is_err());
        assert!(dst.path().join("copy/keep").is_file(), "nothing of the existing folder is touched");
    }
}
