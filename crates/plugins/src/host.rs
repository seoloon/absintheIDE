//! Runs a plugin's WebAssembly. It reaches the world only through the functions of `wit/absinthe-plugin.wit`, each
//! checked here against what the user granted; WASI is given no folder, no network and no environment.

use absinthe_i18n::tr;
use std::collections::{BTreeMap, HashMap};
use std::net::{SocketAddr, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use wasmtime::component::{Component, HasSelf, Linker, ResourceTable, TypedFunc};
use wasmtime::{Config, Engine, Store, Trap, UpdateDeadline};
use wasmtime_wasi::sockets::SocketAddrUse;
use wasmtime_wasi::{FsPerms, WasiCtx, WasiCtxBuilder, WasiCtxView, WasiView};

use crate::inbox::{Inbox, Item};
use crate::manifest::{Permissions, is_inside};
use crate::process::{PROGRAMS, Programs};
use crate::socket::{SOCKETS, Sockets};

mod wit {
    wasmtime::component::bindgen!({ world: "plugin", path: "wit" });
}

use wit::absinthe::plugin::host::{Error, Output, Protocol, Request, Response};
pub use wit::absinthe::plugin::host::{Diagnostic, Severity, TextEdit};

const TICK: Duration = Duration::from_millis(100);
/// Ticks a command or a panel message may run; activation and events get less.
const COMMAND: u64 = 50;
const ACTIVATE: u64 = 10;
const MEMORY: usize = 256 << 20;
const FILE: u64 = 20 << 20;
const OUTPUT: u64 = 1 << 20;
const TIMERS: usize = 64;
/// Terminals of one instance open at once.
const TERMINALS: usize = 16;
/// Problems of one file.
const DIAGNOSTICS: usize = 1000;

/// A text of a plugin in the status bar.
#[derive(Clone, Debug, PartialEq)]
pub struct StatusItem {
    pub id: String,
    pub text: String,
    pub tooltip: Option<String>,
    /// One of the plugin's own commands, run on a click.
    pub command: Option<String>,
}

/// What the application gives a plugin. Everything defaults to « not available ».
pub trait Host: Send + Sync {
    fn project_root(&self) -> Option<PathBuf> {
        None
    }
    /// Whether the project is trusted: programs do not run otherwise.
    fn trusted(&self) -> bool {
        false
    }
    /// The user turned the plugin off, or changed what it may do: the call it is in ends, and starts nothing more.
    fn withdrawn(&self) -> bool {
        false
    }
    fn log(&self, _plugin: &str, _message: &str) {}
    fn notify(&self, _plugin: &str, _message: &str) {}
    /// Relative to the project.
    fn active_document(&self) -> Option<String> {
        None
    }
    fn selection(&self) -> Option<String> {
        None
    }
    fn apply_edits(&self, _path: &str, _edits: Vec<TextEdit>) -> Result<(), String> {
        Err("documents indisponibles".into())
    }
    /// At the cursor of the editor the user last worked in.
    fn insert_text(&self, _text: &str) -> Result<(), String> {
        Err("documents indisponibles".into())
    }
    fn open_terminal(&self, _program: &str, _args: &[String]) -> Result<(), String> {
        Err(tr!("rs.plugins.host.terminal_unavailable").into())
    }
    fn pick(&self, _plugin: &str, _title: &str, _items: &[String]) -> Option<u32> {
        None
    }
    fn post_to_panel(&self, _plugin: &str, _panel: &str, _message: &str) {}
    fn document_text(&self, _path: &Path) -> Result<String, String> {
        Err("documents indisponibles".into())
    }
    /// `url`'s host was checked; redirects must not be followed.
    fn fetch(&self, _method: &str, _url: &str, _headers: &[(String, String)], _body: Option<Vec<u8>>) -> Result<(u16, Vec<u8>), String> {
        Err(tr!("rs.plugins.host.network_unavailable").into())
    }
    fn secret(&self, _service: &str, _name: &str) -> Result<Option<String>, String> {
        Err("trousseau indisponible".into())
    }
    fn set_secret(&self, _service: &str, _name: &str, _value: Option<&str>) -> Result<(), String> {
        Err("trousseau indisponible".into())
    }
    /// Something reached the plugin's `Inbox`: `Plugin::deliver` should be called, off the async threads.
    fn wake(&self, _plugin: &str) {}
    /// The user chooses a program file for the plugin, remembered as allowed to it. Blocking.
    fn pick_program(&self, _plugin: &str, _title: &str) -> Option<PathBuf> {
        None
    }
    /// The programs the user picked for the plugin.
    fn picked_programs(&self, _plugin: &str) -> Vec<PathBuf> {
        Vec::new()
    }
    /// The personal folder (`fs:home:*`).
    fn home(&self) -> Option<PathBuf> {
        std::env::home_dir()
    }
    /// `path`: an existing file of the project. Positions start at 0.
    fn open_file(&self, _plugin: &str, _path: &Path, _line: u32, _character: u32) -> Result<(), String> {
        Err(tr!("rs.plugins.host.no_project").into())
    }
    fn clipboard_write(&self, _text: &str) {}
    /// `path`: an existing file or folder of the project.
    fn reveal(&self, _path: &Path, _system: bool) {}
    fn set_badge(&self, _plugin: &str, _panel: &str, _count: u32) {}
    fn git_program(&self) -> Option<PathBuf> {
        find_program("git")
    }
    /// `open_terminal` that answers with the terminal's id once the line is typed. Blocking.
    fn terminal_open(&self, _plugin: &str, _program: &str, _args: &[String]) -> Result<u32, String> {
        Err(tr!("rs.plugins.host.terminal_unavailable").into())
    }
    /// Whether the user has not closed it.
    fn terminal_running(&self, _terminal: u32) -> bool {
        false
    }
    fn terminal_send(&self, _terminal: u32, _text: &str) -> Result<(), String> {
        Err(tr!("rs.plugins.host.terminal_unavailable").into())
    }
    /// `path`: a file of the project; replaces what the plugin said about it, an empty `list` clears it.
    fn publish_diagnostics(&self, _plugin: &str, _path: &Path, _list: Vec<Diagnostic>) {}
    fn clear_diagnostics(&self, _plugin: &str) {}
    fn set_status(&self, _plugin: &str, _item: StatusItem) -> Result<(), String> {
        Ok(())
    }
    fn clear_status(&self, _plugin: &str, _id: &str) {}
    /// At most two `buttons`; none: « OK ». Blocking.
    fn ask(&self, _plugin: &str, _message: &str, _buttons: &[String]) -> Option<u32> {
        None
    }
    /// Blocking.
    fn prompt(&self, _plugin: &str, _title: &str, _placeholder: &str, _value: &str) -> Option<String> {
        None
    }
    /// `None`: not a tool the plugin declares. `Err`: declared, not installed.
    fn tool_program(&self, _plugin: &str, _id: &str) -> Option<Result<PathBuf, String>> {
        None
    }
    /// Asks the user if it must be downloaded; `asked`: during their own action.
    fn install_tool(&self, _plugin: &str, _id: &str, _asked: bool) -> Result<(), String> {
        Err(tr!("rs.plugins.host.tools_unavailable").into())
    }
    /// One of the plugin's own settings (`Manifest::setting_value`).
    fn setting(&self, _plugin: &str, _id: &str) -> Option<String> {
        None
    }
}

/// A plugin's timers: each a thread that sleeps; they end with the plugin.
#[derive(Default)]
struct Timers(HashMap<u32, (Arc<AtomicBool>, std::thread::Thread)>);

impl Timers {
    fn clear(&mut self, id: u32) {
        if let Some((stop, thread)) = self.0.remove(&id) {
            stop.store(true, Ordering::Relaxed);
            thread.unpark();
        }
    }

    fn set(&mut self, id: u32, ms: u32, repeat: bool, inbox: Inbox) -> bool {
        self.clear(id);
        if self.0.len() >= TIMERS {
            return false;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let every = Duration::from_millis(u64::from(ms.max(10)));
        let thread = std::thread::spawn(move || {
            loop {
                let due = Instant::now() + every;
                while let Some(left) = due.checked_duration_since(Instant::now()).filter(|l| !l.is_zero()) {
                    if stopped.load(Ordering::Relaxed) {
                        return;
                    }
                    std::thread::park_timeout(left);
                }
                if stopped.load(Ordering::Relaxed) {
                    return;
                }
                inbox.timer(id);
                if !repeat {
                    return;
                }
            }
        });
        self.0.insert(id, (stop, thread.thread().clone()));
        true
    }
}

impl Drop for Timers {
    fn drop(&mut self) {
        for id in self.0.keys().copied().collect::<Vec<_>>() {
            self.clear(id);
        }
    }
}

struct State {
    plugin: String,
    granted: Permissions,
    data: PathBuf,
    host: Arc<dyn Host>,
    denied: u32,
    /// Spent waiting for the IDE since the deadline was last checked: not the plugin's time.
    waited: Duration,
    started: Instant,
    budget: Duration,
    wasi: WasiCtx,
    table: ResourceTable,
    limits: Limiter,
    inbox: Inbox,
    timers: Timers,
    programs: Programs,
    sockets: Sockets,
    /// Opened by this instance (`terminal-open`): it types in no other.
    terminals: Vec<u32>,
    /// A command or a panel's message is running: the user acted, a file dialog may open.
    asked: bool,
}

impl Drop for State {
    /// Its programs' readers waiting for room go on and end.
    fn drop(&mut self) {
        self.inbox.close();
    }
}

impl WasiView for State {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView { ctx: &mut self.wasi, table: &mut self.table }
    }
}

/// `text`, cut at `max` characters.
fn cut(text: String, max: usize) -> String {
    if text.chars().count() <= max { text } else { text.chars().take(max - 1).chain(['…']).collect() }
}

fn failed(e: impl std::fmt::Display) -> Error {
    Error::Failed(e.to_string())
}

/// What the plugin's own language reaches through WASI, from its permissions. Folders: `/project` (always read-only:
/// writing goes through `write-file`, which keeps `.git` and the like out of reach), `/home`, `/disk/<letter>` (Windows) or
/// `/disk`, in the mode granted. Sockets: this computer with `network:localhost`, anywhere with `full`; names are
/// resolved with `full` only (a lookup sends the name out).
fn wasi(granted: &Permissions, root: Option<&Path>, home: Option<&Path>) -> WasiCtx {
    let mode = |area: &str| match (granted.full || granted.allows_fs(&format!("{area}:write")), granted.allows_fs(&format!("{area}:read"))) {
        (true, _) => Some(FsPerms::ReadWrite),
        (false, true) => Some(FsPerms::ReadOnly),
        _ => None,
    };
    let mut ctx = WasiCtxBuilder::new();
    // A folder that cannot be opened (a disk gone) is left out.
    if let Some(root) = root.filter(|_| granted.allows_fs("project:read") || granted.allows_fs("project:write")) {
        let _ = ctx.preopened_dir(root, "/project", FsPerms::ReadOnly);
    }
    if let (Some(home), Some(perms)) = (home, mode("home")) {
        let _ = ctx.preopened_dir(home, "/home", perms);
    }
    if let Some(perms) = mode("any") {
        if cfg!(windows) {
            // shortcut: a disconnected network drive may make this check slow; only plugins granted every disk pay it.
            for letter in b'a'..=b'z' {
                let drive = format!("{}:\\", letter.to_ascii_uppercase() as char);
                if Path::new(&drive).exists() {
                    let _ = ctx.preopened_dir(&drive, format!("/disk/{}", letter as char), perms);
                }
            }
        } else {
            let _ = ctx.preopened_dir("/", "/disk", perms);
        }
    }
    if granted.allows_local() {
        let full = granted.full;
        // Binding to the wildcard address is how a socket gets its local port before connecting; listening, connecting,
        // sending and receiving are still checked against the other end's address.
        ctx.allow_tcp(true).allow_udp(true).allow_ip_name_lookup(full).socket_addr_check(move |addr, used| {
            let ip = addr.ip().to_canonical();
            let bind = matches!(used, SocketAddrUse::TcpBind | SocketAddrUse::UdpBind) && ip.is_unspecified();
            Box::pin(async move { full || ip.is_loopback() || bind })
        });
    }
    ctx.build()
}

/// Whether a connection to `host` may go to `addr`: this computer only with `network:localhost`, whatever the name
/// that led there.
fn reachable(granted: &Permissions, host: &str, addr: &SocketAddr) -> bool {
    let ip = addr.ip();
    // A name granted is a host on the Internet; the LAN is reached by granting its address, which the user reads.
    let shown = is_public(ip) || host.parse::<std::net::IpAddr>().is_ok_and(|h| h == ip);
    granted.full || if is_here(ip) { granted.allows_local() } else { !is_local(host) && granted.allows_host(host) && shown }
}

/// On the Internet: not a private, link-local, shared (CGNAT), benchmarking, multicast or reserved address; in IPv6,
/// global unicast only.
fn is_public(ip: std::net::IpAddr) -> bool {
    use std::net::IpAddr;
    match ip.to_canonical() {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            let reserved = a == 0 || a >= 240 || (a == 100 && b & 0xc0 == 64) || (a == 198 && b & 0xfe == 18);
            !(v4.is_private() || v4.is_loopback() || v4.is_link_local() || v4.is_broadcast() || v4.is_multicast() || v4.is_documentation() || reserved)
        }
        IpAddr::V6(v6) => {
            let s = v6.segments();
            let v4 = |hi: u16, lo: u16| std::net::Ipv4Addr::from((u32::from(hi) << 16) | u32::from(lo));
            match s {
                // NAT64 and 6to4 carry an IPv4 address: it is the one reached.
                [0x64, 0xff9b, 0, 0, 0, 0, hi, lo] => is_public(IpAddr::V4(v4(hi, lo))),
                [0x2002, hi, lo, ..] => is_public(IpAddr::V4(v4(hi, lo))),
                // Global unicast only, without Teredo and documentation.
                [first, second, ..] => first & 0xe000 == 0x2000 && !(first == 0x2001 && (second == 0 || second == 0xdb8)),
            }
        }
    }
}

