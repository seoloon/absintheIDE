//! Where a project lives (conception phase 5 §4): this machine or an SSH host. A project carries its `ProjectHost`
//! (files, processes); what touches the project's files or starts one of its processes goes through it, so the same
//! code serves a local folder and a remote one.
use absinthe_i18n::tr;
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
            return Err(tr!("rs.core.host.unreadable_ssh_host_in", s = s));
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
        return Err(tr!("rs.core.host.remote_path_refused_contains_a", path = path));
    }
    if !path.starts_with('/') {
        return Err(tr!("rs.core.host.remote_path_refused_is_not", path = path));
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
        return Err(tr!("rs.core.host.relative_path_expected_got", rel = rel));
    }
    let joined = normalize(&format!("{}/{rel}", base.trim_end_matches('/')))?;
    let base = normalize(base)?;
    if joined == base || joined.starts_with(&format!("{}/", base.trim_end_matches('/'))) {
        Ok(joined)
    } else {
        Err(tr!("rs.core.host.leaves_the_project", rel = rel))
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
    /// Its id on this machine, when it runs here (its memory is measured).
    pub pid: Option<u32>,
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
        let missing = || io::Error::other(tr!("rs.pipe_missing"));
        let pid = child.id();
        Ok(Process {
            pid,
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

/// The marker folder under which a remote project's files live in the core's `Path`s: `/@ssh/<host>/srv/x/a.rs`
/// (`\@ssh\<host>\srv\x\a.rs` on Windows). Every `Path` operation (join, parent, strip_prefix, file_name) then works as
/// for a local path, with the OS's own separator; only the host boundary (`RoutingFs`) converts to the POSIX string.
const MARKER: &str = "@ssh";

/// The core's path for `posix` (absolute, `/`-separated) on SSH host `host`.
pub fn virtual_path(host: &str, posix: &str) -> Result<std::path::PathBuf, String> {
    let posix = normalize(posix)?;
    let mut p = std::path::PathBuf::from(std::path::MAIN_SEPARATOR_STR);
    p.push(MARKER);
    p.push(host);
    for part in posix.split('/').filter(|s| !s.is_empty()) {
        p.push(part);
    }
    Ok(p)
}

/// `(host, POSIX path)` of a path made by `virtual_path`; `None` for a local path.
pub fn split_virtual(p: &Path) -> Option<(String, String)> {
    use std::path::Component;
    let mut it = p.components();
    if !matches!(it.next()?, Component::RootDir) {
        return None;
    }
    let (Component::Normal(m), Component::Normal(h)) = (it.next()?, it.next()?) else { return None };
    if m != MARKER {
        return None;
    }
    let rest: Vec<String> = it.filter_map(|c| match c { Component::Normal(n) => Some(n.to_string_lossy().into_owned()), _ => None }).collect();
    Some((h.to_string_lossy().into_owned(), format!("/{}", rest.join("/"))))
}

impl ProjectUri {
    /// The core's path of this project's folder (`D:\x` as it is for a local one).
    pub fn to_path(&self) -> Result<std::path::PathBuf, String> {
        match &self.host {
            HostId::Local => Ok(std::path::PathBuf::from(&self.path)),
            HostId::Ssh(h) => virtual_path(h, &self.path),
        }
    }

    /// The address of a core path (`ssh://host/…` for a remote one).
    pub fn from_path(p: &Path) -> Self {
        match split_virtual(p) {
            Some((h, path)) => Self { host: HostId::Ssh(h), path },
            None => Self { host: HostId::Local, path: p.to_string_lossy().into_owned() },
        }
    }
}

/// The hosts projects live on: this machine and the SSH hosts connected so far.
pub struct Hosts {
    local: Arc<ProjectHost>,
    remotes: std::sync::RwLock<std::collections::HashMap<String, Arc<ProjectHost>>>,
}

impl Hosts {
    pub fn new() -> Arc<Self> {
        Arc::new(Self { local: ProjectHost::local(), remotes: Default::default() })
    }

    pub fn register(&self, alias: &str, host: Arc<ProjectHost>) {
        self.remotes.write().unwrap().insert(alias.to_string(), host);
    }

    pub fn remove(&self, alias: &str) {
        self.remotes.write().unwrap().remove(alias);
    }

    pub fn remote(&self, alias: &str) -> Option<Arc<ProjectHost>> {
        self.remotes.read().unwrap().get(alias).cloned()
    }

    /// The host `path` belongs to; `Err` for an SSH host that is not connected (never a silent fall back to the local disk).
    pub fn of(&self, path: &Path) -> io::Result<(Arc<ProjectHost>, std::path::PathBuf)> {
        match split_virtual(path) {
            None => Ok((self.local.clone(), path.to_path_buf())),
            Some((h, posix)) => {
                let host = self.remote(&h).ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, tr!("rs.core.host.the_host_is_not_connected", h = h)))?;
                Ok((host, std::path::PathBuf::from(posix)))
            }
        }
    }
}

/// `Fs` that sends each path to its host: the project's files wherever they are, with no caller changed. A remote host
/// receives the POSIX form (`/srv/x/a.rs`) of the path.
pub struct RoutingFs(pub Arc<Hosts>);

#[async_trait]
impl Fs for RoutingFs {
    async fn read(&self, p: &Path) -> io::Result<Vec<u8>> {
        let (h, p) = self.0.of(p)?;
        h.fs.read(&p).await
    }
    async fn write_atomic(&self, p: &Path, data: &[u8]) -> io::Result<()> {
        let (h, p) = self.0.of(p)?;
        h.fs.write_atomic(&p, data).await
    }
    async fn read_dir(&self, p: &Path) -> io::Result<Vec<crate::fs::DirEntry>> {
        let (h, p) = self.0.of(p)?;
        h.fs.read_dir(&p).await
    }
    async fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        let ((h, f), (h2, t)) = (self.0.of(from)?, self.0.of(to)?);
        if !Arc::ptr_eq(&h, &h2) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, tr!("rs.core.host.a_rename_cannot_cross_two")));
        }
        h.fs.rename(&f, &t).await
    }
    async fn remove_to_trash(&self, p: &Path) -> io::Result<()> {
        let (h, p) = self.0.of(p)?;
        h.fs.remove_to_trash(&p).await
    }
    async fn create_dir(&self, p: &Path) -> io::Result<()> {
        let (h, p) = self.0.of(p)?;
        h.fs.create_dir(&p).await
    }
    async fn create_file(&self, p: &Path) -> io::Result<()> {
        let (h, p) = self.0.of(p)?;
        h.fs.create_file(&p).await
    }
}

