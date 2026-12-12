//! One running IDE per data folder: a second launch (« Ouvrir avec Absinthe », the shortcut) hands its path to the first
//! one and ends. Two would overwrite each other's settings and layouts, and an update closes every one of them.
// shortcut: Windows only. macOS runs an app bundle once by itself; the paths it sends (Apple events) come with its package.
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use gpui_kit::App;
use tokio_util::sync::CancellationToken;

use crate::shell::Shell;

/// Set once this IDE is about to end: the next one must not talk to it.
static LEAVING: LazyLock<CancellationToken> = LazyLock::new(CancellationToken::new);

/// Stops answering: the IDE started next is on its own.
pub fn release() {
    LEAVING.cancel();
}

#[cfg(windows)]
mod pipe {
    use super::*;
    use std::hash::{Hash, Hasher};
    use std::io::{self, Write as _};
    use std::time::Duration;

    use tokio::io::AsyncReadExt as _;
    use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};

    /// The pipe of the IDE running on `data` (the user's own folder: two users never share it).
    fn name(data: &Path) -> String {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        data.hash(&mut h);
        format!(r"\\.\pipe\absinthe-ide-{:016x}", h.finish())
    }

    /// `first`: fails when another IDE already answers.
    fn server(data: &Path, first: bool) -> io::Result<NamedPipeServer> {
        ServerOptions::new().first_pipe_instance(first).access_outbound(false).create(name(data))
    }

    /// Gives `path` to the IDE already running on `data`; `false` when there is none (or it does not answer).
    pub fn hand_over(data: &Path, path: Option<&Path>) -> bool {
        use std::os::windows::fs::OpenOptionsExt as _;
        // Busy with another launch: 2 s at most.
        for _ in 0..40 {
            // 0x0001_0000: SECURITY_IDENTIFICATION, whoever holds the pipe cannot act as the user.
            match std::fs::OpenOptions::new().write(true).security_qos_flags(0x0001_0000).open(name(data)) {
                Ok(mut pipe) => {
                    // SAFETY: plain call. Windows only lets the process the user just started pass the foreground on.
                    unsafe { windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(windows_sys::Win32::UI::WindowsAndMessaging::ASFW_ANY) };
                    return pipe.write_all(path.map(|p| p.to_string_lossy()).unwrap_or_default().as_bytes()).is_ok();
                }
                Err(e) if e.raw_os_error() == Some(windows_sys::Win32::Foundation::ERROR_PIPE_BUSY as i32) => std::thread::sleep(Duration::from_millis(50)),
                Err(_) => return false,
            }
        }
        false
    }

    /// Sends each path handed over (`None`: just show a window) to `asked`, until `release`. An error: another IDE answers.
    pub async fn listen(data: &Path, leaving: &CancellationToken, asked: impl Fn(Option<PathBuf>)) -> io::Result<()> {
        let mut pipe = server(data, true)?;
        loop {
            tokio::select! {
                () = leaving.cancelled() => return Ok(()),
                r = pipe.connect() => r?,
            }
            // The next launch can already connect while this one is read.
            let mut client = std::mem::replace(&mut pipe, server(data, false)?);
            let mut text = Vec::new();
            // A client that writes nothing, or too much, holds nothing up.
            let read = async {
                let mut part = [0; 4096];
                while let Ok(n @ 1..) = client.read(&mut part).await
                    && text.len() < 64 * 1024
                {
                    text.extend_from_slice(&part[..n]);
                }
            };
            if tokio::time::timeout(Duration::from_secs(2), read).await.is_ok() {
                asked(Some(String::from_utf8_lossy(&text).into_owned()).filter(|t| !t.is_empty()).map(PathBuf::from));
            }
        }
    }
}

#[cfg(windows)]
pub use pipe::hand_over;

#[cfg(not(windows))]
pub fn hand_over(_: &Path, _: Option<&Path>) -> bool {
    false
}

/// Answers the next launches: what they ask opens here. `path` is this launch's own, handed over when another IDE
/// started at the same moment and answers first.
#[cfg(windows)]
pub fn listen(shell: &std::sync::Arc<Shell>, path: Option<PathBuf>, cx: &mut App) {
    use futures::StreamExt as _;
    let (tx, mut rx) = futures::channel::mpsc::unbounded();
    let data = shell.store.data_dir().to_path_buf();
    let listening = shell.spawn(async move {
        let listened = pipe::listen(&data, &LEAVING, move |p| drop(tx.unbounded_send(p))).await;
        listened.is_err_and(|e| {
            tracing::warn!("instance unique : {e}");
            e.kind() == std::io::ErrorKind::PermissionDenied && hand_over(&data, path.as_deref())
        })
    });
    cx.spawn(async move |cx| {
        if listening.await == Some(true) {
            cx.update(|cx| cx.quit());
        }
    })
    .detach();
    let shell = shell.clone();
    cx.spawn(async move |cx| {
        while let Some(path) = rx.next().await {
            cx.update(|cx| crate::windows::open_asked(&shell, path, cx));
        }
    })
    .detach();
}

#[cfg(not(windows))]
pub fn listen(_: &std::sync::Arc<Shell>, _: Option<PathBuf>, _: &mut App) {}

#[cfg(all(test, windows))]
mod tests {
    use super::pipe::{hand_over, listen};
    use std::path::{Path, PathBuf};
    use std::time::Duration;
    use tokio_util::sync::CancellationToken;

    #[tokio::test(flavor = "multi_thread")]
    async fn a_second_launch_gives_its_path_to_the_first() {
        let dir = tempfile::tempdir().unwrap();
        let (data, leaving) = (dir.path().to_path_buf(), CancellationToken::new());
        assert!(!hand_over(&data, None), "nobody answers yet");
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let (d, l) = (data.clone(), leaving.clone());
        let first = tokio::spawn(async move { listen(&d, &l, move |p| drop(tx.send(p))).await });
        let wait = || tokio::time::sleep(Duration::from_millis(100));
        wait().await;
        assert!(listen(&data, &leaving, |_| ()).await.is_err(), "only one answers");
        let d = data.clone();
        assert!(tokio::task::spawn_blocking(move || hand_over(&d, Some(Path::new("D:/été/a.rs"))) && hand_over(&d, None)).await.unwrap());
        assert_eq!(rx.recv().await.unwrap(), Some(PathBuf::from("D:/été/a.rs")));
        assert_eq!(rx.recv().await.unwrap(), None);
        leaving.cancel();
        first.await.unwrap().unwrap();
        assert!(!hand_over(&data, None), "released");
    }
}