/// An address that leads to this computer: loopback, `0.0.0.0/8`, and the same wrapped in IPv6 (`::ffff:127.0.0.1`,
/// `::127.0.0.1`). Its own LAN addresses are not counted (std cannot list them).
fn is_here(ip: std::net::IpAddr) -> bool {
    use std::net::IpAddr;
    match ip {
        IpAddr::V6(v6) if v6.is_loopback() || v6.is_unspecified() => true,
        IpAddr::V6(v6) => v6.to_ipv4().is_some_and(|v4| v4.is_loopback() || v4.octets()[0] == 0),
        IpAddr::V4(v4) => v4.is_loopback() || v4.octets()[0] == 0,
    }
}

/// This computer, by name or loopback address (`localhost.` too).
fn is_local(host: &str) -> bool {
    let host = host.strip_suffix('.').unwrap_or(host);
    ["localhost", "127.0.0.1", "[::1]", "::1"].iter().any(|l| host.eq_ignore_ascii_case(l))
}

/// A picked program the plugin cannot turn into anything else: not in the project (it may write there), not an interpreter
/// (it would run whatever the plugin gives it). Those need `full`.
// shortcut: the path is compared as written (no link or 8.3 name resolved); canonicalize both if picks ever come from elsewhere than the dialog.
fn safe_pick(path: &Path, root: &Path) -> bool {
    // shortcut: a list cannot name every runner; a program that runs code from its arguments and is not here passes.
    const INTERPRETERS: [&str; 46] = [
        "cmd", "powershell", "pwsh", "wscript", "cscript", "mshta", "rundll32", "regsvr32", "conhost", "explorer", "forfiles", "wmic", "schtasks", "msbuild", "installutil", "regasm", "bash", "sh", "zsh", "fish", "wsl", "env", "xargs", "find", "awk", "ssh", "python", "pythonw", "py", "node", "deno", "bun", "npm", "npx", "ruby", "perl", "php", "lua", "java", "javaw", "dotnet", "go", "cargo", "git", "make", "osascript",
    ];
    let lower = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
    // `python3.12`, `node-22`: the same runner.
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    let stem = stem.trim_end_matches(|c: char| c.is_ascii_digit() || matches!(c, '.' | '-' | '_'));
    !lower(path).starts_with(lower(root)) && !INTERPRETERS.contains(&stem)
}

