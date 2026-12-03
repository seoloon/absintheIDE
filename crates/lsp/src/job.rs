//! Windows job objects: processes (and the ones they start) that end with the IDE, even when it crashes or is
//! killed. Used for Cargo builds and language servers.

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
