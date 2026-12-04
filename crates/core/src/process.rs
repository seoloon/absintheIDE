//! Processes the IDE starts (language servers, Cargo, git): no console window, killed when dropped, and on Windows
//! held by a job object so they (and the ones they start) end with the IDE, even when it crashes or is killed.

use std::path::Path;

use tokio::process::{Child, Command};

/// `program`, without a console window on Windows, killed when its `Child` is dropped.
pub fn command(program: &Path) -> Command {
    let mut cmd = Command::new(program);
    cmd.kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    cmd
}

/// A job holding `child` (Windows); keep it as long as the process. `None` elsewhere or if it could not be set up.
pub fn hold(child: &Child) -> Option<KillOnClose> {
    #[cfg(windows)]
    return child.raw_handle().and_then(KillOnClose::holding);
    #[cfg(not(windows))]
    {
        let _ = child;
        None
    }
}

#[cfg(not(windows))]
pub struct KillOnClose;

#[cfg(not(windows))]
impl KillOnClose {
    pub fn terminate(&self) {}
}

#[cfg(windows)]
pub use windows::KillOnClose;

#[cfg(windows)]
mod windows {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject, TerminateJobObject,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };

    /// A job object that kills its processes when its last handle closes.
    pub struct KillOnClose(HANDLE);

    // A kernel handle: usable from any thread.
    unsafe impl Send for KillOnClose {}

    impl KillOnClose {
        /// A new job holding `process` (and the processes it starts from now on).
        pub fn holding(process: std::os::windows::io::RawHandle) -> Option<Self> {
            // SAFETY: plain Win32 calls on a job handle we own and a live process handle; failures are checked.
            unsafe {
                let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if job.is_null() {
                    return None;
                }
                let job = KillOnClose(job);
                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let size = std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32;
                if SetInformationJobObject(job.0, JobObjectExtendedLimitInformation, std::ptr::from_ref(&info).cast(), size) == 0 {
                    return None;
                }
                (AssignProcessToJobObject(job.0, process as HANDLE) != 0).then_some(job)
            }
        }

        pub fn terminate(&self) {
            // SAFETY: our own job handle.
            unsafe { TerminateJobObject(self.0, 1) };
        }
    }

    impl Drop for KillOnClose {
        fn drop(&mut self) {
            // SAFETY: closed once; with KILL_ON_JOB_CLOSE, whatever still runs in the job ends here.
            unsafe { CloseHandle(self.0) };
        }
    }
}

/// PowerShell's single quotes: the ASCII one and U+2018–U+201B (‘ ’ ‚ ‛), each closing a quoted word.
const PWSH_QUOTES: [char; 5] = ['\'', '\u{2018}', '\u{2019}', '\u{201A}', '\u{201B}'];

/// `s` as one word for the terminal's shell (PowerShell on Windows, a POSIX shell elsewhere), for a line typed
/// in a terminal: plain words stay as they are, anything else is single-quoted (no expansion of `$` or backquotes
/// in either shell). A control character is refused: the line is typed as keystrokes, it would edit the prompt.
pub fn shell_quote(s: &str) -> Result<String, String> {
    if let Some(c) = s.chars().find(|&c| c < ' ' || c == '\x7f') {
        return Err(format!("« {} » contient un caractère de contrôle (U+{:04X}) : refusé dans une commande tapée au terminal.", s.escape_debug(), c as u32));
    }
    // A backslash is a path separator for PowerShell, an escape for POSIX shells.
    let plain = |c: char| c.is_ascii_alphanumeric() || "_.:/-=+".contains(c) || (cfg!(windows) && c == '\\');
    if !s.is_empty() && s.chars().all(plain) {
        return Ok(s.to_string());
    }
    let mut out = String::from("'");
    for c in s.chars() {
        match c {
            // Doubled: a quote inside a quoted word, whichever of PowerShell's quotes it is.
            c if cfg!(windows) && PWSH_QUOTES.contains(&c) => out.extend([c, c]),
            '\'' => out.push_str(r"'\''"),
            c => out.push(c),
        }
    }
    out.push('\'');
    Ok(out)
}


#[cfg(test)]
mod tests {
    use super::shell_quote;

    #[test]
    fn shell_quote_keeps_typographic_quotes_inside_the_word() {
        // PowerShell closes a quoted word on ’ too: each is doubled there (one word, no `calc` statement).
        let quoted = shell_quote("fix l’erreur; calc; ’").unwrap();
        if cfg!(windows) {
            assert_eq!(quoted, "'fix l’’erreur; calc; ’’'");
        } else {
            assert_eq!(quoted, "'fix l’erreur; calc; ’'");
        }
        assert!(shell_quote("a\nb").is_err(), "a control character is refused");
    }
}
