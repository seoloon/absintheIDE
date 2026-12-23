use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

use absinthe_plugins::host::{Diagnostic, Host, Plugin, PluginError, Runtime, Severity, StatusItem};
use absinthe_plugins::manifest::Permissions;

fn wasm() -> &'static Path {
    static BUILT: OnceLock<PathBuf> = OnceLock::new();
    BUILT.get_or_init(|| {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixture");
        let target = std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| dir.join("target"), |t| PathBuf::from(t).join("wasm-fixture"));
        let status = std::process::Command::new(env!("CARGO"))
            .args(["build", "--release", "--target", "wasm32-wasip2"])
            .current_dir(&dir)
            .env("CARGO_TARGET_DIR", &target)
            .status()
            .unwrap();
        assert!(status.success());
        target.join("wasm32-wasip2/release/fixture.wasm")
    })
}

#[derive(Default)]
struct Fake {
    root: Option<PathBuf>,
    trusted: std::sync::atomic::AtomicBool,
    withdrawn: std::sync::atomic::AtomicBool,
    panels: Mutex<Vec<String>>,
    wakes: AtomicU32,
    picked: Mutex<Vec<PathBuf>>,
    home: Option<PathBuf>,
    opened: Mutex<Vec<(PathBuf, u32, u32)>>,
    asked: Mutex<Vec<String>>,
    status: Mutex<Vec<StatusItem>>,
    terminals: Mutex<Vec<u32>>,
    sent: Mutex<Vec<(u32, String)>>,
    diagnostics: Mutex<Vec<(PathBuf, Vec<Diagnostic>)>>,
    /// Declared tools: id, and where it is when installed.
    tools: Mutex<std::collections::HashMap<String, Option<PathBuf>>>,
    installs: Mutex<Vec<(String, bool)>>,
}

impl Fake {
    fn new(root: Option<PathBuf>, trusted: bool) -> Self {
        Fake { root, trusted: trusted.into(), ..Fake::default() }
    }
}

impl Host for Fake {
    fn project_root(&self) -> Option<PathBuf> {
        self.root.clone()
    }
    fn trusted(&self) -> bool {
        self.trusted.load(Ordering::Relaxed)
    }
    fn withdrawn(&self) -> bool {
        self.withdrawn.load(Ordering::Relaxed)
    }
    fn post_to_panel(&self, _plugin: &str, panel: &str, message: &str) {
        self.panels.lock().unwrap().push(format!("{panel}: {message}"));
    }
    fn wake(&self, _plugin: &str) {
        self.wakes.fetch_add(1, Ordering::Relaxed);
    }
    /// A copy of cargo named `tool`, beside the project: cargo itself runs code from its arguments.
    fn pick_program(&self, _plugin: &str, _title: &str) -> Option<PathBuf> {
        let tool = self.root.as_ref()?.with_file_name(format!("tool{}", std::env::consts::EXE_SUFFIX));
        std::fs::copy(env!("CARGO"), &tool).ok()?;
        self.picked.lock().unwrap().push(tool.clone());
        Some(tool)
    }
    fn picked_programs(&self, _plugin: &str) -> Vec<PathBuf> {
        self.picked.lock().unwrap().clone()
    }
    fn home(&self) -> Option<PathBuf> {
        self.home.clone()
    }
    fn open_file(&self, _plugin: &str, path: &Path, line: u32, character: u32) -> Result<(), String> {
        self.opened.lock().unwrap().push((path.to_path_buf(), line, character));
        Ok(())
    }
    fn open_terminal(&self, _program: &str, _args: &[String]) -> Result<(), String> {
        Ok(())
    }
    /// Ids from 41.
    fn terminal_open(&self, _plugin: &str, _program: &str, _args: &[String]) -> Result<u32, String> {
        let mut all = self.terminals.lock().unwrap();
        let id = all.last().map_or(41, |t| t + 1);
        all.push(id);
        Ok(id)
    }
    fn terminal_running(&self, terminal: u32) -> bool {
        self.terminals.lock().unwrap().contains(&terminal)
    }
    fn terminal_send(&self, terminal: u32, text: &str) -> Result<(), String> {
        self.sent.lock().unwrap().push((terminal, text.into()));
        Ok(())
    }
    fn set_status(&self, _plugin: &str, item: StatusItem) -> Result<(), String> {
        self.status.lock().unwrap().push(item);
        Ok(())
    }
    fn clear_status(&self, _plugin: &str, id: &str) {
        self.status.lock().unwrap().retain(|i| i.id != id);
    }
    fn publish_diagnostics(&self, _plugin: &str, path: &Path, list: Vec<Diagnostic>) {
        self.diagnostics.lock().unwrap().push((path.to_path_buf(), list));
    }
    fn clear_diagnostics(&self, _plugin: &str) {
        self.diagnostics.lock().unwrap().clear();
    }
    fn ask(&self, _plugin: &str, message: &str, buttons: &[String]) -> Option<u32> {
        self.asked.lock().unwrap().push(format!("{message} {}", buttons.join("/")));
        Some(1)
    }
    fn prompt(&self, _plugin: &str, title: &str, placeholder: &str, value: &str) -> Option<String> {
        Some(format!("{title} {placeholder} {value}"))
    }
    fn tool_program(&self, _plugin: &str, id: &str) -> Option<Result<PathBuf, String>> {
        self.tools.lock().unwrap().get(id).map(|p| p.clone().ok_or_else(|| "not installed".into()))
    }
    fn install_tool(&self, _plugin: &str, id: &str, asked: bool) -> Result<(), String> {
        self.installs.lock().unwrap().push((id.into(), asked));
        Ok(())
    }
    fn setting(&self, plugin: &str, id: &str) -> Option<String> {
        (plugin == "test.fixture" && id == "port").then(|| "8080".into())
    }
}

fn processes(names: &[&str]) -> Permissions {
    Permissions { process: names.iter().map(|s| s.to_string()).collect(), ..Permissions::default() }
}