/// A program of the `PATH`, by name only. Absolute folders only (never one relative to the project), executables only.
fn find_program(name: &str) -> Option<PathBuf> {
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    std::env::split_paths(&std::env::var_os("PATH")?).filter(|d| d.is_absolute()).map(|d| d.join(&file)).find(|p| p.is_file())
}

/// `<data>/plugin.log`, secrets redacted; one previous file is kept.
pub fn append_log(data: &Path, message: &str) {
    use std::io::Write;
    let file = data.join("plugin.log");
    if file.metadata().is_ok_and(|m| m.len() > 256 * 1024) {
        let _ = std::fs::rename(&file, data.join("plugin.log.1"));
    }
    let line = message.replace(['\r', '\n'], " ");
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    // A log that cannot be written stops nothing.
    let _ = std::fs::create_dir_all(data);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(file) {
        let _ = writeln!(f, "{at} {}", absinthe_core::logging::redact(&line));
    }
}

fn configures_programs(path: &Path) -> bool {
    path.components().any(|c| {
        // Windows ignores case and trailing dots and spaces.
        let name = c.as_os_str().to_string_lossy().trim_end_matches(['.', ' ']).to_ascii_lowercase();
        [".git", ".absinthe", ".vscode", ".husky"].contains(&name.as_str()) || name.starts_with("git~")
    })
}

/// The limits are the plugin's, not each memory's: a component may hold several.
#[derive(Default)]
struct Limiter {
    memory: usize,
}

impl wasmtime::ResourceLimiter for Limiter {
    fn memory_growing(&mut self, current: usize, desired: usize, _: Option<usize>) -> wasmtime::Result<bool> {
        let total = self.memory.saturating_add(desired.saturating_sub(current));
        let ok = total <= MEMORY;
        if ok {
            self.memory = total;
        }
        Ok(ok)
    }
    fn table_growing(&mut self, _: usize, desired: usize, _: Option<usize>) -> wasmtime::Result<bool> {
        Ok(desired <= 100_000)
    }
    fn instances(&self) -> usize {
        32
    }
    fn tables(&self) -> usize {
        32
    }
    fn memories(&self) -> usize {
        8
    }
}

impl State {
    fn deny<T>(&mut self, what: &str) -> Result<T, Error> {
        self.denied += 1;
        self.record(&tr!("rs.plugins.host.access_denied", what = what));
        Err(Error::Denied(what.to_string()))
    }

    /// The IDE's log, and the plugin's own.
    fn record(&self, message: &str) {
        self.host.log(&self.plugin, message);
        append_log(&self.data, message);
    }

