//! SSH hosts (`src-tauri/src/ssh.rs`): the hosts of `~/.ssh/config`, connecting (the host-key, passphrase and password
//! questions go to the window that asked, its answer comes back once and is never kept), the links watched and
//! reconnected, a host's processes and ports, and its ports forwarded to this machine.
use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use absinthe_i18n::tr;
use absinthe_remote::config::{self, SshFiles};
use absinthe_remote::connection::{Answer, Connection, Prompt, Prompter, Status};
use absinthe_remote::tunnel::{Target, Tunnel};
use futures::channel::mpsc::{unbounded, UnboundedReceiver, UnboundedSender};
use tokio::sync::oneshot;

use super::Shell;

/// A question of a connection for the window (`sshPrompt`): answered once by `answer`, refused when dropped.
pub struct SshAsk {
    pub alias: String,
    pub prompt: Prompt,
    reply: oneshot::Sender<Answer>,
}

impl SshAsk {
    pub fn answer(self, answer: Answer) {
        let _ = self.reply.send(answer);
    }
}

/// Sends a connection's questions to the window that connected it, now and when it reconnects; a closed window is a
/// refusal.
struct WindowPrompter {
    asks: UnboundedSender<SshAsk>,
    alias: String,
}

impl Prompter for WindowPrompter {
    fn ask<'a, 'b>(&'a self, prompt: Prompt) -> Pin<Box<dyn Future<Output = Answer> + Send + 'b>>
    where
        'a: 'b,
        Self: 'b,
    {
        let (reply, rx) = oneshot::channel();
        let sent = self.asks.unbounded_send(SshAsk { alias: self.alias.clone(), prompt, reply }).is_ok();
        Box::pin(async move { if sent { rx.await.unwrap_or(Answer::No) } else { Answer::No } })
    }
}

/// What the « Hôtes SSH » dialog and the status bar show (`HostState`).
#[derive(Clone, PartialEq, Debug)]
pub struct HostState {
    pub alias: String,
    /// `connected`, `reconnecting` (`offline`: in `~/.ssh/config`, not connected, so not listed here).
    pub state: &'static str,
    pub message: Option<String>,
    /// Projects open on it in this application.
    pub projects: usize,
}

/// A connected host's busiest processes, listening ports, and `(remote, local)` ports forwarded now.
pub struct Inspect {
    pub processes: Vec<absinthe_remote::inspect::Proc>,
    pub ports: Vec<absinthe_remote::inspect::Port>,
    pub forwards: Vec<(u16, u16)>,
}

#[derive(Default)]
pub(super) struct Ssh {
    last_error: Mutex<HashMap<String, String>>,
    forwards: Mutex<HashMap<(String, u16), Tunnel>>,
    watching: AtomicBool,
    listeners: Mutex<Vec<UnboundedSender<()>>>,
}

impl Ssh {
    /// The windows read the hosts again (`sshStatus`).
    fn changed(&self) {
        self.listeners.lock().unwrap().retain(|l| l.unbounded_send(()).is_ok());
    }
}

fn home() -> PathBuf {
    PathBuf::from(std::env::var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).unwrap_or_default())
}

/// `ssh://alias/path` → `alias`; also a project root the core names `/@ssh/alias/…`. `None` for a local path.
pub fn ssh_alias(path: &str) -> Option<String> {
    let p = path.replace('\\', "/");
    let rest = p.strip_prefix("ssh://").or_else(|| p.strip_prefix("/@ssh/"))?;
    Some(rest.split('/').next().filter(|a| !a.is_empty())?.to_string())
}

impl Shell {
    /// The hosts of `~/.ssh/config` (`ssh_hosts`).
    pub fn ssh_hosts(&self) -> Vec<String> {
        config::hosts(&SshFiles::for_home(&home())).into_iter().map(|h| h.name).collect()
    }

