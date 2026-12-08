//! Data for the status bar: which screen and window this is, and the app's memory.
use absinthe_i18n::tr;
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

/// The app's memory in MB: the total, and by group, largest first (the status bar's tooltip).
#[derive(Serialize)]
pub struct AppMemory {
    total: u64,
    parts: Vec<(String, u64)>,
}

/// The group a direct child of the IDE, and everything it started, is counted in: « Interface » (WebView2),
/// « Terminaux » (shells), else its program's name (`rust-analyzer`, `cargo`) or, for Node, its script's (`vtsls`).
fn group_of(name: &str, cmd: &[std::ffi::OsString]) -> String {
    let stem = |s: &str| {
        let file = s.rsplit(['/', '\\']).next().unwrap_or(s);
        file.strip_suffix(".exe").or_else(|| file.strip_suffix(".js")).or_else(|| file.strip_suffix(".cjs")).or_else(|| file.strip_suffix(".mjs")).unwrap_or(file).to_string()
    };
    match stem(name).to_lowercase().as_str() {
        "msedgewebview2" => tr!("rs.status.interface").into(),
        "powershell" | "pwsh" | "cmd" | "bash" | "sh" | "zsh" | "fish" | "nu" | "wsl" | "conhost" | "openconsole" => tr!("rs.status.terminals").into(),
        "node" => match cmd.get(1).map(|s| stem(&s.to_string_lossy())) {
            Some(s) if s == "dapDebugServer" => "js-debug".into(),
            Some(s) => s,
            None => "node".into(),
        },
        _ => stem(name),
    }
}

/// `root` and every process it started, `root` first; with, for each, the index in that list of `root`'s direct
/// child heading its group (0: `root` itself).
fn tree_of(sys: &sysinfo::System, root: sysinfo::Pid) -> (Vec<sysinfo::Pid>, Vec<usize>) {
    let mut tree = vec![root];
    let mut head = vec![0];
    let mut i = 0;
    while i < tree.len() {
        let parent = tree[i];
        for pid in sys.processes().iter().filter(|(_, p)| p.parent() == Some(parent)).map(|(pid, _)| *pid) {
            head.push(if i == 0 { tree.len() } else { head[i] });
            tree.push(pid);
        }
        i += 1;
    }
    (tree, head)
}

/// Private memory in bytes of each of `roots` with every process it started (an agent session: the adapter, the
/// agent, the commands it runs), by the same walk as `app_memory` (preflight F35). Blocking.
pub(crate) fn memory_of(roots: &[u32]) -> Vec<u64> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate};
    let mut guard = SYSTEM.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if guard.is_none() {
        let Ok(sys) = sysinfo::System::new() else { return vec![0; roots.len()] };
        *guard = Some(sys);
    }
    let sys = guard.as_mut().unwrap();
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    let trees: Vec<Vec<Pid>> = roots.iter().map(|r| tree_of(sys, Pid::from_u32(*r)).0).collect();
    let all: Vec<Pid> = trees.iter().flatten().copied().collect();
    sys.refresh_processes_specifics(ProcessesToUpdate::Some(&all), false, ProcessRefreshKind::nothing().with_memory());
    trees.iter().map(|t| t.iter().filter_map(|pid| private_bytes(pid.as_u32()).or_else(|| sys.process(*pid).map(|p| p.memory()))).sum()).collect()
}

/// Kept between calls (polled every 3 s): command lines are read once per process.
static SYSTEM: std::sync::Mutex<Option<sysinfo::System>> = std::sync::Mutex::new(None);

/// Private memory of the app and every process it started (WebView2 on Windows, shells, servers).
/// shortcut: on macOS WebKit's XPC processes are not our children and are not counted.
#[tauri::command]
pub async fn app_memory() -> Result<AppMemory, String> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, UpdateKind};
    tauri::async_runtime::spawn_blocking(|| {
        let mut guard = SYSTEM.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if guard.is_none() {
            *guard = Some(sysinfo::System::new().map_err(|e| e.to_string())?);
        }
        let sys = guard.as_mut().unwrap();
        // Names and parents only (the process snapshot), then memory and command line of our tree alone.
        sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
        let (tree, head) = tree_of(sys, Pid::from_u32(std::process::id()));
        sys.refresh_processes_specifics(ProcessesToUpdate::Some(&tree), false, ProcessRefreshKind::nothing().with_memory().with_cmd(UpdateKind::OnlyIfNotSet));
        let mut groups: Vec<(String, u64)> = Vec::new();
        for (pid, &h) in tree.iter().zip(&head) {
            let Some(bytes) = private_bytes(pid.as_u32()).or_else(|| sys.process(*pid).map(|p| p.memory())) else { continue };
            let name = if h == 0 { "IDE".to_string() } else { sys.process(tree[h]).map_or_else(|| "?".into(), |p| group_of(&p.name().to_string_lossy(), p.cmd())) };
            match groups.iter_mut().find(|(n, _)| *n == name) {
                Some(g) => g.1 += bytes,
                None => groups.push((name, bytes)),
            }
        }
        let total = groups.iter().map(|g| g.1).sum::<u64>() / (1024 * 1024);
        groups.sort_by_key(|g| std::cmp::Reverse(g.1));
        Ok(AppMemory { total, parts: groups.into_iter().map(|(n, b)| (n, b / (1024 * 1024))).collect() })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// `ABSINTHE_PERF=1`: show the measurement probes (latency, freezes) in the status bar.
#[tauri::command]
pub fn perf_mode() -> bool {
    std::env::var("ABSINTHE_PERF").is_ok_and(|v| v == "1")
}

#[cfg(test)]
mod tests {
    use super::{group_of, memory_of};

    #[test]
    fn memory_of_a_process_tree() {
        let m = memory_of(&[std::process::id(), u32::MAX]);
        assert!(m[0] > 0, "{m:?}");
        assert_eq!(m[1], 0, "no such process");
    }

    #[test]
    fn processes_are_grouped_by_what_they_are() {
        let cmd = |a: &[&str]| a.iter().map(Into::into).collect::<Vec<std::ffi::OsString>>();
        assert_eq!(group_of("msedgewebview2.exe", &[]), "Interface");
        assert_eq!(group_of("powershell.exe", &[]), "Terminaux");
        assert_eq!(group_of("rust-analyzer.exe", &[]), "rust-analyzer");
        assert_eq!(group_of("node.exe", &cmd(&["node.exe", "C:/s/npm/node_modules/@vtsls/language-server/bin/vtsls.js", "--stdio"])), "vtsls");
        assert_eq!(group_of("node.exe", &cmd(&["node.exe", "C:/s/js-debug/src/dapDebugServer.js", "0"])), "js-debug");
        assert_eq!(group_of("node", &cmd(&["node", "/s/bin/tailwindcss-language-server", "--stdio"])), "tailwindcss-language-server");
    }
}
