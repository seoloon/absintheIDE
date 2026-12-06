//! SSH hosts: connecting (the host-key and password questions go to the window, the answer comes back through
//! `ssh_answer`) and registering the connection as the host of `ssh://alias/...` projects.
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use absinthe_core::events::CoreEvent;
use absinthe_core::ids::WindowId;
use absinthe_remote::config::{self, SshFiles};
use absinthe_remote::connection::{Answer, Connection, Prompt, Prompter};
use async_trait::async_trait;
use tauri::{AppHandle, Manager};
use tokio::sync::oneshot;

use crate::state::Core;

static PENDING: OnceLock<Mutex<HashMap<String, oneshot::Sender<Answer>>>> = OnceLock::new();
fn pending() -> &'static Mutex<HashMap<String, oneshot::Sender<Answer>>> {
    PENDING.get_or_init(Default::default)
}

struct WindowPrompter {
    core: Arc<dyn absinthe_core::events::EventSink>,
    window: WindowId,
    alias: String,
}

#[async_trait]
impl Prompter for WindowPrompter {
    async fn ask(&self, prompt: Prompt) -> Answer {
        let id = format!("ssh-{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
        let (tx, rx) = oneshot::channel();
        pending().lock().unwrap().insert(id.clone(), tx);
        let value = match prompt {
            Prompt::HostKey { host, fingerprint, key_type } => serde_json::json!({ "kind": "hostKey", "host": host, "fingerprint": fingerprint, "keyType": key_type }),
            Prompt::Passphrase { key } => serde_json::json!({ "kind": "passphrase", "key": key }),
            Prompt::Password { user, host } => serde_json::json!({ "kind": "password", "user": user, "host": host }),
        };
        self.core.to_window(&self.window, CoreEvent::SshPrompt { id: id.clone(), alias: self.alias.clone(), prompt: value });
        // A closed window drops the sender: that is a refusal.
        rx.await.unwrap_or(Answer::No)
    }
}

fn home() -> PathBuf {
    PathBuf::from(std::env::var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).unwrap_or_default())
}

#[tauri::command]
pub fn ssh_hosts() -> Vec<String> {
    config::hosts(&SshFiles::for_home(&home())).into_iter().map(|h| h.name).collect()
}

/// `answer`: `"yes"`, `"no"`, or the secret typed.
#[tauri::command]
pub fn ssh_answer(id: String, yes: Option<bool>, secret: Option<String>) {
    if let Some(tx) = pending().lock().unwrap().remove(&id) {
        let _ = tx.send(match (secret, yes) {
            (Some(s), _) => Answer::Secret(s),
            (None, Some(true)) => Answer::Yes,
            _ => Answer::No,
        });
    }
}

#[tauri::command]
pub async fn ssh_connect(app: AppHandle, window: WindowId, alias: String) -> Result<(), String> {
    let (cfg, _unknown) = config::resolve(&alias, &SshFiles::for_home(&home()))?;
    let ssh = home().join(".ssh");
    let defaults: Vec<PathBuf> = ["id_ed25519", "id_ecdsa", "id_rsa"].iter().map(|n| ssh.join(n)).collect();
    let (hosts, sink) = {
        let core = app.state::<Core>();
        (core.hosts.clone(), core.sink.clone())
    };
    let prompter = Arc::new(WindowPrompter { core: sink, window, alias: alias.clone() });
    let conn: Arc<Connection> = Connection::open(&cfg, &defaults, prompter).await.map_err(|e| e.to_string())?;
    hosts.register(&alias, absinthe_remote::host::ssh_host(conn));
    Ok(())
}

#[tauri::command]
pub async fn ssh_disconnect(app: AppHandle, alias: String) {
    app.state::<Core>().hosts.remove(&alias);
    absinthe_remote::host::forget(&alias);
}
