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