    /// A receiver told each time a host connects, drops, comes back or leaves.
    pub fn ssh_changed(&self) -> UnboundedReceiver<()> {
        let (tx, rx) = unbounded();
        self.ssh.listeners.lock().unwrap().push(tx);
        rx
    }

    fn projects_on(&self, alias: &str) -> usize {
        self.app.lock().unwrap().workspaces().filter(|w| absinthe_core::host::split_virtual(&w.root).is_some_and(|(h, _)| h == alias)).count()
    }

    /// `ssh_connect`: connects `alias` (nothing if it already is); its questions go to `asks`.
    pub fn ssh_connect(self: &Arc<Self>, alias: String, asks: UnboundedSender<SshAsk>) -> impl Future<Output = Result<(), String>> + use<> {
        let shell = self.clone();
        let connecting = self.spawn(async move {
            if let Some(conn) = absinthe_remote::host::connection(&alias)
                && conn.status().await == Status::Connected
            {
                return Ok(());
            }
            let (cfg, _unknown) = config::resolve(&alias, &SshFiles::for_home(&home()))?;
            let ssh = home().join(".ssh");
            let defaults: Vec<PathBuf> = ["id_ed25519", "id_ecdsa", "id_rsa"].iter().map(|n| ssh.join(n)).collect();
            let prompter = Arc::new(WindowPrompter { asks, alias: alias.clone() });
            let conn: Arc<Connection> = Connection::open(&cfg, &defaults, prompter).await.map_err(|e| e.to_string())?;
            // Its projects' files and processes go through it, and so do the tunnels, Docker and databases.
            shell.hosts.register(&alias, absinthe_remote::host::ssh_host(conn));
            shell.ssh.last_error.lock().unwrap().remove(&alias);
            shell.ssh.changed();
            shell.watch_links();
            Ok(())
        });
        async move { connecting.await.unwrap_or_else(|| Err("cancelled".into())) }
    }

    /// `ssh_disconnect`: the link closed, its forwarded ports with it.
    pub fn ssh_disconnect(self: &Arc<Self>, alias: String) -> impl Future<Output = ()> + use<> {
        let shell = self.clone();
        let closing = self.spawn(async move {
            shell.hosts.remove(&alias);
            if let Some(conn) = absinthe_remote::host::connection(&alias) {
                conn.close().await;
            }
            absinthe_remote::host::forget(&alias);
            shell.ssh.forwards.lock().unwrap().retain(|(a, _), _| *a != alias);
            shell.ssh.changed();
        });
        async move {
            closing.await;
        }
    }

    /// `ssh_status`: the hosts connected now and how their links are doing.
    pub fn ssh_status(self: &Arc<Self>) -> impl Future<Output = Vec<HostState>> + use<> {
        let shell = self.clone();
        let reading = self.spawn(async move {
            let mut out = Vec::new();
            for alias in absinthe_remote::host::connected() {
                let Some(conn) = absinthe_remote::host::connection(&alias) else { continue };
                let state = if conn.status().await == Status::Connected { "connected" } else { "reconnecting" };
                let message = shell.ssh.last_error.lock().unwrap().get(&alias).cloned();
                out.push(HostState { projects: shell.projects_on(&alias), alias, state, message });
            }
            out
        });
        async move { reading.await.unwrap_or_default() }
    }

    /// `ssh_inspect`: the host's busiest processes, listening ports and the ports forwarded here.
    pub fn ssh_inspect(self: &Arc<Self>, alias: String) -> impl Future<Output = Result<Inspect, String>> + use<> {
        let shell = self.clone();
        let reading = self.spawn(async move {
            let conn = absinthe_remote::host::connection(&alias).ok_or_else(|| tr!("rs.app.ssh.the_host_is_not_connected", alias = alias.as_str()))?;
            let (processes, ports) = tokio::join!(absinthe_remote::inspect::processes(&conn), absinthe_remote::inspect::ports(&conn));
            let forwards = shell.ssh.forwards.lock().unwrap().iter().filter(|((a, _), _)| *a == alias).map(|((_, p), t)| (*p, t.port)).collect();
            Ok(Inspect { processes, ports, forwards })
        });
        async move { reading.await.unwrap_or_else(|| Err("cancelled".into())) }
    }

