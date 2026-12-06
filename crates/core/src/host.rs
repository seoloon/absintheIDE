//! Where a project lives (conception phase 5 §4): this machine or an SSH host. A project carries its `ProjectHost`
//! (files, processes); what touches the project's files or starts one of its processes goes through it, so the same
//! code serves a local folder and a remote one.
use std::io;
use std::path::Path;
use std::sync::Arc;

use async_trait::async_trait;
use tokio::io::{AsyncRead, AsyncWrite};

use crate::fs::{Fs, LocalFs};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum HostId {
    Local,
    /// The SSH profile (a name of `~/.ssh/config` or a saved profile).
    Ssh(String),
}

/// A project's address: `D:\x` / `/home/a/x` (this machine) or `ssh://vps/srv/x` (a remote one, POSIX path).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ProjectUri {
    pub host: HostId,
    /// Local: the folder as the OS writes it. Remote: absolute, `/`-separated.
    pub path: String,
}

impl ProjectUri {
    pub fn parse(s: &str) -> Result<Self, String> {
        let Some(rest) = s.strip_prefix("ssh://") else { return Ok(Self { host: HostId::Local, path: s.to_string() }) };
        let (host, path) = rest.split_once('/').map_or((rest, ""), |(h, p)| (h, p));
        if host.is_empty() || host.contains(['@', ':', ' ']) {
            return Err(format!("hôte SSH illisible dans « {s} »"));
        }
        let path = normalize(&format!("/{path}"))?;
        Ok(Self { host: HostId::Ssh(host.to_string()), path })
    }

    pub fn is_remote(&self) -> bool {
        matches!(self.host, HostId::Ssh(_))
    }
}

impl std::fmt::Display for ProjectUri {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.host {
            HostId::Local => f.write_str(&self.path),
            HostId::Ssh(h) => write!(f, "ssh://{h}{}", self.path),
        }
    }
}

/// A remote path: `\` is refused (it is a file name character there, never a separator), `.` and `..` resolved, `//`
/// collapsed; the result is absolute. Remote paths never go through the system's `Path::join`.
pub fn normalize(path: &str) -> Result<String, String> {
    if path.contains('\\') {
        return Err(format!("chemin distant refusé : « {path} » contient un antislash"));
    }
    if !path.starts_with('/') {
        return Err(format!("chemin distant refusé : « {path} » n'est pas absolu"));
    }
    let mut out: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                out.pop();
            }
            p => out.push(p),
        }
    }
    Ok(format!("/{}", out.join("/")))
}

/// `base` + `rel` (relative, POSIX): never leaves `base`.
pub fn join_posix(base: &str, rel: &str) -> Result<String, String> {
    if rel.starts_with('/') {
        return Err(format!("chemin relatif attendu, reçu « {rel} »"));
    }
    let joined = normalize(&format!("{}/{rel}", base.trim_end_matches('/')))?;
    let base = normalize(base)?;
    if joined == base || joined.starts_with(&format!("{}/", base.trim_end_matches('/'))) {
        Ok(joined)
    } else {
        Err(format!("« {rel} » sort du projet"))
    }
}

/// A started process: its pipes, and a guard whose drop ends it.
pub struct Process {
    pub stdin: Box<dyn AsyncWrite + Send + Unpin>,
    /// The process is considered gone when this stream ends.
    pub stdout: Box<dyn AsyncRead + Send + Unpin>,
    pub stderr: Box<dyn AsyncRead + Send + Unpin>,
    /// Dropping it kills the process.
    pub guard: Box<dyn Send>,
}

/// Starts a program of the project's machine (a language server, Git, a search, a task).
#[async_trait]
pub trait Exec: Send + Sync {
    /// Must be called within a tokio runtime.
    async fn spawn(&self, program: &str, args: &[String], cwd: &Path, env: &[(String, String)]) -> io::Result<Process>;
}

/// Local processes: no console window on Windows, ended with the IDE.
pub struct LocalExec;

#[async_trait]
impl Exec for LocalExec {
    async fn spawn(&self, program: &str, args: &[String], cwd: &Path, env: &[(String, String)]) -> io::Result<Process> {
        use std::process::Stdio;
        let mut cmd = crate::process::command(Path::new(program));
        cmd.args(args).envs(env.iter().map(|(k, v)| (k, v))).current_dir(cwd).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = cmd.spawn()?;
        let job = crate::process::hold(&child);
        let missing = || io::Error::other("tube absent");
        Ok(Process {
            stdin: Box::new(child.stdin.take().ok_or_else(missing)?),
            stdout: Box::new(child.stdout.take().ok_or_else(missing)?),
            stderr: Box::new(child.stderr.take().ok_or_else(missing)?),
            guard: Box::new((child, job)),
        })
    }
}

/// What a project runs on: its files and its processes.
pub struct ProjectHost {
    pub id: HostId,
    pub fs: Arc<dyn Fs>,
    pub exec: Arc<dyn Exec>,
}

impl ProjectHost {
    pub fn local() -> Arc<Self> {
        Arc::new(Self { id: HostId::Local, fs: Arc::new(LocalFs), exec: Arc::new(LocalExec) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_uri_roundtrip() {
        for s in ["D:\\DEV\\x", "/Users/a/x", "ssh://vps/srv/a b", "ssh://prod/"] {
            assert_eq!(ProjectUri::parse(s).unwrap().to_string(), s, "{s}");
        }
        let u = ProjectUri::parse("ssh://vps/srv/x/../y").unwrap();
        assert_eq!((u.host, u.path.as_str()), (HostId::Ssh("vps".into()), "/srv/y"));
        assert!(ProjectUri::parse("ssh:///srv").is_err() && ProjectUri::parse("ssh://u@h/x").is_err());
    }

    #[test]
    fn remote_paths_never_use_backslash() {
        assert!(normalize("/srv\\x").is_err());
        assert!(join_posix("/srv/x", "a\\b").is_err());
        assert_eq!(join_posix("/srv/x", "src/a.rs").unwrap(), "/srv/x/src/a.rs");
        assert!(join_posix("/srv/x", "../etc/passwd").is_err(), "never out of the project");
        assert!(join_posix("/srv/x", "/etc").is_err());
        assert_eq!(join_posix("/", "a").unwrap(), "/a");
    }

    #[test]
    fn same_path_on_two_hosts_is_two_projects() {
        let a = ProjectUri::parse("ssh://one/srv/x").unwrap();
        let b = ProjectUri::parse("ssh://two/srv/x").unwrap();
        let c = ProjectUri::parse("/srv/x").unwrap();
        assert!(a != b && a != c && b != c);
        let set: std::collections::HashSet<_> = [a, b, c].into_iter().collect();
        assert_eq!(set.len(), 3);
    }
}