fn permissions(fs: &[&str]) -> Permissions {
    Permissions { fs: fs.iter().map(|s| s.to_string()).collect(), ..Permissions::default() }
}

struct Env {
    dir: tempfile::TempDir,
    runtime: Runtime,
}

fn env() -> Env {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("project")).unwrap();
    std::fs::write(dir.path().join("project/inside.txt"), "inside").unwrap();
    std::fs::write(dir.path().join("outside.txt"), "outside").unwrap();
    Env { runtime: Runtime::new().unwrap(), dir }
}

fn load(e: &Env, granted: Permissions) -> absinthe_plugins::host::Plugin {
    load_in(e, granted, true)
}

fn load_in(e: &Env, granted: Permissions, trusted: bool) -> absinthe_plugins::host::Plugin {
    load_with(e, granted, Arc::new(Fake::new(Some(e.dir.path().join("project")), trusted)))
}

fn load_with(e: &Env, granted: Permissions, host: Arc<Fake>) -> absinthe_plugins::host::Plugin {
    e.runtime.load("test.fixture", wasm(), granted, &e.dir.path().join("data"), host).unwrap()
}

/// Delivers what arrived until `done` says so (at most 10 s).
fn settle(p: &mut Plugin, done: impl Fn(&mut Plugin) -> bool) -> bool {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::time::Instant::now() < end {
        p.deliver().unwrap();
        if done(p) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    false
}

fn get(p: &mut Plugin, key: &str) -> String {
    p.run_command("get", key).unwrap().unwrap()
}

#[test]
fn runs_commands_and_keeps_its_storage() {
    let e = env();
    let mut p = load(&e, Permissions::default());
    assert_eq!(p.run_command("echo", "{\"a\":1}").unwrap(), Ok("{\"a\":1}".into()));
    assert_eq!(p.run_command("store", "v").unwrap(), Ok("v".into()));
    assert_eq!(p.denied(), 0);
}

#[test]
fn what_was_not_granted_is_denied_and_counted() {
    let e = env();
    let mut p = load(&e, Permissions::default());
    for (command, arg) in [("read", "inside.txt"), ("write", "new.txt"), ("run", "cargo"), ("fetch", "https://example.com/"), ("secret", "k")] {
        let got = p.run_command(command, arg).unwrap().unwrap_err();
        assert!(got.contains("Denied"), "{command}: {got}");
    }
    assert_eq!(p.denied(), 5);
    assert!(!e.dir.path().join("project/new.txt").exists());
}

#[test]
fn granted_files_stay_inside_the_project() {
    let e = env();
    let mut p = load(&e, permissions(&["project:read", "project:write"]));
    assert!(p.run_command("read", "inside.txt").unwrap().unwrap().contains("inside"));
    p.run_command("write", "sub/new.txt").unwrap().unwrap();
    assert!(e.dir.path().join("project/sub/new.txt").is_file());
    let abs = e.dir.path().join("outside.txt").display().to_string();
    for path in ["../outside.txt", "sub/../../outside.txt", abs.as_str(), "\\\\server\\share\\f", "inside.txt:stream"] {
        assert!(p.run_command("read", path).unwrap().is_err(), "{path}");
        assert!(p.run_command("write", path).unwrap().is_err(), "{path}");
    }
    assert_eq!(std::fs::read_to_string(e.dir.path().join("outside.txt")).unwrap(), "outside");
}

#[test]
fn only_listed_programs_and_hosts() {
    let e = env();
    let mut p = load(&e, Permissions { process: vec!["cargo".into()], network: vec!["example.com".into()], ..Permissions::default() });
    assert!(p.run_command("run", "cargo").unwrap().unwrap().contains('0'));
    assert!(p.run_command("run", "git").unwrap().unwrap_err().contains("Denied"));
    for url in ["http://example.com/", "https://other.com/", "https://example.com.evil.com/", "https://example.com@evil.com/"] {
        assert!(p.run_command("fetch", url).unwrap().unwrap_err().contains("Denied"), "{url}");
    }
}

#[test]
fn no_environment_nor_filesystem_through_wasi() {
    let e = env();
    let mut p = load(&e, Permissions::default());
    assert_eq!(p.run_command("env", "").unwrap(), Ok("0 false".into()));
}

#[test]
fn a_runaway_or_greedy_plugin_is_stopped() {
    let e = env();
    let start = std::time::Instant::now();
    let mut p = load(&e, Permissions::default());
    assert!(matches!(p.run_command("loop", ""), Err(PluginError::Timeout)));
    assert!(start.elapsed().as_secs() < 30, "{:?}", start.elapsed());
    assert!(matches!(p.run_command("echo", ""), Err(PluginError::Stopped)), "not reused after a trap");
    let mut p = load(&e, Permissions::default());
    assert!(p.run_command("memory", "").is_err());
}

#[test]
fn write_permission_does_not_reach_what_makes_code_run() {
    let e = env();
    std::fs::create_dir_all(e.dir.path().join("project/.git/hooks")).unwrap();
    let mut p = load(&e, permissions(&["project:write"]));
    for path in [".git/hooks/pre-commit", ".GIT/config", "sub/.git/config", ".absinthe/run.toml", ".git./config", ".vscode/tasks.json"] {
        assert!(p.run_command("write", path).unwrap().is_err(), "{path}");
    }
    assert!(!e.dir.path().join("project/.git/hooks/pre-commit").exists());
}

/// `start /b` leaves a program holding the output open after the one that was run has ended.
#[cfg(windows)]
#[test]
fn a_program_left_behind_does_not_hold_the_plugin() {
    let e = env();
    let mut p = load(&e, Permissions { process: vec!["cmd".into()], ..Permissions::default() });
    let started = std::time::Instant::now();
    assert!(p.run_command("run-line", "cmd /c start /b ping -n 40 127.0.0.1").unwrap().unwrap().contains('0'));
    assert!(started.elapsed() < std::time::Duration::from_secs(15), "{:?}", started.elapsed());
}

#[test]
fn a_plugin_keeps_its_own_log() {
    let e = env();
    let mut p = load(&e, Permissions::default());
    assert!(p.run_command("read", "inside.txt").unwrap().is_err());
    let log = std::fs::read_to_string(e.dir.path().join("data/plugin.log")).unwrap();
    assert!(log.contains("accès refusé : fs:project:read"), "{log}");
}

#[test]
fn compiled_code_is_kept_for_the_next_start() {
    let e = env();
    let cache = e.dir.path().join("cache");
    let runtime = Runtime::cached(&cache).unwrap();
    runtime.load("test.fixture", wasm(), Permissions::default(), &e.dir.path().join("data"), Arc::new(Fake::new(None, true))).unwrap();
    drop(runtime);
    assert!(std::fs::read_dir(&cache).is_ok_and(|mut d| d.next().is_some()));
}

#[test]
fn full_access_runs_any_program_and_writes_anywhere_in_the_project() {
    let e = env();
    let mut p = load(&e, Permissions { full: true, ..Permissions::default() });
    assert!(!p.run_command("run", "git").unwrap().unwrap_or_else(|e| e).contains("Denied"));
    assert!(p.run_command("write", ".git/config").unwrap().is_ok());
    assert!(e.dir.path().join("project/.git/config").exists());
}

#[test]
fn full_access_still_respects_restricted_mode() {
    let e = env();
    let mut p = load_in(&e, Permissions { full: true, ..Permissions::default() }, false);
    // Writing a Git hook would run code at the next commit: not in a project that is not trusted.
    assert!(p.run_command("write", ".git/config").unwrap().is_err());
    assert!(!e.dir.path().join("project/.git/config").exists());
    let refused = p.run_command("run", "cargo").unwrap().unwrap_err();
    // Refused for the project, not for a permission.
    assert!(refused.contains("Denied") && !refused.contains("process:"), "{refused}");
}

#[test]
fn a_plugin_built_for_api_1_0_still_loads() {
    let e = env();
    let old = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixture/plugin-1.0.wasm");
    let mut p = e.runtime.load("test.fixture", &old, Permissions::default(), &e.dir.path().join("data"), Arc::new(Fake::new(None, true))).unwrap();
    assert_eq!(p.run_command("echo", "x").unwrap(), Ok("x".into()));
    p.inbox().event("document-saved", "a.rs");
    assert!(p.deliver().is_ok());
}

#[test]
fn a_repeating_timer_ticks_until_cleared() {
    let e = env();
    let mut p = load(&e, Permissions::default());
    p.run_command("timer", "20 true").unwrap().unwrap();
    assert!(settle(&mut p, |p| get(p, "ticks").parse::<u32>().unwrap_or(0) >= 2));
    p.run_command("clear", "").unwrap().unwrap();
    p.deliver().unwrap();
    let ticks = get(&mut p, "ticks");
    std::thread::sleep(std::time::Duration::from_millis(200));
    p.deliver().unwrap();
    assert_eq!(get(&mut p, "ticks"), ticks);
}

#[test]
fn ticks_that_wait_are_delivered_once() {
    let e = env();
    let mut p = load(&e, Permissions::default());
    p.run_command("timer", "10 true").unwrap().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(300));
    p.run_command("clear", "").unwrap().unwrap();
    p.deliver().unwrap();
    assert_eq!(get(&mut p, "ticks"), "1");
}