/// `Exec` that starts the program on the machine of the folder it runs in.
pub struct RoutingExec(pub Arc<Hosts>);

#[async_trait]
impl Exec for RoutingExec {
    async fn spawn(&self, program: &str, args: &[String], cwd: &Path, env: &[(String, String)]) -> io::Result<Process> {
        let (h, cwd) = self.0.of(cwd)?;
        h.exec.spawn(program, args, &cwd, env).await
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

    /// A remote host made of an in-memory map, to see what a path reaches.
    struct MemFs(std::sync::Mutex<std::collections::HashMap<String, Vec<u8>>>);

    #[async_trait]
    impl Fs for MemFs {
        async fn read(&self, p: &Path) -> io::Result<Vec<u8>> {
            self.0.lock().unwrap().get(p.to_str().unwrap()).cloned().ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))
        }
        async fn write_atomic(&self, p: &Path, d: &[u8]) -> io::Result<()> {
            self.0.lock().unwrap().insert(p.to_str().unwrap().to_string(), d.to_vec());
            Ok(())
        }
        async fn read_dir(&self, _: &Path) -> io::Result<Vec<crate::fs::DirEntry>> { Ok(vec![]) }
        async fn rename(&self, _: &Path, _: &Path) -> io::Result<()> { Ok(()) }
        async fn remove_to_trash(&self, _: &Path) -> io::Result<()> { Ok(()) }
        async fn create_dir(&self, _: &Path) -> io::Result<()> { Ok(()) }
        async fn create_file(&self, _: &Path) -> io::Result<()> { Ok(()) }
    }

    #[test]
    fn virtual_paths_roundtrip_and_behave_like_paths() {
        let root = virtual_path("vps", "/srv/a b").unwrap();
        assert_eq!(split_virtual(&root), Some(("vps".into(), "/srv/a b".into())));
        let file = root.join("src").join("main.rs");
        assert_eq!(split_virtual(&file), Some(("vps".into(), "/srv/a b/src/main.rs".into())));
        assert_eq!(file.strip_prefix(&root).unwrap(), Path::new("src").join("main.rs"));
        assert_eq!(file.parent().unwrap().parent().unwrap(), root);
        let uri = ProjectUri::parse("ssh://vps/srv/a b").unwrap();
        assert_eq!(ProjectUri::from_path(&uri.to_path().unwrap()), uri);
        assert_eq!(split_virtual(Path::new("C:\\x\\y")), None);
    }

    #[tokio::test]
    async fn workspace_uses_its_host_fs() {
        let hosts = Hosts::new();
        let mem = Arc::new(MemFs(Default::default()));
        hosts.register("vps", Arc::new(ProjectHost { id: HostId::Ssh("vps".into()), fs: mem.clone(), exec: Arc::new(LocalExec) }));
        let fs = RoutingFs(hosts.clone());
        let file = virtual_path("vps", "/srv/x").unwrap().join("a.txt");
        fs.write_atomic(&file, b"remote").await.unwrap();
        assert_eq!(mem.0.lock().unwrap().get("/srv/x/a.txt").map(Vec::as_slice), Some(&b"remote"[..]), "the host got the POSIX path");
        assert_eq!(fs.read(&file).await.unwrap(), b"remote");
        // Never the local disk, never silently: an unknown host is an error.
        let other = virtual_path("nope", "/srv/x").unwrap().join("a.txt");
        assert_eq!(fs.read(&other).await.unwrap_err().kind(), io::ErrorKind::NotConnected);
        // A local file still goes to the local disk.
        let d = std::env::temp_dir().join(format!("absinthe-route-{}", std::process::id()));
        fs.write_atomic(&d, b"local").await.unwrap();
        assert_eq!(std::fs::read(&d).unwrap(), b"local");
        let _ = std::fs::remove_file(&d);
    }
}
