//! One running IDE per data folder: a second launch (« Ouvrir avec Absinthe », the shortcut) hands its path to the first
//! one and ends. Two would overwrite each other's settings and layouts, and an update closes every one of them.
//!
//! `<data>/instance.lock` is held by the running one, which answers on a pipe whose random name it writes in
//! `<data>/instance`. Both are in the user's own folder: another account of the computer can neither learn the name
//! before the pipe exists nor, as the lock is checked first, be answered by a pipe left for a dead IDE.
// shortcut: Windows only. macOS runs an app bundle once by itself; the paths it sends (Apple events) come with its package.
#![cfg_attr(not(windows), allow(dead_code))]
use std::path::{Path, PathBuf};

use gpui_kit::App;

use crate::shell::Shell;

#[cfg(windows)]
pub use pipe::{claim, release};

#[cfg(not(windows))]
pub fn claim(_: &Path, _: Option<&Path>) -> bool {
    true
}

#[cfg(not(windows))]
pub fn release() {}

#[cfg(not(windows))]
pub fn listen(_: &std::sync::Arc<Shell>, _: &mut App) {}

/// Answers the next launches: what they ask opens here.
#[cfg(windows)]
pub fn listen(shell: &std::sync::Arc<Shell>, cx: &mut App) {
    use futures::StreamExt as _;
    let Some(mine) = pipe::MINE.lock().unwrap().as_ref().map(|m| m.leaving.clone()) else { return };
    let (tx, mut rx) = futures::channel::mpsc::unbounded();
    let data = shell.store.data_dir().to_path_buf();
    drop(shell.spawn(async move {
        if let Err(e) = pipe::listen(&data, &mine, move |p| drop(tx.unbounded_send(p))).await {
            tracing::warn!("instance unique : {e}");
        }
    }));
    let shell = shell.clone();
    cx.spawn(async move |cx| {
        while let Some(path) = rx.next().await {
            cx.update(|cx| crate::windows::open_asked(&shell, path, cx));
        }
    })
    .detach();
}

#[cfg(windows)]
mod pipe {
    use super::*;
    use std::fs::{File, TryLockError};
    use std::hash::{BuildHasher as _, Hasher as _};
    use std::io::{self, Read as _, Write as _};
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
    use tokio_util::sync::CancellationToken;

    const NAME: &str = "instance";

    /// This process is the running IDE of its data folder, while the lock is held.
    pub struct Mine {
        _lock: File,
        pub leaving: CancellationToken,
    }

    pub static MINE: Mutex<Option<Mine>> = Mutex::new(None);

    /// Whether this launch goes on: `false` once `path` is given to the IDE already running on `data`.
    pub fn claim(data: &Path, path: Option<&Path>) -> bool {
        match try_claim(data, path) {
            Ok(mine) => {
                let goes_on = mine.is_some();
                *MINE.lock().unwrap() = mine;
                goes_on
            }
            // Better two than none: a folder that cannot be written, or an IDE that no longer answers.
            Err(_) => true,
        }
    }

