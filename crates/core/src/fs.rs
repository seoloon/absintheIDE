//! File system access for the core. Everything goes through `Fs` so remote projects (Phase 5)
//! can plug in another implementation.

use std::io;
use std::path::Path;

use async_trait::async_trait;
use serde::Serialize;

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DirEntry {
    pub name: String,
    pub is_dir: bool,
    pub is_symlink: bool,
}

#[async_trait]
pub trait Fs: Send + Sync {
    async fn read(&self, p: &Path) -> io::Result<Vec<u8>>;
    /// Writes a temporary file next to `p`, then renames it over `p`: never a half-written file.
    async fn write_atomic(&self, p: &Path, data: &[u8]) -> io::Result<()>;
    async fn read_dir(&self, p: &Path) -> io::Result<Vec<DirEntry>>;
    /// Refuses to overwrite an existing target.
    async fn rename(&self, from: &Path, to: &Path) -> io::Result<()>;
    async fn remove_to_trash(&self, p: &Path) -> io::Result<()>;
    async fn create_dir(&self, p: &Path) -> io::Result<()>;
    /// Refuses if the file exists.
    async fn create_file(&self, p: &Path) -> io::Result<()>;
}

pub struct LocalFs;

fn exists_error(p: &Path) -> io::Error {
    io::Error::new(io::ErrorKind::AlreadyExists, format!("{} existe déjà", p.display()))
}

#[async_trait]
impl Fs for LocalFs {
    async fn read(&self, p: &Path) -> io::Result<Vec<u8>> {
        tokio::fs::read(p).await
    }

    async fn write_atomic(&self, p: &Path, data: &[u8]) -> io::Result<()> {
        let dir = p.parent().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "chemin sans dossier parent"))?;
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        let tmp = dir.join(format!(".{name}.absinthe-{nonce}.tmp"));
        let result = async {
            use tokio::io::AsyncWriteExt;
            let mut f = tokio::fs::File::create(&tmp).await?;
            f.write_all(data).await?;
            f.sync_all().await?; // on disk before it replaces the original
            drop(f);
            tokio::fs::rename(&tmp, p).await
        }
        .await;
        if result.is_err() {
            let _ = tokio::fs::remove_file(&tmp).await;
        }
        result
    }

    async fn read_dir(&self, p: &Path) -> io::Result<Vec<DirEntry>> {
        let mut rd = tokio::fs::read_dir(p).await?;
        let mut out = Vec::new();
        while let Some(e) = rd.next_entry().await? {
            let ft = e.file_type().await?;
            let is_dir = if ft.is_symlink() {
                tokio::fs::metadata(e.path()).await.map(|m| m.is_dir()).unwrap_or(false)
            } else {
                ft.is_dir()
            };
            out.push(DirEntry { name: e.file_name().to_string_lossy().into_owned(), is_dir, is_symlink: ft.is_symlink() });
        }
        Ok(out)
    }

    async fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        // shortcut: check-then-rename is not atomic; acceptable for user-initiated renames.
        if tokio::fs::symlink_metadata(to).await.is_ok() {
            return Err(exists_error(to));
        }
        tokio::fs::rename(from, to).await
    }

    async fn remove_to_trash(&self, p: &Path) -> io::Result<()> {
        let p = p.to_path_buf();
        tokio::task::spawn_blocking(move || trash::delete(&p).map_err(io::Error::other)).await.map_err(io::Error::other)?
    }

    async fn create_dir(&self, p: &Path) -> io::Result<()> {
        tokio::fs::create_dir(p).await
    }

    async fn create_file(&self, p: &Path) -> io::Result<()> {
        tokio::fs::OpenOptions::new().write(true).create_new(true).open(p).await.map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn write_atomic_replaces_whole_file() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.txt");
        std::fs::write(&p, "old content").unwrap();
        LocalFs.write_atomic(&p, b"new").await.unwrap();
        assert_eq!(LocalFs.read(&p).await.unwrap(), b"new");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1, "no temp file left behind");
    }

    #[tokio::test]
    async fn rename_refuses_to_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a"), dir.path().join("b"));
        std::fs::write(&a, "a").unwrap();
        std::fs::write(&b, "b").unwrap();
        let err = LocalFs.rename(&a, &b).await.unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read(&b).unwrap(), b"b");
    }

    #[tokio::test]
    async fn create_file_refuses_existing() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("x");
        LocalFs.create_file(&p).await.unwrap();
        assert_eq!(LocalFs.create_file(&p).await.unwrap_err().kind(), io::ErrorKind::AlreadyExists);
    }

    #[tokio::test]
    async fn read_dir_reports_dirs_and_files() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("sub")).unwrap();
        std::fs::write(dir.path().join("f.txt"), "").unwrap();
        let mut v = LocalFs.read_dir(dir.path()).await.unwrap();
        v.sort_by(|a, b| a.name.cmp(&b.name));
        assert_eq!(v.iter().map(|e| (e.name.as_str(), e.is_dir)).collect::<Vec<_>>(), [("f.txt", false), ("sub", true)]);
    }
}
