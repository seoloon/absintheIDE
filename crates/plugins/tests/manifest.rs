use std::collections::BTreeMap;
use std::path::Path;

use absinthe_plugins::manifest::{Manifest, parse};
use absinthe_plugins::resolve::{Status, resolve};

const FULL: &str = r#"
id = "seoloon.lua"
name = "Lua"
version = "1.2.0"
publisher = "Seoloon"
description = "Lua"
api = "^1.0"
wasm = "plugin.wasm"

[permissions]
process = ["lua", "lua-language-server"]
network = ["api.example.com"]
fs = ["project:read"]

[contributes]
languages = "languages.toml"
themes = [{ id = "nuit", label = "Nuit", kind = "dark", tokens = "themes/nuit.json" }]
commands = [{ id = "seoloon.lua.run", title = "Run", terminal = ["lua", "${file}"] }]
"#;

fn plugin(id: &str, extra: &str) -> Manifest {
    parse(&format!("id = \"{id}\"\nname = \"n\"\nversion = \"1.0.0\"\npublisher = \"p\"\napi = \"^1.0\"\n{extra}")).unwrap()
}

#[test]
fn parses_the_full_example() {
    let m = parse(FULL).unwrap();
    assert_eq!((m.id.as_str(), m.version.to_string().as_str()), ("seoloon.lua", "1.2.0"));
    assert_eq!(m.permissions.process, ["lua", "lua-language-server"]);
    assert_eq!(m.contributes.commands[0].terminal.as_deref().unwrap(), ["lua", "${file}"]);
}

#[test]
fn rejects_what_could_escape_or_lie() {
    let base = |id: &str, extra: &str| parse(&format!("id = \"{id}\"\nname=\"n\"\nversion=\"1.0.0\"\npublisher=\"p\"\napi=\"^1.0\"\n{extra}"));
    for id in ["Bad.Id", "noDot", "a.b/..", "a..b", "../x.y"] {
        assert!(base(id, "").is_err(), "{id}");
    }
    for extra in [
        "wasm = \"../x.wasm\"",
        "wasm = \"C:/x.wasm\"",
        "[contributes]\nlanguages = \"/etc/passwd\"",
        // A command of another plugin's namespace, a program not asked for.
        "[contributes]\ncommands = [{ id = \"other.x.run\", title = \"t\", wasm = true }]",
        "[contributes]\ncommands = [{ id = \"a.b.run\", title = \"t\", terminal = [\"rm\"] }]",
        "[permissions]\nprocess = [\"/bin/sh\"]",
    ] {
        assert!(base("a.b", extra).is_err(), "{extra}");
    }
}

#[test]
fn incompatible_api_missing_dependency_and_cycle_disable_with_a_reason() {
    let api = semver::Version::new(1, 0, 0);
    let list = [
        parse("id=\"a.new\"\nname=\"n\"\nversion=\"1.0.0\"\npublisher=\"p\"\napi=\"^2.0\"").unwrap(),
        plugin("a.needs", "[dependencies]\n\"a.absent\" = \"^1\""),
        plugin("a.x", "[dependencies]\n\"a.y\" = \"^1\""),
        plugin("a.y", "[dependencies]\n\"a.x\" = \"^1\""),
        plugin("a.ok", ""),
        plugin("a.onok", "[dependencies]\n\"a.ok\" = \"^1\""),
        plugin("a.off", ""),
        plugin("a.onoff", "[dependencies]\n\"a.off\" = \"^1\""),
    ];
    let got: BTreeMap<String, Status> = resolve(&list, &["a.off".to_string()].into(), &api);
    assert!(matches!(got["a.new"], Status::Incompatible { .. }));
    assert!(matches!(got["a.needs"], Status::MissingDependency { .. }));
    assert!(matches!(got["a.x"], Status::MissingDependency { .. } | Status::Cycle));
    assert!(matches!(got["a.y"], Status::MissingDependency { .. } | Status::Cycle));
    assert_eq!((&got["a.ok"], &got["a.onok"], &got["a.off"]), (&Status::Active, &Status::Active, &Status::Disabled));
    assert!(matches!(got["a.onoff"], Status::MissingDependency { .. }));
    let _ = Path::new("");
}

#[test]
fn a_panel_needs_no_page() {
    let m = plugin("a.b", "wasm = \"p.wasm\"\n[contributes]\npanels = [{ id = \"main\", title = \"Main\" }]");
    assert_eq!(m.contributes.panels[0].entry, None);
    // A page still named is checked like any file of the plugin.
    assert!(parse("id=\"a.b\"\nname=\"n\"\nversion=\"1.0.0\"\npublisher=\"p\"\napi=\"^1.0\"\n[contributes]\npanels = [{ id = \"main\", title = \"M\", entry = \"../x.html\" }]").is_err());
}

