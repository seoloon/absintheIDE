//! A plugin's programs running in the background: their output goes to its `Inbox` as it comes, they end with it.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::inbox::{Inbox, Source};

/// Running at once, at most.
pub(crate) const PROGRAMS: usize = 16;
/// Writes to a program's input waiting for it to read, at most: beyond, `write` is refused rather than blocking.
const INPUT: usize = 16;
/// One write, at most (so `INPUT` of them hold 16 MiB at most).
const WRITE: usize = 1 << 20;

struct Running {
    child: Arc<Mutex<Child>>,
    /// To its writer thread; dropped: its input is closed.
    stdin: Option<SyncSender<Vec<u8>>>,
    ended: Arc<AtomicBool>,
    // Windows: the programs it starts end with it.
    #[cfg(windows)]
    _job: Option<absinthe_core::process::KillOnClose>,
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.lock().unwrap().kill();
    }
}

/// A thread that hands what it is given to `put`, in order: whoever does not read blocks it, not the plugin. Ends at the
/// first error or once the sender is dropped.
pub(crate) fn writer(mut put: impl FnMut(&[u8]) -> std::io::Result<()> + Send + 'static) -> SyncSender<Vec<u8>> {
    let (send, receive) = std::sync::mpsc::sync_channel::<Vec<u8>>(INPUT);
    std::thread::spawn(move || {
        for data in receive {
            if put(&data).is_err() {
                return;
            }
        }
    });
    send
}

/// Gives `data` to a `writer`: `WRITE` at most, refused with `full` when `INPUT` writes already wait.
pub(crate) fn queue(to: &SyncSender<Vec<u8>>, data: &[u8], full: &str) -> std::io::Result<()> {
    if data.len() > WRITE {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, absinthe_i18n::tr!("rs.plugins.host.write_too_large").to_string()));
    }
    match to.try_send(data.to_vec()) {
        Ok(()) => Ok(()),
        Err(TrySendError::Full(_)) => Err(std::io::Error::new(std::io::ErrorKind::WouldBlock, full.to_string())),
        Err(TrySendError::Disconnected(_)) => Err(std::io::ErrorKind::BrokenPipe.into()),
    }
}

#[derive(Default)]
pub(crate) struct Programs {
    next: u32,
    running: HashMap<u32, Running>,
}

impl Programs {
    /// Starts `command` (its pipes are set here); `None` when `PROGRAMS` already run.
    pub(crate) fn spawn(&mut self, mut command: Command, inbox: &Inbox) -> Option<std::io::Result<u32>> {
        self.running.retain(|_, r| !r.ended.load(Ordering::Relaxed));
        if self.running.len() >= PROGRAMS {
            return None;
        }
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000); // CREATE_NO_WINDOW
        let mut child = match command.spawn() {
            Ok(c) => c,
            Err(e) => return Some(Err(e)),
        };
        #[cfg(windows)]
        let job = {
            use std::os::windows::io::AsRawHandle;
            absinthe_core::process::KillOnClose::holding(child.as_raw_handle())
        };
        self.next += 1;
        let id = self.next;
        let read = |r: Option<Box<dyn Read + Send>>, stderr: bool| {
            let inbox = inbox.clone();
            std::thread::spawn(move || {
                let Some(mut r) = r else { return };
                let mut buf = vec![0; 64 << 10];
                while let Ok(n @ 1..) = r.read(&mut buf) {
                    inbox.output(id, stderr, buf[..n].to_vec());
                    inbox.wait_room(Source::Program(id));
                }
            })
        };
        let readers = [read(child.stdout.take().map(|s| Box::new(s) as _), false), read(child.stderr.take().map(|s| Box::new(s) as _), true)];
        // Written on its own thread: a program that does not read cannot block the plugin.
        let stdin = child.stdin.take().map(|mut input| writer(move |data| input.write_all(data).and_then(|_| input.flush())));
        let child = Arc::new(Mutex::new(child));
        let ended = Arc::new(AtomicBool::new(false));
        let (waited, done, inbox) = (child.clone(), ended.clone(), inbox.clone());
        // Its exit comes after all its output.
        std::thread::spawn(move || {
            for r in readers {
                let _ = r.join();
            }
            let code = loop {
                match waited.lock().unwrap().try_wait() {
                    Ok(Some(status)) => break status.code(),
                    Ok(None) => {}
                    Err(_) => break None,
                }
                std::thread::sleep(Duration::from_millis(20));
            };
            done.store(true, Ordering::Relaxed);
            inbox.exit(id, code);
        });
        #[cfg(windows)]
        self.running.insert(id, Running { child, stdin, ended, _job: job });
        #[cfg(not(windows))]
        self.running.insert(id, Running { child, stdin, ended });
        Some(Ok(id))
    }

    /// Empty `data` closes its input. `None`: no such program.
    pub(crate) fn write(&mut self, id: u32, data: &[u8]) -> Option<std::io::Result<()>> {
        let running = self.running.get_mut(&id)?;
        if data.is_empty() {
            running.stdin = None;
            return Some(Ok(()));
        }
        let Some(stdin) = &running.stdin else { return Some(Err(std::io::ErrorKind::BrokenPipe.into())) };
        Some(queue(stdin, data, absinthe_i18n::tr!("rs.plugins.host.input_full")))
    }

    /// Ends it; its exit reaches the plugin. `false`: no such program.
    pub(crate) fn kill(&mut self, id: u32) -> bool {
        self.running.remove(&id).is_some()
    }
}
