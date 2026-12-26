use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use absinthe_plugins::contributions::merge;
use absinthe_plugins::host::{Diagnostic, Host, Runtime, StatusItem};
use absinthe_plugins::store::{Store, pack};

fn examples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugins")
}

fn build(name: &'static str, crate_name: &str) -> (&'static str, PathBuf) {
    let dir = examples().join(name);
    let target = std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| dir.join("target"), |t| PathBuf::from(t).join("wasm-example").join(name));
    let status = std::process::Command::new(env!("CARGO")).args(["build", "--release", "--target", "wasm32-wasip2"]).current_dir(&dir).env("CARGO_TARGET_DIR", &target).status().unwrap();
    assert!(status.success(), "{name}");
    (name, target.join(format!("wasm32-wasip2/release/{crate_name}.wasm")))
}

struct OneDocument(PathBuf);
impl Host for OneDocument {
    fn project_root(&self) -> Option<PathBuf> {
        Some(self.0.clone())
    }
    fn document_text(&self, path: &Path) -> Result<String, String> {
        std::fs::read_to_string(path).map_err(|e| e.to_string())
    }
}

/// The window Runner shows itself in: its port is `port`, the first button of a question is pressed.
#[derive(Default)]
struct Window {
    root: PathBuf,
    port: String,
    said: Mutex<Vec<String>>,
}
impl Window {
    fn say(&self, what: String) {
        self.said.lock().unwrap().push(what);
    }
}
impl Host for Window {
    fn project_root(&self) -> Option<PathBuf> {
        Some(self.root.clone())
    }
    fn setting(&self, _plugin: &str, id: &str) -> Option<String> {
        (id == "port").then(|| self.port.clone())
    }
    fn set_status(&self, _plugin: &str, item: StatusItem) -> Result<(), String> {
        self.say(format!("status {}", item.text));
        Ok(())
    }
    fn clear_status(&self, _plugin: &str, _id: &str) {
        self.say("no status".into());
    }
    fn publish_diagnostics(&self, _plugin: &str, path: &Path, list: Vec<Diagnostic>) {
        let problems: Vec<String> = list.iter().map(|d| format!("{}:{}", d.start_line, d.message)).collect();
        self.say(format!("{} {}", path.file_name().unwrap().display(), problems.join(", ")));
    }
    fn ask(&self, _plugin: &str, message: &str, _buttons: &[String]) -> Option<u32> {
        self.say(format!("ask {message}"));
        Some(0)
    }
    fn open_file(&self, _plugin: &str, path: &Path, line: u32, _character: u32) -> Result<(), String> {
        self.say(format!("open {}:{line}", path.file_name().unwrap().display()));
        Ok(())
    }
}

#[test]
fn every_example_packs_installs_and_works() {
    let built = [build("word-count", "word_count"), build("notes-panel", "notes_panel"), build("runner", "runner")];

    let t = tempfile::tempdir().unwrap();
    let store = Store::new(t.path().join("plugins"));
    for name in ["night-theme", "lua-language", "word-count", "notes-panel", "runner"] {
        let source = t.path().join(name);
        std::fs::create_dir_all(&source).unwrap();
        for file in ["absinthe-plugin.toml", "icon.svg", "README.md", "languages.toml", "snippets/lua.json", "themes/night.json", "panel/index.html", "panel/panel.js"] {
            if examples().join(name).join(file).is_file() {
                std::fs::create_dir_all(source.join(file).parent().unwrap()).unwrap();
                std::fs::copy(examples().join(name).join(file), source.join(file)).unwrap();
            }
        }
        if let Some(wasm) = built.iter().find(|(n, _)| *n == name) {
            std::fs::copy(&wasm.1, source.join("plugin.wasm")).unwrap();
        }
        let package = t.path().join(format!("{name}.absplugin"));
        pack(&source, &package).unwrap();
        let shown = store.plan(&package).unwrap().new_permissions;
        store.install(&package, &shown, &shown).unwrap();
    }
    let installed = store.list();
    let merged = merge(&installed.iter().map(|i| (&i.manifest, i.dir.as_path())).collect::<Vec<_>>());
    assert!(merged.problems.is_empty(), "{:?}", merged.problems);
    assert_eq!((merged.themes.len(), merged.commands.len(), merged.languages.len(), merged.panels.len()), (1, 5, 1, 1));
    assert_eq!(merged.stacks.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["lua"]);
    // Its server is the tool it declares, for this system.
    assert!(merged.languages[0].item.contains("tool:seoloon.lua/lua-language-server"), "{}", merged.languages[0].item);
    let lua = installed.iter().find(|i| i.manifest.id == "seoloon.lua").unwrap();
    assert!(lua.manifest.tools[0].platforms.contains_key(absinthe_plugins::manifest::platform()));

    std::fs::write(t.path().join("a.txt"), "one two\nthree").unwrap();
    let counter = installed.iter().find(|i| i.manifest.id == "seoloon.word-count").unwrap();
    let mut plugin = Runtime::new()
        .unwrap()
        .load("seoloon.word-count", &counter.dir.join("plugin.wasm"), counter.granted(), t.path(), Arc::new(OneDocument(t.path().into())))
        .unwrap();
    assert_eq!(plugin.run_command("count", r#"{"file":"a.txt"}"#).unwrap(), Ok("3 words, 2 lines".into()));

    let runner = installed.iter().find(|i| i.manifest.id == "seoloon.runner").unwrap();
    let mut plugin = Runtime::new().unwrap().load("seoloon.runner", &runner.dir.join("plugin.wasm"), runner.granted(), t.path(), Arc::new(OneDocument(t.path().into()))).unwrap();
    assert_eq!(plugin.run_command("stop", "{}").unwrap(), Ok("Nothing is running.".into()));
    assert_eq!(plugin.run_command("run", "{}").unwrap(), Ok("Cancelled.".into()));
    assert!(runner.manifest.permissions.allows_local());
    assert_eq!(runner.manifest.setting_value(&runner.settings, "port").as_deref(), Some("30120"));

    // A server that says two errors, the first in two pieces, then leaves.
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let window = Arc::new(Window { root: t.path().into(), port: server.local_addr().unwrap().port().to_string(), ..Window::default() });
    std::thread::spawn(move || {
        use std::io::Write;
        let (mut s, _) = server.accept().unwrap();
        for piece in ["ready\nERROR a.t", "xt:2 boom\nERROR a.txt:1 bang\n"] {
            s.write_all(piece.as_bytes()).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
    });
    let mut plugin = Runtime::new().unwrap().load("seoloon.runner", &runner.dir.join("plugin.wasm"), runner.granted(), t.path(), window.clone()).unwrap();
    assert_eq!(plugin.run_command("connect", "{}").unwrap(), Ok(format!("Connected to port {}", window.port)));
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !window.said.lock().unwrap().contains(&"no status".to_string()) && std::time::Instant::now() < until {
        plugin.deliver().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let said = window.said.lock().unwrap().clone();
    assert_eq!(said, [&format!("status Runner: {}", window.port), "a.txt 1:boom", "ask a.txt:2: boom", "open a.txt:1", "a.txt 1:boom, 0:bang", "no status"]);
}