    /// `ssh_forward`: remote `port` reachable on this machine's loopback (`ssh -L`), or no longer (`stop`); the local port.
    pub fn ssh_forward(self: &Arc<Self>, alias: String, port: u16, stop: bool) -> impl Future<Output = Result<u16, String>> + use<> {
        let shell = self.clone();
        let forwarding = self.spawn(async move {
            if stop {
                shell.ssh.forwards.lock().unwrap().remove(&(alias, port));
                return Ok(0);
            }
            let conn = absinthe_remote::host::connection(&alias).ok_or_else(|| tr!("rs.app.ssh.the_host_is_not_connected", alias = alias.as_str()))?;
            let t = Tunnel::open(conn, Target::Tcp("127.0.0.1".into(), port)).await.map_err(|e| e.to_string())?;
            let local = t.port;
            shell.ssh.forwards.lock().unwrap().insert((alias, port), t);
            Ok(local)
        });
        async move { forwarding.await.unwrap_or_else(|| Err("cancelled".into())) }
    }

    /// While any host is connected: its link is checked every 2 s, a change is announced, and a dropped link is
    /// reconnected (1, 2, 4… 30 s apart) as long as a project is open on it. A password or passphrase is asked again in
    /// the window that connected it.
    fn watch_links(self: &Arc<Self>) {
        if self.ssh.watching.swap(true, Ordering::SeqCst) {
            return;
        }
        let weak = Arc::downgrade(self);
        self.rt.spawn(async move {
            let mut last: HashMap<String, &'static str> = HashMap::new();
            let mut backoff: HashMap<String, (u64, std::time::Instant)> = HashMap::new();
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                let Some(shell) = weak.upgrade() else { return };
                let aliases = absinthe_remote::host::connected();
                if aliases.is_empty() && last.is_empty() {
                    shell.ssh.watching.store(false, Ordering::SeqCst);
                    return;
                }
                last.retain(|a, _| aliases.contains(a));
                let mut changed = false;
                for alias in aliases {
                    let Some(conn) = absinthe_remote::host::connection(&alias) else { continue };
                    let mut state = if conn.status().await == Status::Connected { "connected" } else { "reconnecting" };
                    if state == "reconnecting" {
                        let wanted = shell.projects_on(&alias) > 0;
                        let (wait, since) = backoff.get(&alias).copied().unwrap_or((1, std::time::Instant::now() - std::time::Duration::from_secs(60)));
                        if wanted && since.elapsed().as_secs() >= wait {
                            match conn.ensure().await {
                                Ok(()) => {
                                    backoff.remove(&alias);
                                    shell.ssh.last_error.lock().unwrap().remove(&alias);
                                    state = "connected";
                                }
                                Err(e) => {
                                    backoff.insert(alias.clone(), ((wait * 2).min(30), std::time::Instant::now()));
                                    shell.ssh.last_error.lock().unwrap().insert(alias.clone(), e.to_string());
                                }
                            }
                        }
                    }
                    if last.get(&alias) != Some(&state) {
                        last.insert(alias, state);
                        changed = true;
                    }
                }
                if changed {
                    shell.ssh.changed();
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::ssh_alias;

    #[test]
    fn a_remote_project_names_its_host() {
        assert_eq!(ssh_alias("ssh://vps/srv/app").as_deref(), Some("vps"));
        assert_eq!(ssh_alias("\\@ssh\\vps\\srv").as_deref(), Some("vps"));
        assert_eq!(ssh_alias("D:\\DEV\\app"), None);
        assert_eq!(ssh_alias("ssh:///x"), None);
    }
}