#[test]
fn the_same_event_waiting_twice_is_delivered_once() {
    let e = env();
    let host = Arc::new(Fake::new(Some(e.dir.path().join("project")), true));
    let mut p = load_with(&e, Permissions::default(), host.clone());
    p.inbox().event("document-changed", "a.rs");
    p.inbox().event("document-changed", "a.rs");
    p.deliver().unwrap();
    assert_eq!(*host.panels.lock().unwrap(), ["events: document-changed a.rs"]);
}

#[test]
fn wake_is_called_when_something_arrives() {
    let e = env();
    let host = Arc::new(Fake::new(Some(e.dir.path().join("project")), true));
    let mut p = load_with(&e, Permissions::default(), host.clone());
    p.run_command("timer", "10 false").unwrap().unwrap();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(1);
    while host.wakes.load(Ordering::Relaxed) == 0 && std::time::Instant::now() < end {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(host.wakes.load(Ordering::Relaxed) >= 1);
}

#[test]
fn a_background_program_streams_its_output_and_exit() {
    let e = env();
    let mut p = load(&e, processes(&["cargo"]));
    p.run_command("spawn", "cargo --version").unwrap().unwrap();
    assert!(settle(&mut p, |p| !get(p, "exit").is_empty()));
    assert!(get(&mut p, "out").contains("cargo"), "{}", get(&mut p, "out"));
    assert_eq!(get(&mut p, "exit"), "Some(0)");
}

#[test]
fn stdin_reaches_the_program() {
    let e = env();
    let mut p = load(&e, processes(&["sort"]));
    p.run_command("spawn", "sort").unwrap().unwrap();
    p.run_command("stdin", "b\\na\\n").unwrap().unwrap();
    p.run_command("eof", "").unwrap().unwrap();
    assert!(settle(&mut p, |p| !get(p, "exit").is_empty()));
    let out = get(&mut p, "out");
    assert!(out.find('a').unwrap() < out.find('b').unwrap(), "{out}");
}

#[test]
fn kill_ends_the_program() {
    let e = env();
    let mut p = load(&e, processes(&["sort"]));
    p.run_command("spawn", "sort").unwrap().unwrap();
    p.run_command("kill", "").unwrap().unwrap();
    assert!(settle(&mut p, |p| !get(p, "exit").is_empty()));
    assert!(p.run_command("kill", "").unwrap().unwrap_err().contains("Failed"));
}

/// The project of `e`, with `a.txt` and a `.git` folder.
fn with_files(e: &Env) -> PathBuf {
    let project = e.dir.path().join("project");
    std::fs::write(project.join("a.txt"), "hello").unwrap();
    std::fs::create_dir_all(project.join(".git/hooks")).unwrap();
    std::fs::write(project.join(".git/config"), "").unwrap();
    project
}

fn fs(access: &[&str]) -> Permissions {
    Permissions { fs: access.iter().map(|s| s.to_string()).collect(), ..Permissions::default() }
}

#[test]
fn the_project_is_read_only_through_wasi() {
    let e = env();
    let project = with_files(&e);
    let mut read = load(&e, fs(&["project:read"]));
    assert_eq!(read.run_command("fs-read", "/project/a.txt").unwrap(), Ok("hello".into()));
    let mut write = load(&e, fs(&["project:read", "project:write"]));
    for path in ["/project/b.txt", "/project/.git/hooks/pre-commit"] {
        assert!(write.run_command("fs-write", path).unwrap().is_err(), "{path}");
    }
    assert!(!project.join(".git/hooks/pre-commit").exists());
    write.run_command("write", "b.txt").unwrap().unwrap();
    assert!(project.join("b.txt").exists());
}

#[test]
fn no_disk_without_a_permission() {
    let e = env();
    with_files(&e);
    let mut p = load(&e, Permissions::default());
    assert!(p.run_command("fs-read", "/project/a.txt").unwrap().is_err());
}

#[test]
fn the_home_folder_follows_its_permission() {
    let e = env();
    let home = e.dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join("h.txt"), "home").unwrap();
    let with_home = |access: &[&str]| {
        let host = Arc::new(Fake { home: Some(home.clone()), ..Fake::new(Some(e.dir.path().join("project")), true) });
        load_with(&e, fs(access), host)
    };
    let mut read = with_home(&["home:read"]);
    assert_eq!(read.run_command("fs-read", "/home/h.txt").unwrap(), Ok("home".into()));
    assert!(read.run_command("fs-write", "/home/n.txt").unwrap().is_err());
    let mut write = with_home(&["home:write"]);
    write.run_command("fs-write", "/home/n.txt").unwrap().unwrap();
    assert!(home.join("n.txt").exists());
}

