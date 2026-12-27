//! What the status bar shows of the app: its memory.
use absinthe_i18n::tr;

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
#[derive(Clone, Default)]
pub struct AppMemory {
    pub total: u64,
    pub parts: Vec<(String, u64)>,
    /// The same memory by project, largest first; empty when no process belongs to one.
    pub projects: Vec<(String, u64)>,
    /// What belongs to no project: the IDE itself and what all of them share.
    pub shared: u64,
}

/// The group a direct child of the IDE, and everything it started, is counted in:
/// « Terminaux » (shells), else its program's name (`rust-analyzer`, `cargo`) or, for Node, its script's (`vtsls`).
fn group_of(name: &str, cmd: &[std::ffi::OsString]) -> String {
    let stem = |s: &str| {
        let file = s.rsplit(['/', '\\']).next().unwrap_or(s);
        file.strip_suffix(".exe").or_else(|| file.strip_suffix(".js")).or_else(|| file.strip_suffix(".cjs")).or_else(|| file.strip_suffix(".mjs")).unwrap_or(file).to_string()
    };
    match stem(name).to_lowercase().as_str() {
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

/// Kept between calls (polled every 3 s): command lines are read once per process.
static SYSTEM: std::sync::Mutex<Option<sysinfo::System>> = std::sync::Mutex::new(None);

/// Private memory of each of `roots` and every process it started, in bytes, in `roots`' order. Blocking.
pub fn trees_memory(roots: &[u32]) -> Vec<u64> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate};
    let mut guard = SYSTEM.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if guard.is_none() {
        match sysinfo::System::new() {
            Ok(s) => *guard = Some(s),
            Err(_) => return vec![0; roots.len()],
        }
    }
    let sys = guard.as_mut().unwrap();
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    roots
        .iter()
        .map(|&root| {
            let (tree, _) = tree_of(sys, Pid::from_u32(root));
            sys.refresh_processes_specifics(ProcessesToUpdate::Some(&tree), false, ProcessRefreshKind::nothing().with_memory());
            tree.iter().filter_map(|pid| private_bytes(pid.as_u32()).or_else(|| sys.process(*pid).map(|p| p.memory()))).sum()
        })
        .collect()
}

fn add(all: &mut Vec<(String, u64)>, name: &str, bytes: u64) {
    match all.iter_mut().find(|(n, _)| n == name) {
        Some(g) => g.1 += bytes,
        None => all.push((name.to_string(), bytes)),
    }
}

/// The project each process counts for: its own (`owners`), else its parent's. `tree`: (process, parent), parents first.
fn projects_of<'a>(tree: &[(u32, Option<u32>)], owners: &'a std::collections::HashMap<u32, String>) -> Vec<Option<&'a str>> {
    let mut known = std::collections::HashMap::new();
    tree.iter()
        .map(|&(pid, parent)| {
            let owner = owners.get(&pid).map(String::as_str).or_else(|| known.get(&parent?).copied().flatten());
            known.insert(pid, owner);
            owner
        })
        .collect()
}

/// Private memory of the app and every process it started (shells, servers). Blocking.
pub fn app_memory(owners: &std::collections::HashMap<u32, String>) -> Result<AppMemory, String> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, UpdateKind};
        let mut guard = SYSTEM.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if guard.is_none() {
            *guard = Some(sysinfo::System::new().map_err(|e| e.to_string())?);
        }
        let sys = guard.as_mut().unwrap();
        // Names and parents only (the process snapshot), then memory and command line of our tree alone.
        sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
        let (tree, head) = tree_of(sys, Pid::from_u32(std::process::id()));
        sys.refresh_processes_specifics(ProcessesToUpdate::Some(&tree), false, ProcessRefreshKind::nothing().with_memory().with_cmd(UpdateKind::OnlyIfNotSet));
        let parents: Vec<(u32, Option<u32>)> = tree.iter().map(|&pid| (pid.as_u32(), sys.process(pid).and_then(|p| p.parent()).map(Pid::as_u32))).collect();
        let mut groups: Vec<(String, u64)> = Vec::new();
        let mut projects: Vec<(String, u64)> = Vec::new();
        for ((pid, &h), project) in tree.iter().zip(&head).zip(projects_of(&parents, owners)) {
            let Some(bytes) = private_bytes(pid.as_u32()).or_else(|| sys.process(*pid).map(|p| p.memory())) else { continue };
            let name = if h == 0 { "IDE".to_string() } else { sys.process(tree[h]).map_or_else(|| "?".into(), |p| group_of(&p.name().to_string_lossy(), p.cmd())) };
            add(&mut groups, &name, bytes);
            if let Some(project) = project {
                add(&mut projects, project, bytes);
            }
        }
        let total = groups.iter().map(|g| g.1).sum::<u64>() / (1024 * 1024);
        let mb = |mut all: Vec<(String, u64)>| {
            all.sort_by_key(|g| std::cmp::Reverse(g.1));
            all.into_iter().map(|(n, b)| (n, b / (1024 * 1024))).collect::<Vec<_>>()
        };
        let projects = mb(projects);
        let shared = total.saturating_sub(projects.iter().map(|p| p.1).sum());
        Ok(AppMemory { total, parts: mb(groups), projects, shared })
}

#[cfg(test)]
mod project_tests {
    #[test]
    fn a_process_counts_for_its_project_and_so_do_its_children() {
        let owners = [(2, "a".to_string())].into();
        let tree = [(1, None), (2, Some(1)), (3, Some(2)), (4, Some(1))];
        assert_eq!(super::projects_of(&tree, &owners), [None, Some("a"), Some("a"), None]);
    }
}
