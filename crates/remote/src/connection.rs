//! An SSH connection: the host key checked against `known_hosts` (an unknown key is the user's decision, a changed one is
//! refused whatever the answer), then the user's agent-less authentication — identity files (a passphrase is asked,
//! never kept), then the password (asked, not remembered). `exec` runs a command; `sftp` opens the file subsystem.
//! shortcut: no `ProxyJump` / `ProxyCommand` transport, no SSH agent, no keyboard-interactive; the configuration is read
//! (`config`) but only a direct connection is made. Add them when a host needs them.
use absinthe_i18n::tr;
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
            Self::HostKeyRefused => f.write_str(tr!("rs.remote.connection.host_key_refused")),
            Self::HostKeyChanged { expected } => write!(f, "{}", tr!("rs.remote.connection.the_host_key_has_changed", a0 = expected.join(", "))),
            Self::HostKeyRevoked => f.write_str(tr!("rs.remote.connection.the_host_key_is_revoked")),
            Self::AuthFailed => f.write_str(tr!("rs.remote.connection.authentication_refused_by_the_server")),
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
            *self.outcome.lock().unwrap() = Some(ConnError::Other(tr!("rs.remote.connection.host_certificates_are_not_supported").into()));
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

/// How a connection is doing (what the status bar says).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Connected,
    /// The link dropped; the next use (or `ensure`) connects again.
    Disconnected,
}

pub struct Connection {
    handle: tokio::sync::RwLock<client::Handle<Client>>,
    pub config: HostConfig,
    identity_defaults: Vec<PathBuf>,
    prompter: Arc<dyn Prompter>,
    /// The connection this one goes through (`ProxyJump`): kept alive with it.
    via: Option<Arc<Connection>>,
    /// One reconnection at a time.
    reconnecting: tokio::sync::Mutex<()>,
}

fn other(e: impl std::fmt::Display) -> ConnError {
    ConnError::Other(e.to_string())
}

/// The SSH agents to ask, in order: `IdentityAgent` (`none` turns them off), else the platform's.
#[derive(Debug, PartialEq, Eq)]
enum AgentKind {
    Socket(String),
    NamedPipe(String),
    Pageant,
}

fn agents(config: &HostConfig) -> Vec<AgentKind> {
    match config.identity_agent.as_deref() {
        Some("none") => Vec::new(),
        Some(path) if path != "SSH_AUTH_SOCK" => {
            if cfg!(windows) && path.starts_with("\\\\.\\pipe\\") { vec![AgentKind::NamedPipe(path.to_string())] } else { vec![AgentKind::Socket(path.to_string())] }
        }
        _ => {
            let mut v = Vec::new();
            if let Ok(sock) = std::env::var("SSH_AUTH_SOCK") {
                v.push(AgentKind::Socket(sock));
            }
            if cfg!(windows) {
                v.push(AgentKind::NamedPipe("\\\\.\\pipe\\openssh-ssh-agent".into()));
                v.push(AgentKind::Pageant);
            }
            v
        }
    }
}

/// Tries every key the agent holds; `true` once one is accepted.
async fn try_agent<S>(handle: &mut client::Handle<Client>, user: &str, mut agent: russh::keys::agent::client::AgentClient<S>) -> bool
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let Ok(keys) = agent.request_identities().await else { return false };
    let hash = handle.best_supported_rsa_hash().await.ok().flatten().flatten();
    for identity in keys {
        // Certificates are not used (the host-key side does not support them either).
        let russh::keys::agent::AgentIdentity::PublicKey { key, .. } = identity else { continue };
        if let Ok(r) = handle.authenticate_publickey_with(user.to_string(), key, hash, &mut agent).await
            && r.success()
        {
            return true;
        }
    }
    false
}