#[test]
fn a_theme_brings_colors_and_nothing_else() {
    let themes = "[contributes]\nthemes = [{ id = \"n\", label = \"N\", kind = \"dark\", tokens = \"n.json\" }]";
    assert!(plugin("a.b", themes).is_theme());
    assert!(!plugin("a.b", "").is_theme());
    // A language plugin with its own theme stays a plugin.
    assert!(!parse(FULL).unwrap().is_theme());
}

#[test]
fn full_is_listed_kept_only_when_granted_and_allows_everything() {
    let m = plugin("a.full", "[permissions]\nfull = true\n");
    assert_eq!(m.permissions.list(), ["full"]);
    assert!(!m.permissions.only(&Default::default()).allows_process("git"));
    let full = m.permissions.only(&["full".to_string()].into());
    assert!(full.allows_process("git") && full.allows_host("any.org") && full.allows_fs("project:write"));
    assert!(full.allows_documents("write") && full.allows_secrets());
}

#[test]
fn home_and_any_disk_access_are_accepted() {
    let m = plugin("a.disk", "[permissions]\nfs = [\"home:read\", \"any:write\"]\n");
    let list = m.permissions.list();
    assert!(list.contains(&"fs:home:read".to_string()) && list.contains(&"fs:any:write".to_string()), "{list:?}");
    let bad = "id = \"a.bad\"\nname = \"n\"\nversion = \"1.0.0\"\npublisher = \"p\"\napi = \"^1.0\"\n[permissions]\nfs = [\"disk:read\"]\n";
    assert!(parse(bad).is_err());
}

#[test]
fn plugins_asking_for_api_1_2_are_accepted() {
    assert!(semver::VersionReq::parse("^1.2").unwrap().matches(&absinthe_plugins::manifest::API_VERSION));
}

#[test]
fn editor_permissions_are_listed_and_kept() {
    let all = plugin("a.b", "[permissions]\neditor = true\ndiagnostics = true\nstatus-bar = true\ngit = true\nterminal = true\n").permissions;
    assert_eq!(all.list(), ["editor", "diagnostics", "status-bar", "git", "terminal"]);
    assert_eq!(all.only(&["git".to_string()].into()).list(), ["git"]);
    let full = plugin("a.b", "[permissions]\nfull = true\n").permissions;
    assert!(full.allows_editor() && full.allows_diagnostics() && full.allows_status_bar() && full.allows_git() && full.allows_terminal());
}

const SETTINGS: &str = r#"
[[setting]]
id = "port"
type = "number"
default = 3
title = "Port"
title_fr = "Port local"

[[setting]]
id = "auto"
type = "bool"
default = true
title = "Automatic"

[[setting]]
id = "name"
type = "string"
default = "x"
title = "Name"

[[setting]]
id = "mode"
type = "choice"
default = "fast"
choices = ["fast", "slow"]
title = "Mode"
"#;

#[test]
fn settings_are_checked() {
    assert_eq!(plugin("a.b", SETTINGS).settings.len(), 4);
    let head = "id = \"a.b\"\nname = \"n\"\nversion = \"1.0.0\"\npublisher = \"p\"\napi = \"^1.0\"\n";
    for bad in [
        "[[setting]]\nid = \"a\"\ntype = \"bool\"\ndefault = \"x\"\ntitle = \"t\"\n",
        "[[setting]]\nid = \"a\"\ntype = \"number\"\ndefault = nan\ntitle = \"t\"\n",
        "[[setting]]\nid = \"a\"\ntype = \"choice\"\ndefault = \"x\"\nchoices = [\"y\"]\ntitle = \"t\"\n",
        "[[setting]]\nid = \"a\"\ntype = \"choice\"\ndefault = \"x\"\ntitle = \"t\"\n",
        "[[setting]]\nid = \"\"\ntype = \"bool\"\ndefault = true\ntitle = \"t\"\n",
        "[[setting]]\nid = \"a\"\ntype = \"bool\"\ndefault = true\ntitle = \"t\"\n[[setting]]\nid = \"a\"\ntype = \"bool\"\ndefault = true\ntitle = \"t\"\n",
    ] {
        assert!(parse(&format!("{head}{bad}")).is_err(), "{bad}");
    }
}