    /// Runs a call that may take long without counting it against the plugin.
    fn waiting<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        let start = Instant::now();
        let out = f(self);
        self.waited += start.elapsed();
        out
    }

    fn documents(&mut self, access: &str) -> Result<(), Error> {
        let granted = self.granted.allows_documents(access);
        self.need(granted, &format!("documents:{access}"))
    }

    /// The active document and the selection: `editor` gives them too.
    fn editor(&mut self) -> Result<(), Error> {
        if self.granted.allows_editor() { Ok(()) } else { self.documents("read") }
    }

    fn need(&mut self, ok: bool, what: &str) -> Result<(), Error> {
        if self.host.withdrawn() {
            return Err(failed(tr!("rs.plugins.host.turned_off")));
        }
        if ok { Ok(()) } else { self.deny(what) }
    }

    /// The addresses of `host`, each one allowed (`reachable`); a refusal names what would allow it.
    fn reach(&mut self, host: &str, port: u16) -> Result<Vec<SocketAddr>, Error> {
        let addrs: Vec<SocketAddr> = self.waiting(|_| (host, port).to_socket_addrs()).map_err(failed)?.collect();
        if let Some(bad) = addrs.iter().find(|a| !reachable(&self.granted, host, a)) {
            let what = if is_here(bad.ip()) { "localhost".to_string() } else { bad.ip().to_canonical().to_string() };
            self.need(false, &format!("network:{what}"))?;
        }
        Ok(addrs)
    }

    /// `path` inside the project, links followed then checked again.
    fn project_path(&mut self, path: &str, write: bool) -> Result<PathBuf, Error> {
        let access = if write { "project:write" } else { "project:read" };
        let granted = self.granted.allows_fs(access);
        self.need(granted, &format!("fs:{access}"))?;
        let root = self.host.project_root().ok_or_else(|| failed(tr!("rs.plugins.host.no_project")))?.canonicalize().map_err(failed)?;
        if path == "." {
            return Ok(root);
        }
        if !is_inside(path) {
            return self.deny(&tr!("rs.plugins.host.path_outside_the_project", path = path));
        }
        // The deepest part that exists is resolved: a link on the way cannot lead out.
        let full = root.join(path);
        let existing = full.ancestors().find(|p| p.symlink_metadata().is_ok()).unwrap_or(&root);
        match existing.canonicalize() {
            // Writing where Git, the IDE or an editor look for commands would be a way to run programs.
            Ok(real) if write && !(self.granted.full && self.host.trusted()) && (configures_programs(Path::new(path)) || real.strip_prefix(&root).is_ok_and(configures_programs)) => {
                self.deny(&tr!("rs.plugins.host.protected_write", path = path))
            }
            Ok(real) if real.starts_with(&root) => Ok(full),
            _ => self.deny(&tr!("rs.plugins.host.path_outside_the_project", path = path)),
        }
    }

    /// Runs `command` to its end, `timeout_ms` at most; what it wrote, `OUTPUT` at most.
    fn execute(&mut self, mut command: std::process::Command, timeout_ms: u32) -> Result<Output, Error> {
        command.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000); // CREATE_NO_WINDOW
        let mut child = command.spawn().map_err(failed)?;
        // Windows: the programs it starts end with it (they would keep its output open).
        #[cfg(windows)]
        let job = {
            use std::os::windows::io::AsRawHandle;
            absinthe_core::process::KillOnClose::holding(child.as_raw_handle())
        };
        // Drained on their own threads: a full pipe would block the program.
        let drain = |r: Option<Box<dyn std::io::Read + Send>>| {
            let (send, receive) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let mut kept = Vec::new();
                if let Some(mut r) = r {
                    let _ = std::io::Read::read_to_end(&mut std::io::Read::take(&mut r, OUTPUT), &mut kept);
                    let _ = send.send(String::from_utf8_lossy(&kept).into_owned());
                    let _ = std::io::copy(&mut r, &mut std::io::sink());
                }
            });
            receive
        };
        let stdout = drain(child.stdout.take().map(|s| Box::new(s) as _));
        let stderr = drain(child.stderr.take().map(|s| Box::new(s) as _));
        self.waiting(|s| {
            let deadline = Instant::now() + Duration::from_millis(u64::from(timeout_ms.min(600_000)));
            let status = loop {
                if let Some(status) = child.try_wait().map_err(failed)? {
                    break Some(status);
                }
                if Instant::now() > deadline || s.host.withdrawn() {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                std::thread::sleep(Duration::from_millis(20));
            };
            #[cfg(windows)]
            if let Some(job) = &job {
                job.terminate();
            }
            let status = status.ok_or_else(|| failed(tr!("rs.plugins.host.timed_out")))?;
            // Elsewhere a program left behind may hold the pipe: its output is not waited for beyond this.
            let read = |r: std::sync::mpsc::Receiver<String>| r.recv_timeout(Duration::from_secs(2)).unwrap_or_default();
            Ok(Output { code: status.code(), stdout: read(stdout), stderr: read(stderr) })
        })
    }

    /// `program` naming a declared tool is that tool: `tools` allows it, and it comes before the `PATH`.
    fn tool(&mut self, program: &str) -> Result<Option<Result<PathBuf, String>>, Error> {
        let tool = self.host.tool_program(&self.plugin, program);
        if tool.is_some() {
            let granted = self.granted.allows_tools();
            self.need(granted, "tools")?;
        }
        Ok(tool)
    }

    /// The program to hand to the terminal: the name, or the path of the tool it names.
    fn may_open_terminal(&mut self, program: String) -> Result<String, Error> {
        let tool = self.tool(&program)?;
        if tool.is_none() {
            let granted = self.granted.allows_process(&program);
            self.need(granted, &format!("process:{program}"))?;
        }
        let trusted = self.host.trusted();
        self.need(trusted, tr!("rs.plugins.host.untrusted_project"))?;
        match tool {
            Some(found) => Ok(found.map_err(failed)?.display().to_string()),
            None => Ok(program),
        }
    }

    /// An existing file of the project, named but not read by the plugin; a link cannot lead out of it.
    fn file_of_project(&mut self, path: &str) -> Result<PathBuf, Error> {
        let file = self.named_in_project(path)?;
        let Some(real) = file.canonicalize().ok().filter(|f| f.is_file()) else {
            return Err(failed(tr!("rs.plugins.host.no_such_file", path = path)));
        };
        let root = self.host.project_root().unwrap_or_default();
        // As it is on disk: another case would be another file for the editors.
        match root.canonicalize().ok().and_then(|r| real.strip_prefix(r).map(Path::to_path_buf).ok()) {
            Some(inside) => Ok(root.join(inside)),
            None => self.deny(&tr!("rs.plugins.host.path_outside_the_project", path = path)),
        }
    }

    fn named_in_project(&mut self, path: &str) -> Result<PathBuf, Error> {
        let root = self.host.project_root().ok_or_else(|| failed(tr!("rs.plugins.host.no_project")))?;
        if !is_inside(path) {
            return self.deny(&tr!("rs.plugins.host.path_outside_the_project", path = path));
        }
        Ok(root.join(path))
    }

    fn storage(&self) -> BTreeMap<String, String> {
        std::fs::read(self.data.join("storage.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    fn service(&mut self) -> Result<String, Error> {
        let granted = self.granted.allows_secrets();
        self.need(granted, "secrets")?;
        Ok(format!("com.seoloon.absinthe.plugin.{}", self.plugin))
    }
}

impl wit::absinthe::plugin::host::Host for State {
    fn log(&mut self, message: String) {
        self.record(&message.chars().take(4000).collect::<String>());
    }

    fn notify(&mut self, message: String) {
        self.host.notify(&self.plugin, &message.chars().take(500).collect::<String>());
    }

    fn storage_get(&mut self, key: String) -> Option<String> {
        self.storage().remove(&key)
    }

    fn storage_set(&mut self, key: String, value: Option<String>) -> Result<(), Error> {
        let mut all = self.storage();
        match value {
            Some(v) => all.insert(key, v),
            None => all.remove(&key),
        };
        let bytes = serde_json::to_vec(&all).map_err(failed)?;
        if bytes.len() as u64 > FILE {
            return Err(failed("stockage plein"));
        }
        std::fs::create_dir_all(&self.data).map_err(failed)?;
        std::fs::write(self.data.join("storage.json"), bytes).map_err(failed)
    }

    fn document_text(&mut self, path: String) -> Result<String, Error> {
        self.documents("read")?;
        let root = self.host.project_root().ok_or_else(|| failed(tr!("rs.plugins.host.no_project")))?;
        if !is_inside(&path) {
            return self.deny(&tr!("rs.plugins.host.path_outside_the_project", path = path));
        }
        self.host.document_text(&root.join(path)).map_err(failed)
    }

    fn active_document(&mut self) -> Result<Option<String>, Error> {
        self.editor()?;
        Ok(self.host.active_document())
    }

    fn selection(&mut self) -> Result<Option<String>, Error> {
        self.editor()?;
        Ok(self.host.selection())
    }

    fn apply_edits(&mut self, path: String, edits: Vec<TextEdit>) -> Result<(), Error> {
        self.documents("write")?;
        if !is_inside(&path) {
            return self.deny(&tr!("rs.plugins.host.path_outside_the_project", path = path));
        }
        self.host.apply_edits(&path, edits).map_err(failed)
    }

    fn insert_text(&mut self, text: String) -> Result<(), Error> {
        self.documents("write")?;
        if text.len() > 64 << 10 {
            return Err(failed(tr!("rs.plugins.host.text_too_long")));
        }
        self.host.insert_text(&text).map_err(failed)
    }

    fn pick(&mut self, title: String, mut items: Vec<String>) -> Option<u32> {
        items.truncate(200);
        self.waiting(|s| s.host.pick(&s.plugin, &title, &items))
    }

    fn open_file(&mut self, path: String, line: u32, character: u32) -> Result<(), Error> {
        let granted = self.granted.allows_editor();
        self.need(granted, "editor")?;
        let file = self.file_of_project(&path)?;
        self.host.open_file(&self.plugin, &file, line, character).map_err(failed)
    }

    fn clipboard_write(&mut self, text: String) -> Result<(), Error> {
        let granted = self.granted.allows_clipboard();
        self.need(granted, "clipboard")?;
        self.host.clipboard_write(&cut(text, 1 << 20));
        Ok(())
    }

    fn reveal(&mut self, path: String, system: bool) -> Result<(), Error> {
        let granted = self.granted.allows_editor();
        self.need(granted, "editor")?;
        let named = self.named_in_project(&path)?;
        let root = self.host.project_root().and_then(|r| r.canonicalize().ok());
        // A link that leaves the project is not followed.
        if !named.canonicalize().ok().zip(root).is_some_and(|(real, root)| real.starts_with(root)) {
            return Err(failed(tr!("rs.plugins.host.no_such_file", path = path)));
        }
        self.host.reveal(&named, system);
        Ok(())
    }

    fn project_root(&mut self) -> Result<String, Error> {
        let granted = self.granted.allows_fs("project:read");
        self.need(granted, "fs:project:read")?;
        self.host.project_root().map(|r| r.display().to_string()).ok_or_else(|| failed(tr!("rs.plugins.host.no_project")))
    }

    fn set_badge(&mut self, panel: String, count: u32) {
        self.host.set_badge(&self.plugin, &cut(panel, 64), count);
    }

    fn ask(&mut self, message: String, buttons: Vec<String>) -> Result<Option<u32>, Error> {
        if buttons.len() > 2 {
            return Err(failed(tr!("rs.plugins.host.two_buttons_at_most")));
        }
        let (message, buttons) = (cut(message, 2000), buttons.into_iter().map(|b| cut(b, 40)).collect::<Vec<_>>());
        Ok(self.waiting(|s| s.host.ask(&s.plugin, &message, &buttons)))
    }

    fn prompt(&mut self, title: String, placeholder: String, value: String) -> Option<String> {
        let (title, placeholder, value) = (cut(title, 500), cut(placeholder, 200), cut(value, 2000));
        self.waiting(|s| s.host.prompt(&s.plugin, &title, &placeholder, &value))
    }

    fn publish_diagnostics(&mut self, path: String, mut diagnostics: Vec<Diagnostic>) -> Result<(), Error> {
        let granted = self.granted.allows_diagnostics();
        self.need(granted, "diagnostics")?;
        if diagnostics.len() > DIAGNOSTICS {
            return Err(failed(tr!("rs.plugins.host.too_many_diagnostics", n = DIAGNOSTICS)));
        }
        // A deleted file's are still cleared.
        let file = if diagnostics.is_empty() { self.named_in_project(&path)? } else { self.file_of_project(&path)? };
        for d in &mut diagnostics {
            d.message = cut(std::mem::take(&mut d.message), 4000);
        }
        self.host.publish_diagnostics(&self.plugin, &file, diagnostics);
        Ok(())
    }

    fn clear_diagnostics(&mut self) -> Result<(), Error> {
        let granted = self.granted.allows_diagnostics();
        self.need(granted, "diagnostics")?;
        self.host.clear_diagnostics(&self.plugin);
        Ok(())
    }

    fn set_status(&mut self, id: String, text: String, tooltip: Option<String>, command: Option<String>) -> Result<(), Error> {
        let granted = self.granted.allows_status_bar();
        self.need(granted, "status-bar")?;
        // A click never runs what another plugin, or Absinthe, calls this.
        if let Some(other) = command.as_ref().filter(|c| !c.strip_prefix(&self.plugin).is_some_and(|rest| rest.starts_with('.'))) {
            return self.deny(&tr!("rs.plugins.host.not_its_command", command = other));
        }
        let item = StatusItem { id: cut(id, 64), text: cut(text, 64), tooltip: tooltip.map(|t| cut(t, 500)), command };
        self.host.set_status(&self.plugin, item).map_err(failed)
    }

    fn clear_status(&mut self, id: String) -> Result<(), Error> {
        let granted = self.granted.allows_status_bar();
        self.need(granted, "status-bar")?;
        self.host.clear_status(&self.plugin, &cut(id, 64));
        Ok(())
    }

    fn setting_get(&mut self, id: String) -> Option<String> {
        self.host.setting(&self.plugin, &id)
    }

    fn post_to_panel(&mut self, panel: String, message: String) {
        if message.len() <= 1 << 20 {
            self.host.post_to_panel(&self.plugin, &panel, &message);
        }
    }

    fn open_terminal(&mut self, program: String, args: Vec<String>) -> Result<(), Error> {
        let program = self.may_open_terminal(program)?;
        self.host.open_terminal(&program, &args).map_err(failed)
    }

    fn read_file(&mut self, path: String) -> Result<Vec<u8>, Error> {
        let path = self.project_path(&path, false)?;
        if path.metadata().map_err(failed)?.len() > FILE {
            return Err(failed(tr!("rs.plugins.host.file_too_large")));
        }
        std::fs::read(path).map_err(failed)
    }

    fn list_dir(&mut self, path: String) -> Result<Vec<String>, Error> {
        let path = self.project_path(&path, false)?;
        std::fs::read_dir(path).map_err(failed)?.map(|e| Ok(e.map_err(failed)?.file_name().to_string_lossy().into_owned())).collect()
    }

    fn write_file(&mut self, path: String, data: Vec<u8>) -> Result<(), Error> {
        let path = self.project_path(&path, true)?;
        std::fs::create_dir_all(path.parent().ok_or_else(|| failed(tr!("rs.plugins.host.path_without_a_folder")))?).map_err(failed)?;
        std::fs::write(path, data).map_err(failed)
    }

    fn run(&mut self, program: String, args: Vec<String>, timeout_ms: u32) -> Result<Output, Error> {
        let tool = self.tool(&program)?;
        if tool.is_none() {
            let granted = self.granted.allows_process(&program);
            self.need(granted, &format!("process:{program}"))?;
        }
        let trusted = self.host.trusted();
        self.need(trusted, tr!("rs.plugins.host.untrusted_project"))?;
        let root = self.host.project_root().ok_or_else(|| failed(tr!("rs.plugins.host.no_project")))?;
        // Full access may name the program by its path.
        let given = Path::new(&program);
        let exe = match tool {
            Some(found) => found.map_err(failed)?,
            None => {
                let exe = if self.granted.full && given.is_absolute() && given.is_file() { Some(given.to_path_buf()) } else { find_program(&program) };
                exe.ok_or_else(|| failed(tr!("rs.plugins.host.not_found_on_the_path", program = program)))?
            }
        };
        let mut command = std::process::Command::new(exe);
        command.args(args).current_dir(root);
        self.execute(command, timeout_ms)
    }

    fn git(&mut self, args: Vec<String>, timeout_ms: u32) -> Result<Output, Error> {
        let granted = self.granted.allows_git();
        self.need(granted, "git")?;
        let trusted = self.host.trusted();
        self.need(trusted, tr!("rs.plugins.host.untrusted_project"))?;
        let root = self.host.project_root().ok_or_else(|| failed(tr!("rs.plugins.host.no_project")))?;
        let git = self.waiting(|s| s.host.git_program()).ok_or_else(|| failed(tr!("rs.plugins.host.not_found_on_the_path", program = "git")))?;
        let mut command = std::process::Command::new(git);
        // Never a prompt or an editor nobody sees.
        command.args(args).current_dir(root).envs([("GIT_TERMINAL_PROMPT", "0"), ("GIT_PAGER", "cat"), ("GIT_EDITOR", "true"), ("GIT_SEQUENCE_EDITOR", "true")]);
        self.execute(command, timeout_ms)
    }

    fn terminal_open(&mut self, program: String, args: Vec<String>) -> Result<u32, Error> {
        let program = self.may_open_terminal(program)?;
        let host = self.host.clone();
        self.terminals.retain(|t| host.terminal_running(*t));
        if self.terminals.len() >= TERMINALS {
            return Err(failed(tr!("rs.plugins.host.too_many_terminals", n = TERMINALS)));
        }
        let id = self.waiting(|s| s.host.terminal_open(&s.plugin, &program, &args)).map_err(failed)?;
        self.terminals.push(id);
        Ok(id)
    }

    fn terminal_send(&mut self, id: u32, text: String) -> Result<(), Error> {
        let granted = self.granted.allows_terminal();
        self.need(granted, "terminal")?;
        let trusted = self.host.trusted();
        self.need(trusted, tr!("rs.plugins.host.untrusted_project"))?;
        if !self.terminals.contains(&id) || !self.host.terminal_running(id) {
            return Err(failed(tr!("rs.plugins.host.no_such_terminal", id = id)));
        }
        if text.len() > 64 << 10 {
            return Err(failed(tr!("rs.plugins.host.text_too_long")));
        }
        self.waiting(|s| s.host.terminal_send(id, &text)).map_err(failed)
    }

    fn fetch(&mut self, req: Request) -> Result<Response, Error> {
        // Read as the HTTP client reads it: `2130706433` and `127.1` are 127.0.0.1.
        let target = url::Url::parse(&req.url).ok().filter(|u| ["http", "https"].contains(&u.scheme()) && u.username().is_empty() && u.password().is_none()).and_then(|u| {
            let host = match u.host()? {
                url::Host::Domain(d) => d.to_ascii_lowercase(),
                url::Host::Ipv4(a) => a.to_string(),
                url::Host::Ipv6(a) => a.to_string(),
            };
            Some((u.scheme() == "https", host, u.port_or_known_default()?))
        });
        // HTTP to this computer only (`network:localhost`), or anywhere with `full`.
        let allowed = target.as_ref().is_some_and(|(https, h, _)| self.granted.full || if is_local(h) { self.granted.allows_local() } else { *https && self.granted.allows_host(h) });
        let named = match &target {
            Some((_, h, _)) if is_local(h) => "localhost".to_string(),
            Some((_, h, _)) => h.clone(),
            None => req.url.clone(),
        };
        self.need(allowed, &format!("network:{named}"))?;
        if let Some((_, host, port)) = target.filter(|_| !self.granted.full) {
            // shortcut: the HTTP client resolves the name again; a name that changes its answer in between needs a
            // certificate for it on the address it moves to.
            self.reach(&host, port)?;
        }
        let (status, body) = self.waiting(|s| s.host.fetch(&req.method, &req.url, &req.headers, req.body)).map_err(failed)?;
        Ok(Response { status, body })
    }

    fn secret_get(&mut self, name: String) -> Result<Option<String>, Error> {
        let service = self.service()?;
        self.host.secret(&service, &name).map_err(failed)
    }

    fn secret_set(&mut self, name: String, value: Option<String>) -> Result<(), Error> {
        let service = self.service()?;
        self.host.set_secret(&service, &name, value.as_deref()).map_err(failed)
    }

    fn spawn(&mut self, program: String, args: Vec<String>, cwd: Option<String>, env: Vec<(String, String)>) -> Result<u32, Error> {
        let given = Path::new(&program);
        let root = self.host.project_root();
        let picked = given.is_absolute() && self.host.picked_programs(&self.plugin).iter().any(|p| p == given) && root.as_deref().is_some_and(|r| safe_pick(given, r));
        let tool = self.tool(&program)?;
        if tool.is_none() {
            let granted = self.granted.allows_process(&program) || picked;
            self.need(granted, &format!("process:{program}"))?;
        }
        // Variables such as GIT_SSH_COMMAND would run another program than the one allowed.
        let full = self.granted.full;
        self.need(env.is_empty() || full, "full")?;
        let trusted = self.host.trusted();
        self.need(trusted, tr!("rs.plugins.host.untrusted_project"))?;
        let root = root.ok_or_else(|| failed(tr!("rs.plugins.host.no_project")))?;
        let exe = match tool {
            Some(found) => found.map_err(failed)?,
            None => {
                let exe = if (picked || self.granted.full) && given.is_absolute() && given.is_file() { Some(given.to_path_buf()) } else { find_program(&program) };
                exe.ok_or_else(|| failed(tr!("rs.plugins.host.not_found_on_the_path", program = program)))?
            }
        };
        let dir = match cwd {
            None => root,
            Some(c) if self.granted.full && Path::new(&c).is_absolute() => PathBuf::from(c),
            Some(c) if is_inside(&c) => root.join(c),
            Some(c) => return Err(failed(tr!("rs.plugins.host.path_outside_the_project", path = c))),
        };
        let mut command = std::process::Command::new(exe);
        command.args(args).current_dir(dir).envs(env);
        let inbox = self.inbox.clone();
        match self.programs.spawn(command, &inbox) {
            Some(started) => started.map_err(failed),
            None => Err(failed(tr!("rs.plugins.host.too_many_programs", n = PROGRAMS))),
        }
    }

    fn write_stdin(&mut self, id: u32, data: Vec<u8>) -> Result<(), Error> {
        let written = self.programs.write(id, &data);
        written.ok_or_else(|| failed(tr!("rs.plugins.host.no_such_program", id = id)))?.map_err(failed)
    }

    fn kill(&mut self, id: u32) -> Result<(), Error> {
        if self.programs.kill(id) { Ok(()) } else { Err(failed(tr!("rs.plugins.host.no_such_program", id = id))) }
    }

    fn connect(&mut self, protocol: Protocol, host: String, port: u16) -> Result<u32, Error> {
        let name = host.trim_start_matches('[').trim_end_matches(']').to_ascii_lowercase();
        let local = is_local(&name);
        let granted = if local { self.granted.allows_local() } else { self.granted.allows_host(&name) };
        self.need(granted, &format!("network:{}", if local { "localhost" } else { &name }))?;
        let addrs = self.reach(&name, port)?;
        let inbox = self.inbox.clone();
        let udp = matches!(protocol, Protocol::Udp);
        match self.waiting(|s| s.sockets.connect(udp, &addrs, &inbox)) {
            Some(opened) => opened.map_err(failed),
            None => Err(failed(tr!("rs.plugins.host.too_many_connections", n = SOCKETS))),
        }
    }

    fn send(&mut self, id: u32, data: Vec<u8>) -> Result<(), Error> {
        let sent = self.sockets.send(id, &data);
        sent.ok_or_else(|| failed(tr!("rs.plugins.host.no_such_connection", id = id)))?.map_err(failed)
    }

    fn close(&mut self, id: u32) -> Result<(), Error> {
        if self.sockets.close(id) { Ok(()) } else { Err(failed(tr!("rs.plugins.host.no_such_connection", id = id))) }
    }

    fn tool_path(&mut self, id: String) -> Option<String> {
        let found = self.host.tool_program(&self.plugin, &id).filter(|_| self.granted.allows_tools());
        found?.ok().map(|p| p.display().to_string())
    }

    fn install_tool(&mut self, id: String) -> Result<(), Error> {
        let granted = self.granted.allows_tools();
        self.need(granted, "tools")?;
        let trusted = self.host.trusted();
        self.need(trusted, tr!("rs.plugins.host.untrusted_project"))?;
        let asked = self.asked;
        self.waiting(|s| s.host.install_tool(&s.plugin, &id, asked)).map_err(failed)
    }

    /// Only while the user's own action runs: never in a loop from a timer or an event.
    fn pick_program(&mut self, title: String) -> Option<String> {
        if !self.asked {
            self.record(tr!("rs.plugins.host.pick_needs_an_action"));
            return None;
        }
        self.waiting(|s| s.host.pick_program(&s.plugin, &title)).map(|p| p.display().to_string())
    }

    fn set_timer(&mut self, id: u32, ms: u32, repeat: bool) {
        let inbox = self.inbox.clone();
        if !self.timers.set(id, ms, repeat, inbox) {
            self.record(&tr!("rs.plugins.host.too_many_timers", n = TIMERS));
        }
    }

    fn clear_timer(&mut self, id: u32) {
        self.timers.clear(id);
    }
}

#[derive(Debug)]
pub enum PluginError {
    Timeout,
    /// It trapped (crash, memory limit): the reason.
    Trap(String),
    /// Used again after a failure.
    Stopped,
    Load(String),
}

impl std::fmt::Display for PluginError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Timeout => f.write_str(tr!("rs.plugins.host.timed_out")),
            Self::Trap(e) => write!(f, "plantage : {e}"),
            Self::Stopped => f.write_str(tr!("rs.plugins.host.stopped_after_an_error")),
            Self::Load(e) => write!(f, "{}", tr!("rs.plugins.host.cannot_load", e = e)),
        }
    }
}

