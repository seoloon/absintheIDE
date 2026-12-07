//! A remote machine's files over SFTP, as the core's `Fs`. Paths are POSIX strings (a `\` is refused: on the remote side it
//! is a file-name character, never a separator); saving writes a neighbouring temporary file then renames it over the
//! target (`posix-rename@openssh.com` when the server has it), so a dropped connection never leaves a half-written file.
use absinthe_i18n::tr;
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use absinthe_core::fs::{DirEntry, Fs};
use async_trait::async_trait;
use russh_sftp::client::SftpSession;
use russh_sftp::client::error::Error as SftpError;
use russh_sftp::protocol::{OpenFlags, StatusCode};
use tokio::io::AsyncWriteExt;
use tokio::sync::Mutex;

use crate::connection::Connection;

pub struct RemoteFs {
    conn: Arc<Connection>,
    sftp: Mutex<Option<Arc<SftpSession>>>,
}

fn io_err(e: SftpError) -> io::Error {
    match &e {
        SftpError::Status(s) => {
            let kind = match s.status_code {
                StatusCode::NoSuchFile => io::ErrorKind::NotFound,
                StatusCode::PermissionDenied => io::ErrorKind::PermissionDenied,
                _ => io::ErrorKind::Other,
            };
            io::Error::new(kind, e.to_string())
        }
        SftpError::Timeout => io::Error::new(io::ErrorKind::TimedOut, e.to_string()),
        _ => io::Error::other(e.to_string()),
    }
}

/// The remote form of a path: the string as it is, never a Windows rewrite.
fn remote(p: &Path) -> io::Result<String> {
    let s = p.to_str().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, tr!("rs.remote.fs.unreadable_remote_path")))?;
    if s.contains('\\') {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, tr!("rs.remote.fs.remote_path_refused_contains_a", s = s)));
    }
    Ok(s.to_string())
}

fn temp_name(path: &str) -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let (dir, name) = path.rsplit_once('/').unwrap_or((".", path));
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    format!("{dir}/.{name}.absinthe-{nonce}-{}.tmp", COUNTER.fetch_add(1, Ordering::Relaxed))
}

impl RemoteFs {
    pub fn new(conn: Arc<Connection>) -> Self {
        Self { conn, sftp: Mutex::new(None) }
    }

    /// The SFTP session, opened on first use and again after the connection dropped.
    async fn session(&self) -> io::Result<Arc<SftpSession>> {
        let mut slot = self.sftp.lock().await;
        if let Some(s) = slot.as_ref() {
            return Ok(s.clone());
        }
        let s = Arc::new(self.conn.sftp().await.map_err(|e| io::Error::new(io::ErrorKind::NotConnected, e.to_string()))?);
        *slot = Some(s.clone());
        Ok(s)
    }

    /// Forget the session after a transport failure so the next call opens a new one.
    async fn reset_on_transport_error<T>(&self, r: io::Result<T>) -> io::Result<T> {
        if r.as_ref().is_err_and(|e| matches!(e.kind(), io::ErrorKind::TimedOut | io::ErrorKind::NotConnected | io::ErrorKind::BrokenPipe)) {
            *self.sftp.lock().await = None;
        }
        r
    }
}

#[async_trait]
impl Fs for RemoteFs {
    async fn read(&self, p: &Path) -> io::Result<Vec<u8>> {
        let (s, path) = (self.session().await?, remote(p)?);
        self.reset_on_transport_error(s.read(path).await.map_err(io_err)).await
    }

    async fn write_atomic(&self, p: &Path, data: &[u8]) -> io::Result<()> {
        let (s, path) = (self.session().await?, remote(p)?);
        // A link is written through: replacing it would turn it into a regular file.
        let path = if s.symlink_metadata(path.clone()).await.is_ok_and(|m| m.file_type().is_symlink()) { s.canonicalize(path).await.map_err(io_err)? } else { path };
        let tmp = temp_name(&path);
        let result = async {
            let mut f = s.create(tmp.clone()).await.map_err(io_err)?;
            f.write_all(data).await?;
            f.sync_all().await.ok(); // not every server has fsync@openssh.com
            f.close().await?;
            // The mode bits stay (an executable script stays one).
            if let Ok(old) = s.metadata(path.clone()).await
                && let Some(mode) = old.permissions
            {
                let mut attrs = russh_sftp::protocol::FileAttributes::empty();
                attrs.permissions = Some(mode & 0o7777);
                s.set_metadata(tmp.clone(), attrs).await.ok();
            }
            if !s.posix_rename(tmp.clone(), path.clone()).await.unwrap_or(false) {
                // shortcut: without posix-rename the target is removed first (a window with no file); add the
                // backup/rename/remove sequence if such a server must be supported.
                s.remove_file(path.clone()).await.ok();
                s.rename(tmp.clone(), path.clone()).await.map_err(io_err)?;
            }
            Ok::<(), io::Error>(())
        }
        .await;
        if result.is_err() {
            let _ = s.remove_file(tmp).await;
        }
        self.reset_on_transport_error(result).await
    }

    async fn read_dir(&self, p: &Path) -> io::Result<Vec<DirEntry>> {
        let (s, path) = (self.session().await?, remote(p)?);
        let entries = self.reset_on_transport_error(s.read_dir(path).await.map_err(io_err)).await?;
        let mut out = Vec::new();
        for e in entries {
            let ft = e.file_type();
            let is_symlink = ft.is_symlink();
            let is_dir = if is_symlink { s.metadata(e.path()).await.is_ok_and(|m| m.file_type().is_dir()) } else { ft.is_dir() };
            out.push(DirEntry { name: e.file_name(), is_dir, is_symlink });
        }
        Ok(out)
    }

    async fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        let (s, from, to) = (self.session().await?, remote(from)?, remote(to)?);
        // shortcut: check then rename is not atomic; acceptable for a user's rename (same as the local one).
        if s.symlink_metadata(to.clone()).await.is_ok() {
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, tr!("rs.remote.fs.already_exists", to = to)));
        }
        s.rename(from, to).await.map_err(io_err)
    }

    async fn remove_to_trash(&self, _p: &Path) -> io::Result<()> {
        // No trash on a remote machine this client can rely on: the caller asks before a permanent deletion.
        Err(io::Error::new(io::ErrorKind::Unsupported, tr!("rs.remote.fs.no_trash_on_the_remote")))
    }

    async fn create_dir(&self, p: &Path) -> io::Result<()> {
        let (s, path) = (self.session().await?, remote(p)?);
        s.create_dir(path).await.map_err(io_err)
    }

    async fn create_file(&self, p: &Path) -> io::Result<()> {
        let (s, path) = (self.session().await?, remote(p)?);
        let f = s.open_with_flags(path, OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::EXCLUDE).await.map_err(io_err)?;
        f.close().await
    }
}
