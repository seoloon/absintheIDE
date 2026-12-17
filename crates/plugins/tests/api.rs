//! What the contributions and the host offer beyond files and programs.
mod common;

use std::sync::{Arc, Mutex};

use absinthe_plugins::contributions::merge;
use absinthe_plugins::host::{Host, TextEdit};
use absinthe_plugins::manifest::{Permissions, parse};

#[derive(Default)]
struct Recorder(Mutex<Vec<String>>);

impl Host for Recorder {
    fn project_root(&self) -> Option<std::path::PathBuf> {
        Some(std::env::temp_dir())
    }
    fn trusted(&self) -> bool {
        true
    }
    fn active_document(&self) -> Option<String> {
        Some("src/a.rs".into())
    }
    fn selection(&self) -> Option<String> {
        Some("chosen".into())
    }
    fn apply_edits(&self, path: &str, edits: Vec<TextEdit>) -> Result<(), String> {
        self.0.lock().unwrap().push(format!("edit {path} {}", edits[0].text));
        Ok(())
    }
    fn open_terminal(&self, program: &str, args: &[String]) -> Result<(), String> {
        self.0.lock().unwrap().push(format!("terminal {program} {args:?}"));
        Ok(())
    }
    fn pick(&self, _plugin: &str, _title: &str, items: &[String]) -> Option<u32> {
        // Slower than a command may run: time spent in the IDE does not count against the plugin.
        std::thread::sleep(std::time::Duration::from_secs(7));
        Some(items.len() as u32 - 1)
    }
    fn post_to_panel(&self, _plugin: &str, panel: &str, message: &str) {
        self.0.lock().unwrap().push(format!("panel {panel} {message}"));
    }
}

#[test]
fn documents_terminal_panels_events_and_a_slow_pick() {
    let dir = tempfile::tempdir().unwrap();
    let host = Arc::new(Recorder::default());
    let granted = Permissions { documents: vec!["read".into(), "write".into()], process: vec!["cargo".into()], ..Permissions::default() };
    let mut p = common::runtime().load("test.fixture", common::wasm(), granted, dir.path(), host.clone()).unwrap();
    assert_eq!(p.run_command("context", "").unwrap(), Ok("src/a.rs chosen".into()));
    p.run_command("edit", "src/a.rs").unwrap().unwrap();
    p.run_command("terminal", "cargo").unwrap().unwrap();
    p.run_command("post", "view").unwrap().unwrap();
    assert!(p.run_command("terminal", "git").unwrap().unwrap_err().contains("Denied"));
    assert_eq!(p.run_command("pick", "").unwrap(), Ok("Some(1)".into()));
    p.on_event("document-saved", "src/a.rs").unwrap();
    assert_eq!(p.panel_message("view", "hi", true).unwrap(), Some("view:hi".into()));
    let seen = host.0.lock().unwrap().join("\n");
    for expected in ["edit src/a.rs replaced", "terminal cargo [\"--version\"]", "panel view ping", "panel events document-saved src/a.rs"] {
        assert!(seen.contains(expected), "{expected} missing from {seen}");
    }
}

#[test]
fn editing_needs_the_write_permission() {
    let dir = tempfile::tempdir().unwrap();
    let granted = Permissions { documents: vec!["read".into()], ..Permissions::default() };
    let mut p = common::runtime().load("test.fixture", common::wasm(), granted, dir.path(), Arc::new(Recorder::default())).unwrap();
    assert!(p.run_command("edit", "src/a.rs").unwrap().unwrap_err().contains("Denied"));
}

const FULL: &str = r#"
id = "a.b"
name = "n"
version = "1.0.0"
publisher = "p"
api = "^1.0"
wasm = "p.wasm"
activation = ["language:lua"]

[contributes]
commands = [{ id = "a.b.go", title = "Go", wasm = true }]
keybindings = [{ command = "a.b.go", key = "F6" }]
menus = [{ where = "editor", command = "a.b.go", when = "language:lua" }]
snippets = [{ language = "lua", path = "s.json" }]
panels = [{ id = "view", title = "View", entry = "panels/view/index.html" }]
languages = "l.toml"
"#;

#[test]
fn keybindings_menus_snippets_panels_and_highlighting_are_merged() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("s.json"), r#"{"Fn": {"prefix": "fn", "body": ["function ${1:name}()", "end"], "description": "A function"}}"#).unwrap();
    std::fs::write(dir.path().join("l.toml"), "[[language]]\nid=\"lua\"\nextensions=[\"lua\"]\nhighlight=\"lua\"\nname=\"Lua\"\ncomment=\"--\"\nicon=\"file-code\"\ntab_size=4\nhard_tabs=true\n").unwrap();
    let m = parse(FULL).unwrap();
    let merged = merge(&[(&m, dir.path())]);
    assert!(merged.problems.is_empty(), "{:?}", merged.problems);
    assert_eq!((merged.keybindings.len(), merged.menus.len(), merged.panels.len()), (1, 1, 1));
    assert_eq!((merged.snippets[0].prefix.as_str(), merged.snippets[0].body.as_str()), ("fn", "function ${1:name}()\nend"));
    let l = &merged.langs[0];
    assert_eq!((l.tab_size, l.hard_tabs, l.icon.as_deref()), (Some(4), true, Some("file-code")));
    assert_eq!((l.highlight.as_deref(), l.extensions[0].as_str(), l.name.as_deref(), l.comment.as_deref()), (Some("lua"), "lua", Some("Lua"), Some("--")));
}

#[test]
fn a_menu_or_key_only_targets_its_own_plugin() {
    for bad in [FULL.replace("command = \"a.b.go\", key", "command = \"save\", key"), FULL.replace("command = \"a.b.go\", when", "command = \"other.x.go\", when"), FULL.replace("where = \"editor\"", "where = \"desktop\""), FULL.replace("panels/view/index.html", "../x.html")] {
        assert!(parse(&bad).is_err(), "{bad}");
    }
}

#[test]
fn events_reach_only_what_asked_for_them() {
    let m = parse(FULL).unwrap();
    assert!(m.wants_event(Some("lua"), "a.lua"));
    assert!(!m.wants_event(Some("rust"), "a.rs"));
}