async fn agent_auth(handle: &mut client::Handle<Client>, user: &str, config: &HostConfig) -> bool {
    for kind in agents(config) {
        let ok = match kind {
            AgentKind::Socket(path) => {
                #[cfg(unix)]
                {
                    match russh::keys::agent::client::AgentClient::connect_uds(&path).await {
                        Ok(a) => try_agent(handle, user, a).await,
                        Err(_) => false,
                    }
                }
                #[cfg(not(unix))]
                {
                    let _ = path;
                    false
                }
            }
            AgentKind::NamedPipe(path) => {
                #[cfg(windows)]
                {
                    // The pipe is only there while an agent runs: connecting to a missing one waits for it.
                    if !std::path::Path::new(&path).exists() {
                        continue;
                    }
                    match russh::keys::agent::client::AgentClient::connect_named_pipe(&path).await {
                        Ok(a) => try_agent(handle, user, a).await,
                        Err(_) => false,
                    }
                }
                #[cfg(not(windows))]
                {
                    let _ = path;
                    false
                }
            }
            AgentKind::Pageant => {
                #[cfg(windows)]
                {
                    match russh::keys::agent::client::AgentClient::connect_pageant().await {
                        Ok(a) => try_agent(handle, user, a).await,
                        Err(_) => false,
                    }
                }
                #[cfg(not(windows))]
                false
            }
        };
        if ok {
            return true;
        }
    }
    false
}

/// One authenticated SSH session to `config` (directly, or through `via`).
async fn establish(config: &HostConfig, identity_defaults: &[PathBuf], prompter: &Arc<dyn Prompter>, via: Option<&Arc<Connection>>) -> Result<client::Handle<Client>, ConnError> {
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
    let timeout = Duration::from_secs(u64::from(config.connect_timeout.unwrap_or(15)));
    let connected = match via {
        None => tokio::time::timeout(timeout, client::connect(cfg, (config.host_name.as_str(), config.port), handler)).await,
        Some(hop) => {
            let channel = hop.open_forward_raw(&crate::tunnel::Target::Tcp(config.host_name.clone(), config.port), "127.0.0.1", 0).await?;
            tokio::time::timeout(timeout, client::connect_stream(cfg, channel.into_stream(), handler)).await
        }
    };
    let mut handle = match connected {
        Err(_) => return Err(ConnError::Other(tr!("rs.remote.connection.does_not_answer_s", a0 = config.host_name, a1 = config.port, a2 = timeout.as_secs()))),
        Ok(Err(e)) => return Err(outcome.lock().unwrap().take().unwrap_or_else(|| other(e))),
        Ok(Ok(h)) => h,
    };
    let user = config.user.clone().unwrap_or_else(|| std::env::var(if cfg!(windows) { "USERNAME" } else { "USER" }).unwrap_or_default());

    // The agent first (nothing to type), then the key files, then the password.
    // An agent that does not answer (a stale socket, a locked vault) must not hold the connection back.
    if !config.identities_only && tokio::time::timeout(Duration::from_secs(3), agent_auth(&mut handle, &user, config)).await.unwrap_or(false) {
        return Ok(handle);
    }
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
            return Ok(handle);
        }
    }
    match prompter.ask(Prompt::Password { user: user.clone(), host: config.host_name.clone() }).await {
        Answer::Secret(pw) => {
            if handle.authenticate_password(user, pw).await.map_err(other)?.success() {
                return Ok(handle);
            }
            Err(ConnError::AuthFailed)
        }
        _ => Err(ConnError::AuthFailed),
    }
}

impl Connection {
    /// Connects, checks the host key, authenticates. `identity_defaults`: the files tried when the configuration names none.
    /// A `ProxyJump` chain is walked hop by hop (each hop checked and authenticated like the target).
    pub async fn open(config: &HostConfig, identity_defaults: &[PathBuf], prompter: Arc<dyn Prompter>) -> Result<Arc<Self>, ConnError> {
        let mut via: Option<Arc<Connection>> = None;
        for hop in &config.proxy_jump {
            let handle = establish(hop, identity_defaults, &prompter, via.as_ref()).await?;
            via = Some(Arc::new(Self::new(handle, hop.clone(), identity_defaults, prompter.clone(), via.take())));
        }
        let handle = establish(config, identity_defaults, &prompter, via.as_ref()).await?;
        Ok(Arc::new(Self::new(handle, config.clone(), identity_defaults, prompter, via)))
    }