/// Where WASI shows `path` with `any:*`: `/disk/c/…` on Windows, `/disk/…` elsewhere.
fn on_disk(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    match text.split_once(":/") {
        Some((drive, rest)) if cfg!(windows) => format!("/disk/{}/{rest}", drive.to_lowercase()),
        _ => format!("/disk{text}"),
    }
}

#[test]
fn all_disks_with_any_read() {
    let e = env();
    let project = with_files(&e);
    let mut p = load(&e, fs(&["any:read"]));
    let a = on_disk(&project.join("a.txt"));
    assert_eq!(p.run_command("fs-read", &a).unwrap(), Ok("hello".into()), "{a}");
    assert!(p.run_command("fs-write", &on_disk(&project.join("c.txt"))).unwrap().is_err());
}

#[test]
fn wasi_sockets_reach_this_computer_only() {
    let e = env();
    let serve = || {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            if let Ok((mut s, _)) = listener.accept() {
                use std::io::Write;
                let _ = s.write_all(b"pong");
            }
        });
        port.to_string()
    };
    let mut none = load(&e, Permissions::default());
    assert!(none.run_command("tcp", &serve()).unwrap().is_err());
    let mut local = load(&e, Permissions { network: vec!["localhost".into()], ..Permissions::default() });
    assert_eq!(local.run_command("tcp", &serve()).unwrap(), Ok("pong".into()));
    assert!(local.run_command("lookup", "example.com").unwrap().is_err(), "no DNS without full access");
}

/// Binding to the wildcard address is let through (every connect does it) but listening there is not.
#[test]
fn wasi_listens_on_this_computer_only() {
    let e = env();
    let mut local = load(&e, Permissions { network: vec!["localhost".into()], ..Permissions::default() });
    assert_eq!(local.run_command("listen", "127.0.0.1:0").unwrap(), Ok("listening".into()));
    assert!(local.run_command("listen", "0.0.0.0:0").unwrap().is_err());
}

fn local() -> Permissions {
    Permissions { network: vec!["localhost".into()], ..Permissions::default() }
}

/// A TCP server on this computer, given each connection.
fn tcp_server(serve: impl Fn(std::net::TcpStream) + Send + 'static) -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for s in listener.incoming().flatten() {
            serve(s);
        }
    });
    port
}

#[test]
fn a_connection_talks_both_ways() {
    use std::io::{Read, Write};
    let e = env();
    let (ended, end) = std::sync::mpsc::channel();
    let port = tcp_server(move |mut s| {
        let mut buf = [0; 64];
        while let Ok(n @ 1..) = s.read(&mut buf) {
            s.write_all(&buf[..n]).unwrap();
        }
        let _ = ended.send(());
    });
    let mut p = load(&e, local());
    p.run_command("connect", &format!("tcp 127.0.0.1 {port}")).unwrap().unwrap();
    p.run_command("send", "hi").unwrap().unwrap();
    assert!(settle(&mut p, |p| get(p, "net") == "hi|"), "{}", get(&mut p, "net"));
    p.run_command("close", "").unwrap().unwrap();
    assert!(end.recv_timeout(std::time::Duration::from_secs(5)).is_ok(), "the server sees the end");
}

#[test]
fn a_connection_needs_its_permission() {
    let e = env();
    let mut p = load(&e, Permissions::default());
    let got = p.run_command("connect", "tcp 127.0.0.1 9").unwrap().unwrap_err();
    assert!(got.contains("Denied") && got.contains("network:localhost"), "{got}");
    let got = p.run_command("connect", "tcp example.invalid 80").unwrap().unwrap_err();
    assert!(got.contains("Denied") && got.contains("network:example.invalid"), "{got}");
}

#[test]
fn the_peer_closing_is_told() {
    let e = env();
    let port = tcp_server(drop);
    let mut p = load(&e, local());
    p.run_command("connect", &format!("tcp 127.0.0.1 {port}")).unwrap().unwrap();
    assert!(settle(&mut p, |p| get(p, "closed") == "1"));
}

