//! Data for the status bar: which screen and window this is, and the app's memory.
use absinthe_core::ids::WindowId;
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::state::Core;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowStatus {
    /// 1-based position of this window among the project's windows.
    window_index: usize,
    window_count: usize,
    /// 1-based index of the monitor showing this window.
    monitor_index: Option<usize>,
    monitor_count: usize,
}

#[tauri::command]
pub async fn window_status(app: AppHandle, core: State<'_, Core>, window: WindowId) -> Result<WindowStatus, String> {
    let (window_index, window_count) = {
        let a = core.app.lock().unwrap();
        let siblings = a.workspace_of(&window).map(|ws| a.windows_of(ws)).unwrap_or_else(|| vec![window.clone()]);
        (siblings.iter().position(|w| *w == window).map_or(1, |i| i + 1), siblings.len())
    };
    let monitors = app.available_monitors().unwrap_or_default();
    let current = app.get_webview_window(&window.0).and_then(|w| w.current_monitor().ok().flatten());
    let monitor_index = current.and_then(|c| monitors.iter().position(|m| m.position() == c.position() && m.size() == c.size())).map(|i| i + 1);
    Ok(WindowStatus { window_index, window_count, monitor_index, monitor_count: monitors.len() })
}

/// Private memory of one process (Windows): summing working sets would count shared DLL pages once per process.
#[cfg(windows)]
fn private_bytes(pid: u32) -> Option<u64> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX};
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    // SAFETY: plain Win32 calls on a handle we open and close here; the struct is sized for the call.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut c: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
        c.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        let ok = GetProcessMemoryInfo(h, &mut c as *mut _ as *mut PROCESS_MEMORY_COUNTERS, c.cb);
        CloseHandle(h);
        (ok != 0).then_some(c.PrivateUsage as u64)
    }
}

#[cfg(not(windows))]
fn private_bytes(_pid: u32) -> Option<u64> {
    None
}

/// Resident memory of the app and every process it started (WebView2 on Windows, shells), in MB.
/// shortcut: on macOS WebKit's XPC processes are not our children and are not counted.
#[tauri::command]
pub async fn app_memory() -> Result<u64, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let mut sys = sysinfo::System::new().map_err(|e| e.to_string())?;
        sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
        let me = sysinfo::Pid::from_u32(std::process::id());
        let mut tree = vec![me];
        let mut i = 0;
        while i < tree.len() {
            let parent = tree[i];
            tree.extend(sys.processes().iter().filter(|(_, p)| p.parent() == Some(parent)).map(|(pid, _)| *pid));
            i += 1;
        }
        let bytes: u64 = tree.iter().filter_map(|p| private_bytes(p.as_u32()).or_else(|| sys.process(*p).map(|p| p.memory()))).sum();
        Ok(bytes / (1024 * 1024))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// `ABSINTHE_PERF=1`: show the measurement probes (latency, freezes) in the status bar.
#[tauri::command]
pub fn perf_mode() -> bool {
    std::env::var("ABSINTHE_PERF").is_ok_and(|v| v == "1")
}
