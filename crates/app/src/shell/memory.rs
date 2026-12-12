//! A ceiling on the language servers' memory (« Réglages › Général »): a server that holds more, with what it started
//! (rust-analyzer's proc-macro server), is restarted, which gives its memory back; at most once in `AGAIN`, then the
//! windows of its project are only told that the ceiling is too low for it.
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use absinthe_i18n::tr;
use absinthe_lsp::ServerKey;

use super::Shell;

/// How often the servers are measured.
const EVERY: Duration = Duration::from_secs(30);
/// A server restarted for its memory is not restarted again before this.
const AGAIN: Duration = Duration::from_secs(30 * 60);

#[derive(Debug, PartialEq)]
pub(super) enum Verdict {
    Fine,
    Restart,
    /// Over again soon after a restart: said once, not restarted.
    TooLow,
    /// Already said.
    Quiet,
}

/// What to do with a server holding `bytes` under a ceiling of `limit` bytes (0: none), last restarted for its memory
/// `since` ago, and already told about (`warned`).
pub(super) fn verdict(bytes: u64, limit: u64, since: Option<Duration>, warned: bool) -> Verdict {
    if limit == 0 || bytes <= limit {
        return Verdict::Fine;
    }
    match since {
        Some(t) if t < AGAIN && warned => Verdict::Quiet,
        Some(t) if t < AGAIN => Verdict::TooLow,
        _ => Verdict::Restart,
    }
}

/// `1,5 Go`, `3,4 GB`: in the interface's language.
fn gb(bytes: u64) -> String {
    let n = format!("{:.1}", bytes as f64 / (1024. * 1024. * 1024.));
    tr!("rs.app.memory.gb", value = if absinthe_i18n::language() == "fr" { n.replace('.', ",") } else { n })
}

/// Measures the servers every `EVERY` while the shell lives.
pub(super) async fn watch(shell: Weak<Shell>) {
    let mut restarted: HashMap<ServerKey, Instant> = HashMap::new();
    let mut warned: Vec<ServerKey> = Vec::new();
    loop {
        tokio::time::sleep(EVERY).await;
        let Some(shell) = shell.upgrade() else { return };
        let limit = u64::from(shell.store.load_settings().lsp_memory_mb) * 1024 * 1024;
        if limit == 0 {
            continue;
        }
        let servers = shell.lsp.processes();
        let pids: Vec<u32> = servers.iter().map(|(_, pid)| *pid).collect();
        let Ok(sizes) = tokio::task::spawn_blocking(move || crate::status::trees_memory(&pids)).await else { continue };
        for ((key, _), bytes) in servers.into_iter().zip(sizes) {
            let since = restarted.get(&key).map(Instant::elapsed);
            match verdict(bytes, limit, since, warned.contains(&key)) {
                Verdict::Fine | Verdict::Quiet => {}
                Verdict::Restart => {
                    tracing::info!("{key} : {bytes} octets, au-delà de la limite de {limit} : redémarré");
                    shell.lsp.restart(&key);
                    restarted.insert(key.clone(), Instant::now());
                    warned.retain(|k| *k != key);
                    let text = tr!("rs.app.memory.restarted", server = key.server.as_str(), used = gb(bytes), limit = gb(limit));
                    shell.tell(key.root.clone(), text);
                }
                Verdict::TooLow => {
                    warned.push(key.clone());
                    let text = tr!("rs.app.memory.too_low", server = key.server.as_str(), used = gb(bytes), limit = gb(limit));
                    shell.tell(key.root.clone(), text);
                }
            }
        }
    }
}

impl Shell {
    /// A message for the windows of the project holding `root` (`Project::notices`).
    pub(super) fn tell(&self, root: PathBuf, text: String) {
        self.events.notices.lock().unwrap().retain(|l| l.unbounded_send((root.clone(), text.clone())).is_ok());
    }
}

/// Started with the shell.
pub(super) fn start(shell: &Arc<Shell>) {
    shell.rt.spawn(watch(Arc::downgrade(shell)));
}

#[cfg(test)]
mod tests {
    use super::{verdict, Verdict, AGAIN};
    use std::time::Duration;

    #[test]
    fn a_server_over_the_ceiling_restarts_once_then_is_only_told_about() {
        let gb = 1024 * 1024 * 1024;
        assert_eq!(verdict(5 * gb, 0, None, false), Verdict::Fine, "no ceiling");
        assert_eq!(verdict(3 * gb, 4 * gb, None, false), Verdict::Fine);
        assert_eq!(verdict(5 * gb, 4 * gb, None, false), Verdict::Restart);
        assert_eq!(verdict(5 * gb, 4 * gb, Some(Duration::from_secs(60)), false), Verdict::TooLow);
        assert_eq!(verdict(5 * gb, 4 * gb, Some(Duration::from_secs(60)), true), Verdict::Quiet);
        assert_eq!(verdict(5 * gb, 4 * gb, Some(AGAIN + Duration::from_secs(1)), true), Verdict::Restart, "long after: once more");
    }
}
