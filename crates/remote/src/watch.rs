//! Changes on the remote machine, as the project's watcher reports local ones: the tree is listed over SSH every few
//! seconds and compared with the last listing. shortcut: polling with GNU `find -printf` (no inotify, no macOS or BSD
//! remote); add an `inotifywait -m` feed when a tree is too big to list every 2 s.
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use absinthe_core::host::virtual_path;

use crate::connection::{Connection, shell_quote};

/// Skipped trees: build output and dependencies change constantly and nothing in the IDE shows them.
const SKIPPED: &[&str] = &["node_modules", "target", ".git", "dist", ".next", ".venv", "__pycache__"];

pub fn list_command(root: &str) -> String {
    let prune: Vec<String> = SKIPPED.iter().map(|n| format!("-name {n}")).collect();
    let fmt = "'%p\t%T@\t%s\n'";
    // What git status depends on lives in `.git`: HEAD, the index and the refs.
    format!(
        "cd {} && {{ find . \\( {} \\) -prune -o -printf {fmt}; find .git -maxdepth 1 -type f -printf {fmt}; find .git/refs -type f -printf {fmt}; }} 2>/dev/null",
        shell_quote(root),
        prune.join(" -o ")
    )
}

pub fn parse(listing: &str) -> HashMap<String, (String, String)> {
    listing
        .lines()
        .filter_map(|l| {
            let mut f = l.split('\t');
            Some((f.next()?.trim_start_matches("./").to_string(), (f.next()?.to_string(), f.next()?.to_string())))
        })
        .filter(|(p, _)| !p.is_empty() && p != ".")
        .collect()
}

/// The paths added, removed or modified between two listings.
pub fn diff(old: &HashMap<String, (String, String)>, new: &HashMap<String, (String, String)>) -> Vec<String> {
    let mut out: Vec<String> = new.iter().filter(|(p, v)| old.get(*p) != Some(v)).map(|(p, _)| p.clone()).collect();
    out.extend(old.keys().filter(|p| !new.contains_key(*p)).cloned());
    out.sort();
    out
}

/// Calls `on_change` with the virtual paths that changed, until the returned task is aborted.
pub fn spawn(conn: Arc<Connection>, host: String, root: String, on_change: impl Fn(Vec<std::path::PathBuf>) + Send + 'static) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let cmd = list_command(&root);
        let mut last: Option<HashMap<String, (String, String)>> = None;
        loop {
            let started = std::time::Instant::now();
            if let Ok(out) = conn.exec(&cmd).await {
                let now = parse(&out.stdout_text());
                if let Some(old) = &last {
                    let changed: Vec<_> = diff(old, &now).into_iter().filter_map(|p| virtual_path(&host, &format!("{root}/{p}")).ok()).collect();
                    if !changed.is_empty() {
                        on_change(changed);
                    }
                }
                last = Some(now);
            } else {
                last = None; // disconnected: no false « everything changed » on return
            }
            // A slow listing (a big tree, a slow link) is not asked for again at once.
            let pause = Duration::from_secs(2).max(started.elapsed() * 2);
            tokio::time::sleep(pause).await;
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diff_reports_added_removed_and_modified() {
        let old = parse("./a\t1.0\t5\n./b\t1.0\t5\n./.\t1\t0\n");
        let new = parse("./a\t2.0\t5\n./c\t1.0\t1\n");
        assert_eq!(diff(&old, &new), ["a", "b", "c"]);
        assert!(diff(&new, &new).is_empty());
    }

    #[test]
    fn list_command_quotes_the_root_and_skips_dependencies() {
        let c = list_command("/srv/my x");
        assert!(c.starts_with("cd '/srv/my x' && ") && c.contains("-name node_modules") && c.contains("-prune"));
    }
}
