//! An SSH connection: the host key checked against `known_hosts` (an unknown key is the user's decision, a changed one is
//! refused whatever the answer), then the user's agent-less authentication — identity files (a passphrase is asked,
//! never kept), then the password (asked, not remembered). `exec` runs a command; `sftp` opens the file subsystem.
//! shortcut: no `ProxyJump` / `ProxyCommand` transport, no SSH agent, no keyboard-interactive; the configuration is read
//! (`config`) but only a direct connection is made. Add them when a host needs them.
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use russh::client;
use russh::keys::{PrivateKeyWithHashAlg, PublicKeyOrCertificate};

use crate::config::{HostConfig, Strict};
use crate::known_hosts::{self, Known};

/// What the user is asked. Nothing here is answered by a shortcut: an unknown host key needs an explicit « Oui ».
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Prompt {
    HostKey { host: String, fingerprint: String, key_type: String },
    Passphrase { key: String },
    Password { user: String, host: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Yes,
    No,
    Secret(String),
}

#[async_trait]
pub trait Prompter: Send + Sync {
    async fn ask(&self, prompt: Prompt) -> Answer;
}

/// How the connection ended up (what the status bar says).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConnError {
    /// The user refused the unknown host key.
    HostKeyRefused,
    /// The key on file differs: never accepted.
    HostKeyChanged { expected: Vec<String> },
    HostKeyRevoked,
    AuthFailed,
    Other(String),
}