#[test]
fn a_stopped_plugin_closes_its_connections() {
    use std::io::Read;
    let e = env();
    let (ended, end) = std::sync::mpsc::channel();
    let port = tcp_server(move |mut s| {
        let _ = s.read_to_end(&mut Vec::new());
        let _ = ended.send(());
    });
    let mut p = load(&e, local());
    p.run_command("connect", &format!("tcp 127.0.0.1 {port}")).unwrap().unwrap();
    drop(p);
    assert!(end.recv_timeout(std::time::Duration::from_secs(2)).is_ok());
}

#[test]
fn udp_datagrams_arrive_one_by_one() {
    let e = env();
    let server = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let mut buf = [0; 16];
        if let Ok((_, from)) = server.recv_from(&mut buf) {
            server.send_to(b"a", from).unwrap();
            server.send_to(b"b", from).unwrap();
        }
    });
    let mut p = load(&e, local());
    p.run_command("connect", &format!("udp 127.0.0.1 {port}")).unwrap().unwrap();
    p.run_command("send", "go").unwrap().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(settle(&mut p, |p| get(p, "net").len() >= 4));
    assert_eq!(get(&mut p, "net"), "a|b|");
}

#[test]
fn sixteen_connections_at_most() {
    let e = env();
    let held = Arc::new(Mutex::new(Vec::new()));
    let keep = held.clone();
    let port = tcp_server(move |s| keep.lock().unwrap().push(s));
    let mut p = load(&e, local());
    for _ in 0..16 {
        p.run_command("connect", &format!("tcp 127.0.0.1 {port}")).unwrap().unwrap();
    }
    let got = p.run_command("connect", &format!("tcp 127.0.0.1 {port}")).unwrap().unwrap_err();
    assert!(got.contains("16"), "{got}");
}

/// Names that lead here in a URL (`2130706433` and `127.1` are 127.0.0.1 to the URL parser) still need `localhost`.
#[test]
fn fetch_reaches_this_computer_only_with_network_localhost_whatever_the_name() {
    let e = env();
    let names = ["2130706433", "127.1", "localhost.", "0x7f.0.0.1"];
    let mut p = load(&e, Permissions { network: names.iter().map(|s| s.to_string()).collect(), ..Permissions::default() });
    for name in names {
        let got = p.run_command("fetch", &format!("https://{name}:9/")).unwrap().unwrap_err();
        assert!(got.contains("Denied") && got.contains("network:localhost"), "{name}: {got}");
    }
}

#[test]
fn what_is_sent_before_close_arrives() {
    use std::io::Read;
    let e = env();
    let (got, read) = std::sync::mpsc::channel();
    let port = tcp_server(move |mut s| {
        // Slow to read: what is sent is still waiting on the plugin's side when it closes.
        std::thread::sleep(std::time::Duration::from_millis(500));
        let mut all = String::new();
        let _ = s.read_to_string(&mut all);
        let _ = got.send(all);
    });
    let mut p = load(&e, local());
    p.run_command("connect", &format!("tcp 127.0.0.1 {port}")).unwrap().unwrap();
    let much = "x".repeat(1 << 20);
    for _ in 0..4 {
        p.run_command("send", &much).unwrap().unwrap();
    }
    p.run_command("send", "QUIT").unwrap().unwrap();
    p.run_command("close", "").unwrap().unwrap();
    let all = read.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
    assert!(all.len() == 4 * much.len() + 4 && all.ends_with("QUIT"), "{} bytes", all.len());
}

/// A closed connection still sending to a peer that does not read keeps its place among the 16.
#[test]
fn closed_connections_still_sending_count() {
    let e = env();
    let held = Arc::new(Mutex::new(Vec::new()));
    let keep = held.clone();
    let port = tcp_server(move |s| keep.lock().unwrap().push(s));
    let mut p = load(&e, local());
    let much = "x".repeat(1 << 20);
    for _ in 0..16 {
        p.run_command("connect", &format!("tcp 127.0.0.1 {port}")).unwrap().unwrap();
        for _ in 0..4 {
            p.run_command("send", &much).unwrap().unwrap();
        }
        p.run_command("close", "").unwrap().unwrap();
    }
    let got = p.run_command("connect", &format!("tcp 127.0.0.1 {port}")).unwrap().unwrap_err();
    assert!(got.contains("16"), "{got}");
}

#[test]
fn http_reaches_this_computer_only_with_network_localhost() {
    let e = env();
    let fetch = |p: &mut Plugin, url: &str| p.run_command("fetch", url).unwrap();
    let mut none = load(&e, Permissions::default());
    let got = fetch(&mut none, "http://127.0.0.1:9/").unwrap_err();
    assert!(got.contains("Denied") && got.contains("network:localhost"), "{got}");
    let mut local = load(&e, Permissions { network: vec!["localhost".into()], ..Permissions::default() });
    for url in ["http://localhost:9/x", "http://127.0.0.1:9/", "http://[::1]:9/"] {
        assert!(!fetch(&mut local, url).unwrap_err().contains("Denied"), "{url}");
    }
    assert!(fetch(&mut local, "http://example.com/").unwrap_err().contains("Denied"));
    let mut full = load(&e, Permissions { full: true, ..Permissions::default() });
    assert!(!fetch(&mut full, "http://example.com/").unwrap_err().contains("Denied"));
}

#[test]
fn a_picked_program_runs_without_process_permission() {
    let e = env();
    let mut p = load(&e, Permissions::default());
    let tool = p.run_command("pick-program", "").unwrap().unwrap();
    let tool = tool.trim_start_matches("Some(\"").trim_end_matches("\")").replace("\\\\", "\\");
    p.run_command("spawn", &format!("{tool} --version")).unwrap().unwrap();
    assert!(settle(&mut p, |p| get(p, "exit") == "Some(0)"));
    assert!(p.run_command("spawn", "git --version").unwrap().unwrap_err().contains("Denied"));
}

#[test]
fn no_background_program_in_restricted_mode() {
    let e = env();
    let mut p = load_in(&e, Permissions { full: true, ..Permissions::default() }, false);
    let got = p.run_command("spawn", "cargo --version").unwrap().unwrap_err();
    assert!(got.contains("Denied") && !got.contains("process:"), "{got}");
}