    /// `Ok(None)`: given to the running one.
    pub fn try_claim(data: &Path, path: Option<&Path>) -> io::Result<Option<Mine>> {
        std::fs::create_dir_all(data)?;
        let lock = File::options().create(true).truncate(false).write(true).open(data.join("instance.lock"))?;
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            match lock.try_lock() {
                Ok(()) => {
                    // The name of a pipe that died with its IDE: anyone could have taken it since.
                    let _ = std::fs::remove_file(data.join(NAME));
                    return Ok(Some(Mine { _lock: lock, leaving: CancellationToken::new() }));
                }
                Err(TryLockError::Error(e)) => return Err(e),
                // Running; or still starting, or just ending: asked again until it answers or lets go.
                Err(TryLockError::WouldBlock) if hand_over(data, path) => return Ok(None),
                Err(TryLockError::WouldBlock) if Instant::now() > until => return Err(io::ErrorKind::TimedOut.into()),
                Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(50)),
            }
        }
    }

    /// Stops answering and lets go: the IDE started next is on its own.
    pub fn release() {
        if let Some(mine) = MINE.lock().unwrap().take() {
            mine.leaving.cancel();
        }
    }

    /// `false` when the running IDE does not confirm in time (starting, frozen or ending).
    fn hand_over(data: &Path, path: Option<&Path>) -> bool {
        let Ok(name) = std::fs::read_to_string(data.join(NAME)) else { return false };
        let text = path.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        let (tx, rx) = std::sync::mpsc::channel();
        // Its own thread: reading a pipe cannot be given a delay.
        std::thread::spawn(move || tx.send(give(&name, &text).is_ok()));
        rx.recv_timeout(Duration::from_secs(3)).unwrap_or(false)
    }

    fn give(name: &str, text: &str) -> io::Result<()> {
        use std::os::windows::fs::OpenOptionsExt as _;
        use windows_sys::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY};
        // 0x0001_0000: SECURITY_IDENTIFICATION, whoever holds the pipe cannot act as the user.
        let mut pipe = std::fs::OpenOptions::new().read(true).write(true).security_qos_flags(0x0001_0000).open(name)?;
        // SAFETY: plain call. Windows only lets the process the user just started pass the foreground on.
        unsafe { AllowSetForegroundWindow(ASFW_ANY) };
        pipe.write_all(&(text.len() as u32).to_le_bytes())?;
        pipe.write_all(text.as_bytes())?;
        pipe.read_exact(&mut [0])
    }

    /// Sends each path handed over (`None`: just show a window) to `asked`, until `leaving`.
    pub async fn listen(data: &Path, leaving: &CancellationToken, asked: impl Fn(Option<PathBuf>)) -> io::Result<()> {
        // Two SipHashes keyed by the system's randomness.
        let random = || std::hash::RandomState::new().build_hasher().finish();
        let name = format!(r"\\.\pipe\absinthe-ide-{:016x}{:016x}", random(), random());
        let server = |first: bool| ServerOptions::new().first_pipe_instance(first).create(&name);
        let mut pipe = server(true)?;
        std::fs::write(data.join(NAME), &name)?;
        loop {
            tokio::select! {
                () = leaving.cancelled() => return Ok(()),
                r = pipe.connect() => r?,
            }
            // The next launch can already connect while this one is read.
            let mut client = std::mem::replace(&mut pipe, server(false)?);
            // A client that writes nothing holds nothing up.
            if let Ok(Ok(text)) = tokio::time::timeout(Duration::from_secs(2), receive(&mut client)).await {
                asked(Some(text).filter(|t| !t.is_empty()).map(PathBuf::from));
            }
        }
    }

    /// One launch's path, confirmed once read.
    async fn receive(client: &mut NamedPipeServer) -> io::Result<String> {
        let len = client.read_u32_le().await?;
        if len > 64 * 1024 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut text = vec![0; len as usize];
        client.read_exact(&mut text).await?;
        client.write_all(&[1]).await?;
        // Until the other side has read it and closed.
        let _ = client.read(&mut [0]).await;
        Ok(String::from_utf8_lossy(&text).into_owned())
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::pipe::{listen, try_claim};
    use std::path::{Path, PathBuf};

    #[tokio::test(flavor = "multi_thread")]
    async fn a_second_launch_gives_its_path_to_the_first() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().to_path_buf();
        // Left by an IDE that crashed: never asked, the lock is free.
        std::fs::write(data.join("instance"), r"\\.\pipe\someone-else").unwrap();
        let mine = try_claim(&data, None).unwrap().expect("the first runs");
        assert!(!data.join("instance").exists());
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let (d, leaving) = (data.clone(), mine.leaving.clone());
        let first = tokio::spawn(async move { listen(&d, &leaving, move |p| drop(tx.send(p))).await });
        // At once: the first may not answer yet.
        let launch = |path: Option<&'static str>| {
            let d = data.clone();
            tokio::task::spawn_blocking(move || try_claim(&d, path.map(Path::new)).unwrap().is_none())
        };
        assert!(launch(Some("D:/été/a.rs")).await.unwrap() && launch(None).await.unwrap());
        assert_eq!(rx.recv().await.unwrap(), Some(PathBuf::from("D:/été/a.rs")));
        assert_eq!(rx.recv().await.unwrap(), None);
        mine.leaving.cancel();
        drop(mine);
        assert!(!launch(None).await.unwrap(), "released: the next one runs");
        first.await.unwrap().unwrap();
    }
}