impl std::fmt::Display for ConnError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::HostKeyRefused => f.write_str("clé d'hôte refusée"),
            Self::HostKeyChanged { expected } => write!(f, "LA CLÉ DE L'HÔTE A CHANGÉ (attendue : {}) : connexion refusée, quelqu'un se fait peut-être passer pour ce serveur", expected.join(", ")),
            Self::HostKeyRevoked => f.write_str("la clé de l'hôte est révoquée (@revoked) : connexion refusée"),
            Self::AuthFailed => f.write_str("authentification refusée par le serveur"),
            Self::Other(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for ConnError {}

struct Client {
    host: String,
    port: u16,
    files: Vec<PathBuf>,
    strict: Strict,
    prompter: Arc<dyn Prompter>,
    /// The file a confirmed key is added to.
    add_to: Option<PathBuf>,
    outcome: Arc<Mutex<Option<ConnError>>>,
}

impl client::Handler for Client {
    type Error = russh::Error;

    async fn check_server_key(&mut self, key: &PublicKeyOrCertificate) -> Result<bool, Self::Error> {
        let PublicKeyOrCertificate::PublicKey { key, .. } = key else {
            *self.outcome.lock().unwrap() = Some(ConnError::Other("les certificats d'hôte ne sont pas pris en charge".into()));
            return Ok(false);
        };
        let (Ok(blob), key_type) = (key.to_bytes(), key.algorithm().as_str().to_string()) else { return Ok(false) };
        match known_hosts::check(&self.files, &self.host, self.port, &key_type, &blob) {
            Known::Known => Ok(true),
            Known::Changed { expected } => {
                *self.outcome.lock().unwrap() = Some(ConnError::HostKeyChanged { expected });
                Ok(false)
            }
            Known::Revoked => {
                *self.outcome.lock().unwrap() = Some(ConnError::HostKeyRevoked);
                Ok(false)
            }
            Known::Unknown { fingerprint, key_type } => {
                let yes = self.strict != Strict::Yes
                    && self.prompter.ask(Prompt::HostKey { host: known_hosts::entry_name(&self.host, self.port), fingerprint, key_type: key_type.clone() }).await == Answer::Yes;
                if !yes {
                    *self.outcome.lock().unwrap() = Some(ConnError::HostKeyRefused);
                    return Ok(false);
                }
                if let Some(file) = &self.add_to {
                    let _ = known_hosts::append(file, &self.host, self.port, &key_type, &blob);
                }
                Ok(true)
            }
        }
    }
}

pub struct Connection {
    handle: client::Handle<Client>,
    pub config: HostConfig,
}

fn other(e: impl std::fmt::Display) -> ConnError {
    ConnError::Other(e.to_string())
}

impl Connection {
    /// Connects, checks the host key, authenticates. `identity_defaults`: the files tried when the configuration names none.
    pub async fn open(config: &HostConfig, identity_defaults: &[PathBuf], prompter: Arc<dyn Prompter>) -> Result<Arc<Self>, ConnError> {
        let outcome = Arc::new(Mutex::new(None));
        let handler = Client {
            host: config.host_name.clone(),
            port: config.port,
            files: config.known_hosts_files.clone(),
            strict: config.strict,
            prompter: prompter.clone(),
            add_to: config.known_hosts_files.first().cloned(),
            outcome: outcome.clone(),
        };
        let cfg = Arc::new(client::Config { keepalive_interval: config.server_alive_interval.map(|s| Duration::from_secs(u64::from(s))).or(Some(Duration::from_secs(15))), keepalive_max: 3, ..Default::default() });
        let connecting = client::connect(cfg, (config.host_name.as_str(), config.port), handler);
        let timeout = Duration::from_secs(u64::from(config.connect_timeout.unwrap_or(15)));
        let mut handle = match tokio::time::timeout(timeout, connecting).await {
            Err(_) => return Err(ConnError::Other(format!("{}:{} ne répond pas ({} s)", config.host_name, config.port, timeout.as_secs()))),
            Ok(Err(e)) => return Err(outcome.lock().unwrap().take().unwrap_or_else(|| other(e))),
            Ok(Ok(h)) => h,
        };
        let user = config.user.clone().unwrap_or_else(|| std::env::var(if cfg!(windows) { "USERNAME" } else { "USER" }).unwrap_or_default());

        let files: Vec<&PathBuf> = if config.identity_files.is_empty() { identity_defaults.iter().collect() } else { config.identity_files.iter().collect() };
        for file in files.into_iter().filter(|f| f.is_file()) {
            let mut key = russh::keys::load_secret_key(file, None);
            if matches!(key, Err(russh::keys::Error::KeyIsEncrypted)) {
                match prompter.ask(Prompt::Passphrase { key: file.display().to_string() }).await {
                    Answer::Secret(p) => key = russh::keys::load_secret_key(file, Some(&p)),
                    _ => continue,
                }
            }
            let Ok(key) = key else { continue };
            let hash = handle.best_supported_rsa_hash().await.map_err(other)?.flatten();
            if handle.authenticate_publickey(user.clone(), PrivateKeyWithHashAlg::new(Arc::new(key), hash)).await.map_err(other)?.success() {
                return Ok(Arc::new(Self { handle, config: config.clone() }));
            }
        }
        match prompter.ask(Prompt::Password { user: user.clone(), host: config.host_name.clone() }).await {
            Answer::Secret(pw) => {
                if handle.authenticate_password(user, pw).await.map_err(other)?.success() {
                    return Ok(Arc::new(Self { handle, config: config.clone() }));
                }
                Err(ConnError::AuthFailed)
            }
            _ => Err(ConnError::AuthFailed),
        }
    }

    /// Runs `command` (a shell command line, already quoted by the caller) and collects its output.
    pub async fn exec(&self, command: &str) -> Result<ExecOutput, ConnError> {
        self.exec_with_stdin(command, None).await
    }

    /// `exec` feeding `stdin` (then closing it). Dropping the future closes the channel: the remote process ends.
    pub async fn exec_with_stdin(&self, command: &str, stdin: Option<Vec<u8>>) -> Result<ExecOutput, ConnError> {
        let mut channel = self.handle.channel_open_session().await.map_err(other)?;
        channel.exec(true, command).await.map_err(other)?;
        if let Some(input) = stdin {
            channel.data(&input[..]).await.map_err(other)?;
        }
        channel.eof().await.map_err(other)?;
        let (mut stdout, mut stderr, mut code) = (Vec::new(), Vec::new(), None);
        while let Some(msg) = channel.wait().await {
            match msg {
                russh::ChannelMsg::Data { data } => stdout.extend_from_slice(&data),
                russh::ChannelMsg::ExtendedData { data, .. } => stderr.extend_from_slice(&data),
                russh::ChannelMsg::ExitStatus { exit_status } => code = Some(exit_status),
                _ => {}
            }
        }
        Ok(ExecOutput { stdout, stderr, code: code.map(|c| c as i32) })
    }

    /// A channel running `command`, for the caller to read and write as it goes (`SshExec`).
    pub async fn open_exec(&self, command: &str) -> Result<russh::Channel<russh::client::Msg>, ConnError> {
        let channel = self.handle.channel_open_session().await.map_err(other)?;
        channel.exec(true, command).await.map_err(other)?;
        Ok(channel)
    }

    /// `command` with a PTY of `cols`×`rows` (a terminal).
    pub async fn open_exec_pty(&self, command: &str, cols: u16, rows: u16) -> Result<russh::Channel<russh::client::Msg>, ConnError> {
        let channel = self.handle.channel_open_session().await.map_err(other)?;
        channel.request_pty(true, "xterm-256color", u32::from(cols), u32::from(rows), 0, 0, &[]).await.map_err(other)?;
        channel.exec(true, command).await.map_err(other)?;
        Ok(channel)
    }

    /// A channel to `target` as the remote machine reaches it (`direct-tcpip`, or `direct-streamlocal` for a socket).
    pub async fn open_forward(&self, target: &crate::tunnel::Target, from_host: &str, from_port: u16) -> Result<russh::Channel<russh::client::Msg>, ConnError> {
        match target {
            crate::tunnel::Target::Tcp(h, p) => self.handle.channel_open_direct_tcpip(h.clone(), u32::from(*p), from_host.to_string(), u32::from(from_port)).await,
            crate::tunnel::Target::Unix(path) => self.handle.channel_open_direct_streamlocal(path.clone()).await,
        }
        .map_err(other)
    }

    /// The SFTP subsystem of this connection.
    pub async fn sftp(&self) -> Result<russh_sftp::client::SftpSession, ConnError> {
        let channel = self.handle.channel_open_session().await.map_err(other)?;
        channel.request_subsystem(true, "sftp").await.map_err(other)?;
        russh_sftp::client::SftpSession::new(channel.into_stream()).await.map_err(other)
    }

    pub async fn close(&self) {
        let _ = self.handle.disconnect(russh::Disconnect::ByApplication, "", "en").await;
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecOutput {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub code: Option<i32>,
}

impl ExecOutput {
    pub fn stdout_text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }
}

/// A word quoted for a POSIX shell: single quotes, with `'` as `'\''`. Remote command lines are always built with it.
pub fn shell_quote(s: &str) -> String {
    if !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "_-./=:@%+,".contains(c)) {
        return s.to_string();
    }
    format!("'{}'", s.replace('\'', "'\\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_quote_is_posix_safe() {
        assert_eq!(shell_quote("abc-1.rs"), "abc-1.rs");
        assert_eq!(shell_quote("a b"), "'a b'");
        assert_eq!(shell_quote("it's"), "'it'\\''s'");
        assert_eq!(shell_quote(""), "''");
        assert_eq!(shell_quote("$(rm -rf ~)"), "'$(rm -rf ~)'");
    }
}