#[test]
fn a_crash_while_receiving_output_stops_the_plugin() {
    let e = env();
    let mut p = load(&e, processes(&["cargo"]));
    p.run_command("spawn", "cargo panic").unwrap().unwrap();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let crashed = loop {
        match p.deliver() {
            Err(e) => break e,
            Ok(()) if std::time::Instant::now() < end => std::thread::sleep(std::time::Duration::from_millis(20)),
            Ok(()) => panic!("no output reached the plugin"),
        }
    };
    assert!(matches!(crashed, PluginError::Trap(_)), "{crashed:?}");
    assert!(matches!(p.run_command("echo", "x"), Err(PluginError::Stopped)));
}

#[test]
fn at_most_16_programs_at_once() {
    let e = env();
    let mut p = load(&e, processes(&["sort"]));
    for _ in 0..16 {
        p.run_command("spawn", "sort").unwrap().unwrap();
    }
    assert!(p.run_command("spawn", "sort").unwrap().unwrap_err().contains("Failed"));
}

#[test]
fn only_full_access_sets_a_program_s_environment() {
    let e = env();
    let mut p = load(&e, processes(&["cargo"]));
    assert!(p.run_command("spawn-env", "cargo").unwrap().unwrap_err().contains("Denied"));
    let mut p = load(&e, Permissions { full: true, ..Permissions::default() });
    assert!(p.run_command("spawn-env", "cargo").unwrap().is_ok());
}

#[test]
fn a_program_that_never_reads_does_not_block_the_plugin() {
    let e = env();
    let mut p = load(&e, processes(&["ping"]));
    p.run_command("spawn", "ping -n 30 127.0.0.1").unwrap().unwrap();
    let chunk = "x".repeat(64 << 10);
    let start = std::time::Instant::now();
    let refused = (0..64).any(|_| p.run_command("stdin", &chunk).unwrap().is_err());
    assert!(refused && start.elapsed() < std::time::Duration::from_secs(5), "refused: {refused}, after {:?}", start.elapsed());
}

#[test]
fn a_write_larger_than_1_mib_is_refused() {
    let e = env();
    let mut p = load(&e, processes(&["sort"]));
    p.run_command("spawn", "sort").unwrap().unwrap();
    assert!(p.run_command("stdin", &"x".repeat((1 << 20) + 1)).unwrap().unwrap_err().contains("Failed"));
    assert!(p.run_command("stdin", "fine").unwrap().is_ok());
}

/// The file dialog opens on a user's action only: never from an event or a timer, in a loop.
#[test]
fn a_program_is_picked_only_during_a_user_action() {
    let e = env();
    let host = Arc::new(Fake::new(Some(e.dir.path().join("project")), true));
    let mut p = load_with(&e, Permissions::default(), host.clone());
    p.inbox().event("pick-program", "");
    p.deliver().unwrap();
    assert!(host.picked.lock().unwrap().is_empty(), "no dialog from an event");
    assert_eq!(get(&mut p, "picked"), "None");
    // A panel's own `open`: not the user's action either.
    assert_eq!(p.panel_message("v", "pick-program", false).unwrap().as_deref(), Some("None"));
    assert!(host.picked.lock().unwrap().is_empty(), "no dialog when a panel opens");
    assert_ne!(p.panel_message("v", "pick-program", true).unwrap().as_deref(), Some("None"));
}

#[test]
fn a_picked_program_inside_the_project_or_an_interpreter_needs_full_access() {
    let e = env();
    let inside = e.dir.path().join("project/tool.exe");
    // Runners that take code in their arguments, whatever their version suffix.
    let others = ["python.exe", "python3.12.exe", "java.exe", "git.exe", "dotnet.exe", "Node-22.exe"].map(|n| e.dir.path().join(n));
    for copy in std::iter::once(&inside).chain(&others) {
        std::fs::copy(env!("CARGO"), copy).unwrap();
    }
    let host = Arc::new(Fake::new(Some(e.dir.path().join("project")), true));
    host.picked.lock().unwrap().extend(std::iter::once(inside.clone()).chain(others.iter().cloned()));
    let mut p = load_with(&e, Permissions::default(), host);
    for program in std::iter::once(&inside).chain(&others) {
        let got = p.run_command("spawn", &format!("{} --version", program.display())).unwrap().unwrap_err();
        assert!(got.contains("Denied"), "{}: {got}", program.display());
    }
}

#[test]
fn editor_reads_the_active_document() {
    let e = env();
    let mut p = load(&e, Permissions { editor: true, ..Permissions::default() });
    assert_eq!(p.run_command("context", "").unwrap().unwrap(), "None None");
    let mut p = load(&e, Permissions::default());
    assert!(p.run_command("context", "").unwrap().unwrap_err().contains("Denied"));
}

fn fake(e: &Env, trusted: bool) -> Arc<Fake> {
    Arc::new(Fake::new(Some(e.dir.path().join("project")), trusted))
}

#[test]
fn open_file_needs_editor_and_stays_in_the_project() {
    let e = env();
    let host = fake(&e, false);
    let mut p = load_with(&e, Permissions::default(), host.clone());
    let refused = p.run_command("open", "inside.txt 3 4").unwrap().unwrap_err();
    assert!(refused.contains("Denied(\"editor\")"), "{refused}");
    let mut p = load_with(&e, Permissions { editor: true, ..Permissions::default() }, host.clone());
    p.run_command("open", "inside.txt 3 4").unwrap().unwrap();
    assert_eq!(*host.opened.lock().unwrap(), [(e.dir.path().join("project").join("inside.txt"), 3, 4)]);
    for outside in ["../outside.txt 0 0", "C:/Windows/win.ini 0 0"] {
        assert!(p.run_command("open", outside).unwrap().unwrap_err().contains("Denied"), "{outside}");
    }
    assert!(p.run_command("open", "absent.txt 0 0").unwrap().unwrap_err().contains("Failed"));
    // Reading is harmless: `.git/config` opens, unlike a write there.
    std::fs::create_dir_all(e.dir.path().join("project/.git")).unwrap();
    std::fs::write(e.dir.path().join("project/.git/config"), "").unwrap();
    p.run_command("open", ".git/config 0 0").unwrap().unwrap();
    assert_eq!(host.opened.lock().unwrap().len(), 2);
}

