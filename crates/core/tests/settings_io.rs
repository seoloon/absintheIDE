use absinthe_core::persist::Store;
use absinthe_core::settings::{Settings, Theme};
use absinthe_core::settings_io::{ImportError, Sources, apply, export, preview, undo};

const ALL: [&str; 7] = ["settings", "keybindings", "languages", "agents", "mcp", "layouts", "plugins"];

struct Env {
    _dir: tempfile::TempDir,
    sources: Sources,
}

fn env() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let sources = Sources { data: dir.path().join("data"), config: dir.path().join("config") };
    std::fs::create_dir_all(&sources.data).unwrap();
    std::fs::create_dir_all(&sources.config).unwrap();
    Env { _dir: dir, sources }
}

fn read(p: std::path::PathBuf) -> String {
    std::fs::read_to_string(p).unwrap_or_default()
}

#[test]
fn export_then_import_then_undo() {
    let (a, b) = (env(), env());
    Store::new(a.sources.data.clone()).save_settings(&Settings { theme: Theme::Light, ..Settings::default() }).unwrap();
    std::fs::write(a.sources.config.join("keybindings.json"), "{\"save\": \"Ctrl+S\"}").unwrap();
    std::fs::write(b.sources.config.join("keybindings.json"), "{}").unwrap();
    let file = export(&a.sources, "1.0.0", &ALL, None).to_json();

    assert_eq!(preview(&file).unwrap().parts, ["keybindings", "settings"]);
    apply(&b.sources, &file, &ALL).unwrap();
    assert_eq!(Store::new(b.sources.data.clone()).load_settings().theme, Theme::Light);
    assert!(read(b.sources.config.join("keybindings.json")).contains("Ctrl+S"));

    undo(&b.sources).unwrap();
    assert!(!b.sources.data.join("settings.json").exists(), "a file the import created is removed");
    assert_eq!(read(b.sources.config.join("keybindings.json")), "{}");
}

#[test]
fn a_newer_or_corrupt_file_changes_nothing() {
    let e = env();
    std::fs::write(e.sources.config.join("keybindings.json"), "{}").unwrap();
    for (file, want) in [
        (&br#"{"format":"absinthe-settings","version":99,"files":{}}"#[..], ImportError::TooNew),
        (b"{\"format\":\"absinthe-settings\",\"ver", ImportError::Corrupt),
        (br#"{"format":"other","version":1,"files":{}}"#, ImportError::NotASettingsFile),
        (br#"{"format":"absinthe-settings","version":1,"files":{"settings.json":"[1","keybindings.json":"{\"a\":\"b\"}"}}"#, ImportError::Corrupt),
        (br#"{"format":"absinthe-settings","version":1,"files":{"../evil.txt":"x"}}"#, ImportError::NotASettingsFile),
    ] {
        assert_eq!(apply(&e.sources, file, &ALL), Err(want));
    }
    assert_eq!(read(e.sources.config.join("keybindings.json")), "{}");
}

#[test]
fn a_file_with_a_literal_secret_is_not_exported() {
    let e = env();
    std::fs::write(e.sources.config.join("mcp.toml"), "env = { T = \"ghp_abcdefghijklmnopqrstuvwxyz0123456789\" }").unwrap();
    std::fs::write(e.sources.config.join("agents.toml"), "token = { secret = \"mcp:x\" }").unwrap();
    let out = export(&e.sources, "1.0.0", &ALL, None);
    assert_eq!(out.skipped, ["mcp.toml"]);
    assert!(!String::from_utf8(out.to_json()).unwrap().contains("ghp_"));
    assert!(out.files.contains_key("agents.toml"), "a reference to the keychain is not a secret");
}

#[test]
fn unknown_fields_survive_a_save() {
    let e = env();
    std::fs::write(e.sources.data.join("settings.json"), r#"{"theme":"light","fromTheFuture":{"x":1}}"#).unwrap();
    let store = Store::new(e.sources.data.clone());
    let s = store.load_settings();
    store.save_settings(&s).unwrap();
    let written = read(e.sources.data.join("settings.json"));
    assert!(written.contains("fromTheFuture") && written.contains("\"version\": 1"), "{written}");
}

#[test]
fn only_the_chosen_parts_leave_and_arrive() {
    let (a, b) = (env(), env());
    Store::new(a.sources.data.clone()).save_settings(&Settings::default()).unwrap();
    std::fs::write(a.sources.config.join("keybindings.json"), "{}").unwrap();
    std::fs::create_dir_all(a.sources.data.join("workbench")).unwrap();
    std::fs::write(a.sources.data.join("workbench/0a1b.json"), r#"{"version":1,"windows":[]}"#).unwrap();
    let list = r#"[{"id":"a.b","version":"1.0.0","origin":null}]"#;
    let file = export(&a.sources, "1.0.0", &["layouts", "plugins", "keybindings"], Some(list.into())).to_json();
    let seen = preview(&file).unwrap();
    assert_eq!(seen.parts, ["keybindings", "layouts", "plugins"]);
    assert_eq!(seen.plugins[0].id, "a.b");

    apply(&b.sources, &file, &["layouts", "plugins"]).unwrap();
    assert!(b.sources.data.join("workbench/0a1b.json").exists());
    assert!(!b.sources.config.join("keybindings.json").exists(), "not chosen");
    assert!(!b.sources.config.join("plugins.json").exists(), "a list to read, never a file to write");
    undo(&b.sources).unwrap();
    assert!(!b.sources.data.join("workbench/0a1b.json").exists());
}

#[test]
fn a_layout_name_cannot_leave_its_folder() {
    let e = env();
    let file = br#"{"format":"absinthe-settings","version":1,"files":{"workbench/../../x.json":"{}"}}"#;
    assert_eq!(apply(&e.sources, file, &ALL), Err(ImportError::NotASettingsFile));
}

#[test]
fn an_old_settings_file_is_kept_before_it_is_migrated() {
    let e = env();
    std::fs::write(e.sources.data.join("settings.json"), r#"{"theme":"light"}"#).unwrap();
    assert_eq!(Store::new(e.sources.data.clone()).load_settings().theme, Theme::Light);
    assert_eq!(read(e.sources.data.join("settings.v0.json.bak")), r#"{"theme":"light"}"#);
}