/// One engine for every plugin, and the clock that interrupts them. Created only once a plugin has code to run.
pub struct Runtime {
    engine: Engine,
}

impl Runtime {
    pub fn new() -> Result<Self, PluginError> {
        Self::with(Config::new())
    }

    /// Compiled code is kept in `folder`, for the next start.
    pub fn cached(folder: &Path) -> Result<Self, PluginError> {
        let err = |e: wasmtime::Error| PluginError::Load(e.to_string());
        let mut cache = wasmtime::CacheConfig::new();
        cache.with_directory(folder);
        let mut config = Config::new();
        config.cache(Some(wasmtime::Cache::new(cache).map_err(err)?));
        Self::with(config)
    }

    fn with(mut config: Config) -> Result<Self, PluginError> {
        config.epoch_interruption(true);
        let engine = Engine::new(&config).map_err(|e| PluginError::Load(e.to_string()))?;
        let weak = engine.weak();
        std::thread::spawn(move || {
            while let Some(engine) = weak.upgrade() {
                engine.increment_epoch();
                drop(engine);
                std::thread::sleep(TICK);
            }
        });
        Ok(Runtime { engine })
    }

    /// Compiles and activates. Blocking, like every call of the returned plugin: never on an async thread.
    pub fn load(&self, id: &str, wasm: &Path, granted: Permissions, data: &Path, host: Arc<dyn Host>) -> Result<Plugin, PluginError> {
        let err = |e: wasmtime::Error| PluginError::Load(format!("{e:#}"));
        let component = Component::from_file(&self.engine, wasm).map_err(err)?;
        let mut linker = Linker::<State>::new(&self.engine);
        wasmtime_wasi::p2::add_to_linker_sync(&mut linker).map_err(err)?;
        Bindings::add_to_linker::<_, HasSelf<_>>(&mut linker, |s| s).map_err(err)?;
        let inbox = {
            let (host, plugin) = (host.clone(), id.to_string());
            Inbox::new(move || host.wake(&plugin))
        };
        let wasi = wasi(&granted, host.project_root().as_deref(), host.home().as_deref());
        let state = State {
            plugin: id.into(),
            granted,
            data: data.into(),
            host,
            denied: 0,
            waited: Duration::ZERO,
            started: Instant::now(),
            budget: TICK * ACTIVATE as u32,
            wasi,
            table: ResourceTable::new(),
            limits: Limiter::default(),
            inbox,
            timers: Timers::default(),
            programs: Programs::default(),
            sockets: Sockets::default(),
            terminals: Vec::new(),
            asked: false,
        };
        let mut store = Store::new(&self.engine, state);
        store.limiter(|s| &mut s.limits);
        store.epoch_deadline_callback(|context| {
            // What is left of the budget once the waiting is taken out.
            let state = context.data();
            let left = state.budget.saturating_sub(state.started.elapsed().saturating_sub(state.waited));
            // Looked at every tick: a plugin turned off stops at once.
            if left >= TICK && !state.host.withdrawn() { Ok(UpdateDeadline::Continue(1)) } else { Err(Trap::Interrupt.into()) }
        });
        store.set_epoch_deadline(1);
        let instance = linker.instantiate(&mut store, &component).map_err(err)?;
        let bindings = Bindings::new(&mut store, &instance).map_err(err)?;
        // 1.2's exports: a plugin built for 1.0 has none of them.
        let exports = Exports {
            output: instance.get_typed_func(&mut store, "on-process-output").ok(),
            exit: instance.get_typed_func(&mut store, "on-process-exit").ok(),
            timer: instance.get_typed_func(&mut store, "on-timer").ok(),
            data: instance.get_typed_func(&mut store, "on-socket-data").ok(),
            closed: instance.get_typed_func(&mut store, "on-socket-closed").ok(),
        };
        let mut plugin = Plugin { store, bindings, exports, stopped: false };
        plugin.call(ACTIVATE, |b, s| b.call_activate(s))?.map_err(PluginError::Load)?;
        Ok(plugin)
    }
}

