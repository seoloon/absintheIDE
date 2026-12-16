//! A plugin's programs running in the background: their output goes to its `Inbox` as it comes, they end with it.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::inbox::Inbox;

/// Running at once, at most.
pub(crate) const PROGRAMS: usize = 16;

struct Running {
    child: Arc<Mutex<Child>>,
    stdin: Option<ChildStdin>,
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
                    inbox.wait_room(id);
                }
            })
        };
        let readers = [read(child.stdout.take().map(|s| Box::new(s) as _), false), read(child.stderr.take().map(|s| Box::new(s) as _), true)];
        let stdin = child.stdin.take();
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
        // shortcut: a program that never reads its input blocks the plugin here, once its pipe is full.
        Some(running.stdin.as_mut().map_or(Ok(()), |s| s.write_all(data).and_then(|_| s.flush())))
    }

    /// Ends it; its exit reaches the plugin. `false`: no such program.
    pub(crate) fn kill(&mut self, id: u32) -> bool {
        self.running.remove(&id).is_some()
    }
}