#[test]
fn setting_value_falls_back_to_the_default() {
    let m = plugin("a.b", SETTINGS);
    let value = |id: &str, stored: &str| m.setting_value(&BTreeMap::from([(id.to_string(), stored.to_string())]), id);
    assert_eq!(m.setting_value(&BTreeMap::new(), "port").as_deref(), Some("3"));
    assert_eq!(value("port", "8080").as_deref(), Some("8080"));
    for bad in ["abc", "inf", "NaN", ""] {
        assert_eq!(value("port", bad).as_deref(), Some("3"), "{bad}");
    }
    assert_eq!(value("auto", "false").as_deref(), Some("false"));
    assert_eq!(value("auto", "8080").as_deref(), Some("true"));
    assert_eq!(value("mode", "slow").as_deref(), Some("slow"));
    assert_eq!(value("mode", "old").as_deref(), Some("fast"));
    assert_eq!(value("name", "").as_deref(), Some(""));
    assert_eq!(value("unknown", "1"), None);
}

fn with_tools(permissions: &str, tool: &str) -> Result<Manifest, String> {
    parse(&format!("id = \"a.b\"\nname = \"n\"\nversion = \"1.0.0\"\npublisher = \"p\"\napi = \"^1.2\"\n[permissions]\n{permissions}\n{tool}"))
}

#[test]
fn a_tool_is_checked() {
    let hash = "a".repeat(64);
    let good = format!("[[tool]]\nid = \"ls\"\nversion = \"3.13.0\"\nwindows-x64 = {{ url = \"https://github.com/x.zip\", sha256 = \"{hash}\", size = 10, program = \"bin/ls.exe\" }}\nmacos-arm64 = {{ path = \"tools/ls\" }}");
    let m = with_tools("tools = true", &good).unwrap();
    assert_eq!((m.tools[0].id.as_str(), m.tools[0].platforms.len()), ("ls", 2));
    assert!(with_tools("full = true", &good).is_ok());
    assert!(with_tools("", &good).is_err(), "a tool without the permission");
    assert!(with_tools("tools = true", &format!("{good}\n{good}")).is_err(), "twice the same id");
    let dl = |url: &str, sha: &str, size: &str, program: &str| format!("windows-x64 = {{ url = \"{url}\", sha256 = \"{sha}\", size = {size}, program = \"{program}\" }}");
    let tool = |id: &str, version: &str, platform: &str| format!("[[tool]]\nid = \"{id}\"\nversion = \"{version}\"\n{platform}");
    let ok = dl("https://h/x.zip", &hash, "10", "ls");
    for bad in [
        tool("L S", "1", &ok),
        tool("ls", "", &ok),
        tool("ls", "../1", &ok),
        tool("ls", "1", ""),
        tool("ls", "1", "amiga = { path = \"x\" }"),
        tool("ls", "1", "windows-x64 = {}"),
        tool("ls", "1", "windows-x64 = { path = \"x\", url = \"https://h/x\" }"),
        tool("ls", "1", "windows-x64 = { path = \"../x\" }"),
        tool("ls", "1", &dl("http://h/x.zip", &hash, "10", "ls")),
        tool("ls", "1", &dl("https://h/x.zip", "abc", "10", "ls")),
        tool("ls", "1", &dl("https://h/x.zip", &hash, "0", "ls")),
        tool("ls", "1", &dl("https://h/x.zip", &hash, "600000000", "ls")),
        tool("ls", "1", &dl("https://h/x.zip", &hash, "10", "../ls")),
        tool("ls", "1", &format!("windows-x64 = {{ url = \"https://h/x.zip\", sha256 = \"{hash}\", size = 10 }}")),
    ] {
        assert!(with_tools("tools = true", &bad).is_err(), "{bad}");
    }
}

#[test]
fn tools_is_listed_and_kept() {
    let m = with_tools("tools = true", "").unwrap();
    assert_eq!(m.permissions.list(), ["tools"]);
    assert!(m.permissions.only(&["tools".to_string()].into()).allows_tools());
    assert!(!m.permissions.only(&Default::default()).allows_tools());
}

#[test]
fn requires_needs_an_api_range_older_ides_cannot_take() {
    let text = |api: &str| format!("id = \"a.b\"\nname = \"B\"\nversion = \"1.0.0\"\npublisher = \"a\"\napi = \"{api}\"\nrequires = [\"uv\"]\n");
    assert!(absinthe_plugins::manifest::parse(&text("^1.10")).is_ok());
    assert!(absinthe_plugins::manifest::parse(&text("^1.9")).is_err());
}