type Bindings = wit::Plugin;

type OnOutput = TypedFunc<(u32, bool, Vec<u8>), ()>;

struct Exports {
    output: Option<OnOutput>,
    exit: Option<TypedFunc<(u32, Option<i32>), ()>>,
    timer: Option<TypedFunc<(u32,), ()>>,
    data: Option<TypedFunc<(u32, Vec<u8>), ()>>,
    closed: Option<TypedFunc<(u32,), ()>>,
}

pub struct Plugin {
    store: Store<State>,
    bindings: Bindings,
    exports: Exports,
    stopped: bool,
}

impl Plugin {
    fn call<T>(&mut self, ticks: u64, f: impl FnOnce(&Bindings, &mut Store<State>) -> wasmtime::Result<T>) -> Result<T, PluginError> {
        if self.stopped {
            return Err(PluginError::Stopped);
        }
        let state = self.store.data_mut();
        (state.waited, state.started, state.budget) = (Duration::ZERO, Instant::now(), TICK * ticks as u32);
        self.store.set_epoch_deadline(1);
        f(&self.bindings, &mut self.store).map_err(|e| {
            self.stopped = true;
            if self.store.data().host.withdrawn() {
                return PluginError::Stopped;
            }
            if matches!(e.downcast_ref::<Trap>(), Some(Trap::Interrupt)) { PluginError::Timeout } else { PluginError::Trap(format!("{e:#}")) }
        })
    }