#[test]
fn ask_takes_one_or_two_buttons() {
    let e = env();
    let host = fake(&e, false);
    let mut p = load_with(&e, Permissions::default(), host.clone());
    assert!(p.run_command("ask", "a,b,c").unwrap().unwrap_err().contains("Failed"));
    assert!(host.asked.lock().unwrap().is_empty());
    assert_eq!(p.run_command("ask", "a,b").unwrap().unwrap(), "Some(1)");
    assert_eq!(*host.asked.lock().unwrap(), ["Sure? a/b"]);
    assert_eq!(p.run_command("prompt", "Name").unwrap().unwrap(), "Some(\"Name hint initial\")");
    assert_eq!(p.denied(), 0);
}

#[test]
fn a_plugin_reads_its_own_settings() {
    let e = env();
    let mut p = load(&e, Permissions::default());
    assert_eq!(p.run_command("setting", "port").unwrap().unwrap(), "Some(\"8080\")");
    assert_eq!(p.run_command("setting", "unknown").unwrap().unwrap(), "None");
}

#[test]
fn status_needs_its_permission_and_its_own_command() {
    let e = env();
    let host = fake(&e, false);
    let mut p = load_with(&e, Permissions::default(), host.clone());
    for (command, args) in [("status", "a hi"), ("unstatus", "a")] {
        assert!(p.run_command(command, args).unwrap().unwrap_err().contains("status-bar"), "{command}");
    }
    let mut p = load_with(&e, Permissions { status_bar: true, ..Permissions::default() }, host.clone());
    for other in ["seoloon.other.cmd", "test.fixture2.cmd", "problems"] {
        assert!(p.run_command("status", &format!("a hi {other}")).unwrap().unwrap_err().contains("Denied"), "{other}");
    }
    assert!(host.status.lock().unwrap().is_empty());
    p.run_command("status", "a hi test.fixture.cmd").unwrap().unwrap();
    p.run_command("status", &format!("b {}", "é".repeat(100))).unwrap().unwrap();
    {
        let shown = host.status.lock().unwrap();
        assert_eq!((shown[0].text.as_str(), shown[0].tooltip.as_deref(), shown[0].command.as_deref()), ("hi", Some("tip"), Some("test.fixture.cmd")));
        assert_eq!(shown[1].text, format!("{}…", "é".repeat(63)));
    }
    p.run_command("unstatus", "a").unwrap().unwrap();
    assert_eq!(host.status.lock().unwrap().len(), 1);
}

#[test]
fn diagnostics_need_their_permission_and_stay_in_the_project() {
    let e = env();
    let host = fake(&e, false);
    let mut p = load_with(&e, Permissions::default(), host.clone());
    for (command, args) in [("diag", "inside.txt 1"), ("undiag", "")] {
        assert!(p.run_command(command, args).unwrap().unwrap_err().contains("Denied(\"diagnostics\")"), "{command}");
    }
    let mut p = load_with(&e, Permissions { diagnostics: true, ..Permissions::default() }, host.clone());
    for outside in ["../outside.txt 1", "C:/Windows/win.ini 1", "../outside.txt 0"] {
        assert!(p.run_command("diag", outside).unwrap().unwrap_err().contains("Denied"), "{outside}");
    }
    assert!(p.run_command("diag", "inside.txt 1001").unwrap().unwrap_err().contains("Failed"));
    assert!(p.run_command("diag", "absent.txt 1").unwrap().unwrap_err().contains("Failed"));
    p.run_command("diag", "inside.txt 2").unwrap().unwrap();
    // A deleted file's problems can still be cleared.
    p.run_command("diag", "absent.txt 0").unwrap().unwrap();
    let got = host.diagnostics.lock().unwrap();
    assert_eq!(got[0].0, e.dir.path().join("project").join("inside.txt"));
    assert!(got[0].1.len() == 2 && got[0].1.iter().all(|d| d.severity == Severity::Error && d.message == "boom"));
    assert!(got.len() == 2 && got[1].1.is_empty());
}

/// A folder of the project that is a link out of it: nothing is opened there.
#[test]
fn open_file_does_not_follow_a_link_out_of_the_project() {
    let e = env();
    let (target, link) = (e.dir.path().join("elsewhere"), e.dir.path().join("project/link"));
    std::fs::create_dir_all(&target).unwrap();
    std::fs::write(target.join("key.txt"), "secret").unwrap();
    #[cfg(windows)]
    assert!(std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(link.as_os_str().to_string_lossy().replace('/', "\\")).arg(&target).output().unwrap().status.success());
    #[cfg(unix)]
    std::os::unix::fs::symlink(&target, &link).unwrap();
    let host = fake(&e, false);
    let mut p = load_with(&e, Permissions { editor: true, ..Permissions::default() }, host.clone());
    let got = p.run_command("open", "link/key.txt 0 0").unwrap();
    assert!(got.clone().is_err_and(|e| e.contains("Denied")), "{got:?}");
    assert!(host.opened.lock().unwrap().is_empty());
}

#[test]
fn git_needs_its_permission_and_a_trusted_project() {
    let e = env();
    let git = || Permissions { git: true, ..Permissions::default() };
    let refused = |p: &mut Plugin| p.run_command("git", "--version").unwrap().unwrap_err();
    assert!(refused(&mut load(&e, processes(&["git"]))).contains("Denied(\"git\")"));
    assert!(refused(&mut load_in(&e, git(), false)).contains("Denied"));
    if std::process::Command::new("git").arg("--version").output().is_err() {
        eprintln!("git is not on the PATH: not run");
        return;
    }
    let mut p = load(&e, git());
    assert!(p.run_command("git", "--version").unwrap().unwrap().contains("git version"));
    p.run_command("git", "init -q").unwrap().unwrap();
    assert!(e.dir.path().join("project/.git").is_dir(), "runs at the project's root");
}