    fn new(handle: client::Handle<Client>, config: HostConfig, identity_defaults: &[PathBuf], prompter: Arc<dyn Prompter>, via: Option<Arc<Connection>>) -> Self {
        Self { handle: tokio::sync::RwLock::new(handle), config, identity_defaults: identity_defaults.to_vec(), prompter, via, reconnecting: tokio::sync::Mutex::new(()) }
    }

    pub async fn status(&self) -> Status {
        if self.handle.read().await.is_closed() { Status::Disconnected } else { Status::Connected }
    }

    /// Connects again if the link dropped (the same host-key and authentication rules: the agent and the keys answer
    /// by themselves, a password or a passphrase is asked again, never remembered). One attempt at a time.
    pub async fn ensure(&self) -> Result<(), ConnError> {
        if self.status().await == Status::Connected {
            return Ok(());
        }
        let _one = self.reconnecting.lock().await;
        if self.status().await == Status::Connected {
            return Ok(()); // another caller did it
        }
        if let Some(via) = &self.via {
            Box::pin(via.ensure()).await?;
        }
        let handle = establish(&self.config, &self.identity_defaults, &self.prompter, self.via.as_ref()).await?;
        *self.handle.write().await = handle;
        Ok(())
    }

    /// A session channel, after reconnecting if the link dropped.
    async fn session_channel(&self) -> Result<russh::Channel<client::Msg>, ConnError> {
        self.ensure().await?;
        self.handle.read().await.channel_open_session().await.map_err(other)
    }

    /// Runs `command` (a shell command line, already quoted by the caller) and collects its output.
    pub async fn exec(&self, command: &str) -> Result<ExecOutput, ConnError> {
        self.exec_with_stdin(command, None).await
    }

    /// `exec` feeding `stdin` (then closing it). Dropping the future closes the channel: the remote process ends.
    pub async fn exec_with_stdin(&self, command: &str, stdin: Option<Vec<u8>>) -> Result<ExecOutput, ConnError> {
        let mut channel = self.session_channel().await?;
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
        let channel = self.session_channel().await?;
        channel.exec(true, command).await.map_err(other)?;
        Ok(channel)
    }

    /// `command` with a PTY of `cols`×`rows` (a terminal).
    pub async fn open_exec_pty(&self, command: &str, cols: u16, rows: u16) -> Result<russh::Channel<russh::client::Msg>, ConnError> {
        let channel = self.session_channel().await?;
        channel.request_pty(true, "xterm-256color", u32::from(cols), u32::from(rows), 0, 0, &[]).await.map_err(other)?;
        channel.exec(true, command).await.map_err(other)?;
        Ok(channel)
    }

    /// A channel to `target` as the remote machine reaches it (`direct-tcpip`, or `direct-streamlocal` for a socket).
    pub async fn open_forward(&self, target: &crate::tunnel::Target, from_host: &str, from_port: u16) -> Result<russh::Channel<russh::client::Msg>, ConnError> {
        self.ensure().await?;
        self.open_forward_raw(target, from_host, from_port).await
    }

    /// `open_forward` without the reconnection (`establish` walks a chain whose hops it just connected).
    async fn open_forward_raw(&self, target: &crate::tunnel::Target, from_host: &str, from_port: u16) -> Result<russh::Channel<russh::client::Msg>, ConnError> {
        let handle = self.handle.read().await;
        match target {
            crate::tunnel::Target::Tcp(h, p) => handle.channel_open_direct_tcpip(h.clone(), u32::from(*p), from_host.to_string(), u32::from(from_port)).await,
            crate::tunnel::Target::Unix(path) => handle.channel_open_direct_streamlocal(path.clone()).await,
        }
        .map_err(other)
    }

    /// The SFTP subsystem of this connection.
    pub async fn sftp(&self) -> Result<russh_sftp::client::SftpSession, ConnError> {
        let channel = self.session_channel().await?;
        channel.request_subsystem(true, "sftp").await.map_err(other)?;
        russh_sftp::client::SftpSession::new(channel.into_stream()).await.map_err(other)
    }

    pub async fn close(&self) {
        let _ = self.handle.read().await.disconnect(russh::Disconnect::ByApplication, "", "en").await;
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