    pub fn run_command(&mut self, id: &str, args: &str) -> Result<Result<String, String>, PluginError> {
        self.asked(|p| p.call(COMMAND, |b, s| b.call_run_command(s, id, args)))
    }

    /// `call` as the user's own action.
    fn asked<T>(&mut self, call: impl FnOnce(&mut Self) -> T) -> T {
        self.store.data_mut().asked = true;
        let out = call(self);
        self.store.data_mut().asked = false;
        out
    }

    pub fn on_event(&mut self, kind: &str, path: &str) -> Result<(), PluginError> {
        self.call(ACTIVATE, |b, s| b.call_on_event(s, kind, path))
    }

    /// `by_user`: a gesture of the user, not the panel's own `open` (`Event::by_user`).
    pub fn panel_message(&mut self, panel: &str, message: &str, by_user: bool) -> Result<Option<String>, PluginError> {
        let call = |p: &mut Self| p.call(COMMAND, |b, s| b.call_on_panel_message(s, panel, message));
        if by_user { self.asked(call) } else { call(self) }
    }

    /// Where events are left for the plugin; `deliver` hands them over.
    pub fn inbox(&self) -> Inbox {
        self.store.data().inbox.clone()
    }

    /// Hands over what is waiting (events, programs' output, connections' data, timers), merged, in order. Blocking.
    pub fn deliver(&mut self) -> Result<(), PluginError> {
        let items = self.store.data().inbox.take();
        for item in items {
            match item {
                Item::Event { kind, path } => self.on_event(&kind, &path)?,
                Item::Output { id, stderr, data } => {
                    if let Some(f) = self.exports.output {
                        self.call(ACTIVATE, |_, s| f.call(s, (id, stderr, data)))?;
                    }
                }
                Item::Exit { id, code } => {
                    if let Some(f) = self.exports.exit {
                        self.call(ACTIVATE, |_, s| f.call(s, (id, code)))?;
                    }
                }
                Item::Data { id, data } => {
                    if let Some(f) = self.exports.data {
                        self.call(ACTIVATE, |_, s| f.call(s, (id, data)))?;
                    }
                }
                Item::Closed(id) => {
                    if let Some(f) = self.exports.closed {
                        self.call(ACTIVATE, |_, s| f.call(s, (id,)))?;
                    }
                }
                Item::Timer(id) => {
                    if let Some(f) = self.exports.timer {
                        self.call(ACTIVATE, |_, s| f.call(s, (id,)))?;
                    }
                }
            }
        }
        Ok(())
    }