#[test]
fn a_plugin_types_only_in_its_own_terminals() {
    let e = env();
    let host = fake(&e, true);
    let mut p = load_with(&e, processes(&["cargo"]), host.clone());
    p.run_command("term", "cargo").unwrap().unwrap();
    assert!(p.run_command("type", "hi").unwrap().unwrap_err().contains("Denied(\"terminal\")"));
    assert!(p.run_command("term", "other").unwrap().unwrap_err().contains("Denied"));
    // A new instance: the terminals of the one before are not its own, whatever the id it kept.
    let mut p = load_with(&e, Permissions { terminal: true, ..processes(&["cargo"]) }, host.clone());
    assert!(p.run_command("type", "hi").unwrap().unwrap_err().contains("Failed"));
    assert!(host.sent.lock().unwrap().is_empty());
    let id: u32 = p.run_command("term", "cargo").unwrap().unwrap().parse().unwrap();
    p.run_command("type", "hi").unwrap().unwrap();
    assert_eq!(*host.sent.lock().unwrap(), [(id, "hi".to_string())]);
    for _ in 1..16 {
        p.run_command("term", "cargo").unwrap().unwrap();
    }
    assert!(p.run_command("term", "cargo").unwrap().unwrap_err().contains("16"));
    // The user closed one: its place is free.
    host.terminals.lock().unwrap().retain(|t| *t != id);
    p.run_command("term", "cargo").unwrap().unwrap();
    // The project is no longer trusted: neither the terminals already open nor new ones.
    host.trusted.store(false, Ordering::Relaxed);
    let sent = host.sent.lock().unwrap().len();
    for (command, args) in [("type", "hi"), ("term", "cargo")] {
        assert!(p.run_command(command, args).unwrap().unwrap_err().contains("Denied"), "{command}");
    }
    assert_eq!(host.sent.lock().unwrap().len(), sent);
}

/// The user turned it off: the program it waits for ends, and its call with it.
#[test]
fn a_withdrawn_plugin_stops_in_the_middle_of_a_call() {
    let e = env();
    let host = fake(&e, true);
    let (program, line) = if cfg!(windows) { ("ping", "ping -n 9 127.0.0.1") } else { ("sleep", "sleep 8") };
    let mut p = load_with(&e, processes(&[program]), host.clone());
    let start = std::time::Instant::now();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(500));
        host.withdrawn.store(true, Ordering::Relaxed);
    });
    assert!(matches!(p.run_command("run-line", line), Err(PluginError::Stopped)));
    assert!(start.elapsed() < std::time::Duration::from_secs(5), "{:?}", start.elapsed());
}

/// Editors and problems are kept by path: another spelling of it would open the file twice.
#[cfg(windows)]
#[test]
fn a_file_is_named_as_it_is_on_disk() {
    let e = env();
    std::fs::write(e.dir.path().join("project/Main.rs"), "").unwrap();
    let host = fake(&e, true);
    let mut p = load_with(&e, Permissions { editor: true, ..Permissions::default() }, host.clone());
    p.run_command("open", "MAIN.RS").unwrap().unwrap();
    assert_eq!(host.opened.lock().unwrap()[0].0, e.dir.path().join("project/Main.rs"));
}

/// `ls` is installed (a copy of cargo), `dap` is declared only.
fn with_tools(e: &Env, trusted: bool) -> Arc<Fake> {
    let ls = e.dir.path().join(format!("ls-tool{}", std::env::consts::EXE_SUFFIX));
    if !ls.exists() {
        std::fs::copy(env!("CARGO"), &ls).unwrap();
    }
    let host = Arc::new(Fake::new(Some(e.dir.path().join("project")), trusted));
    host.tools.lock().unwrap().extend([("ls".to_string(), Some(ls)), ("dap".to_string(), None)]);
    host
}

fn tools() -> Permissions {
    Permissions { tools: true, ..Permissions::default() }
}

#[test]
fn a_tool_runs_only_with_the_permission_in_a_trusted_project() {
    let e = env();
    let out = |p: &mut Plugin, command: &str, args: &str| format!("{:?}", p.run_command(command, args).unwrap());
    let mut p = load_with(&e, tools(), with_tools(&e, true));
    for command in ["run-line", "spawn", "term", "terminal"] {
        let done = out(&mut p, command, "ls");
        assert!(done.starts_with("Ok"), "{command} {done}");
    }
    assert!(out(&mut p, "tool-path", "ls").contains("ls-tool"));
    assert!(out(&mut p, "tool-path", "dap").contains("None"));
    assert!(out(&mut p, "run-line", "dap").contains("not installed"));

    let mut p = load_with(&e, processes(&["ls"]), with_tools(&e, true));
    for command in ["run-line", "spawn", "install-tool"] {
        let done = out(&mut p, command, "ls");
        assert!(done.contains("Denied(\\\"tools\\\")") || done.contains("Denied(\"tools\")"), "{command} {done}");
    }
    assert!(out(&mut p, "tool-path", "ls").contains("None"));

    let host = with_tools(&e, false);
    let mut p = load_with(&e, tools(), host.clone());
    for command in ["run-line", "spawn", "install-tool"] {
        let done = out(&mut p, command, "ls");
        assert!(done.contains("Denied"), "{command} {done}");
    }
    assert!(host.installs.lock().unwrap().is_empty());
}

#[test]
fn only_a_users_action_lets_an_install_ask_again() {
    let e = env();
    let host = with_tools(&e, true);
    let mut p = load_with(&e, tools(), host.clone());
    p.run_command("install-tool", "dap").unwrap().unwrap();
    p.on_event("install-tool", "dap").unwrap();
    assert_eq!(*host.installs.lock().unwrap(), [("dap".to_string(), true), ("dap".to_string(), false)]);
}