    /// How many calls were refused since it was loaded.
    pub fn denied(&self) -> u32 {
        self.store.data().denied
    }
}

#[cfg(test)]
mod reach_tests {
    use super::*;

    fn network(hosts: &[&str]) -> Permissions {
        Permissions { network: hosts.iter().map(|s| s.to_string()).collect(), ..Permissions::default() }
    }

    #[test]
    fn a_named_host_cannot_reach_this_computer() {
        let at = |a: &str| a.parse::<SocketAddr>().unwrap();
        assert!(!reachable(&network(&["exemple.com"]), "exemple.com", &at("127.0.0.1:80")));
        assert!(!reachable(&network(&["exemple.com"]), "exemple.com", &at("0.0.0.0:80")));
        // The same addresses wrapped in IPv6.
        assert!(!reachable(&network(&["exemple.com"]), "exemple.com", &at("[::ffff:127.0.0.1]:80")));
        assert!(!reachable(&network(&["exemple.com"]), "exemple.com", &at("[::ffff:0.0.0.0]:80")));
        assert!(!reachable(&network(&["exemple.com"]), "exemple.com", &at("[::127.0.0.1]:80")));
        assert!(!reachable(&network(&["exemple.com"]), "exemple.com", &at("0.1.2.3:80")));
        // A name is a host on the Internet: not the LAN, the router or the cloud's metadata.
        for inside in ["10.0.0.1:80", "192.168.1.1:80", "172.16.0.1:80", "169.254.169.254:80", "100.64.0.1:80", "[fd00::1]:80", "[fe80::1]:80", "[::ffff:192.168.1.1]:80"] {
            assert!(!reachable(&network(&["exemple.com"]), "exemple.com", &at(inside)), "{inside}");
        }
        for inside in ["[64:ff9b::a00:1]:80", "[2002:a00:1::1]:80", "[fec0::1]:80", "[2001::1]:80", "[2001:db8::1]:80", "198.18.0.1:80", "240.0.0.1:80"] {
            assert!(!reachable(&network(&["exemple.com"]), "exemple.com", &at(inside)), "{inside}");
        }
        // NAT64 of a public address, and a global IPv6 address.
        for outside in ["[64:ff9b::5db8:d822]:80", "[2606:4700::1111]:80"] {
            assert!(reachable(&network(&["exemple.com"]), "exemple.com", &at(outside)), "{outside}");
        }
        // The address itself, granted: what the user read.
        assert!(reachable(&network(&["192.168.1.10"]), "192.168.1.10", &at("192.168.1.10:80")));
        assert!(reachable(&network(&["exemple.com"]), "exemple.com", &at("93.184.216.34:80")));
        assert!(reachable(&network(&["exemple.com", "localhost"]), "exemple.com", &at("127.0.0.1:80")));
        assert!(!reachable(&network(&["localhost"]), "localhost", &at("10.0.0.1:80")));
        let full = Permissions { full: true, ..Permissions::default() };
        assert!(reachable(&full, "any.org", &at("127.0.0.1:80")) && reachable(&full, "any.org", &at("10.0.0.1:80")));
    }
}

#[cfg(test)]
mod limit_tests {
    use super::*;
    use wasmtime::ResourceLimiter;

    #[test]
    fn the_memory_cap_counts_every_memory_together() {
        let mut limits = Limiter::default();
        assert!(limits.memory_growing(0, MEMORY / 2 + 1, None).unwrap());
        assert!(!limits.memory_growing(0, MEMORY / 2 + 1, None).unwrap(), "a second memory");
        assert!(!limits.table_growing(0, 1 << 30, None).unwrap());
    }
}
