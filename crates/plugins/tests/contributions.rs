use absinthe_plugins::contributions::{merge, validate_theme};
use absinthe_plugins::manifest::parse;

fn dir_with(manifest: &str, files: &[(&str, &str)]) -> (tempfile::TempDir, absinthe_plugins::manifest::Manifest) {
    let dir = tempfile::tempdir().unwrap();
    for (name, text) in files {
        let p = dir.path().join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    (dir, parse(manifest).unwrap())
}

const HEAD: &str = "name=\"n\"\nversion=\"1.0.0\"\npublisher=\"p\"\napi=\"^1.0\"\n";

#[test]
fn theme_values_must_be_colors() {
    for ok in ["#fff", "#112233ff", "rgb(1, 2, 3)", "hsl(120 50% 50% / 0.5)", "oklch(0.7 0.1 200)"] {
        assert!(validate_theme(&serde_json::json!({ "--color-surface": ok })).is_ok(), "{ok}");
    }
    for (k, v) in [("--c", "url(https://x)"), ("--c", "red;}body{"), ("--c", "expression(1)"), ("color", "#fff"), ("--a;}", "#fff"), ("--c", "rgb(url(x))")] {
        assert!(validate_theme(&serde_json::json!({ k: v })).is_err(), "{k}: {v}");
    }
}

#[test]
fn contributions_are_merged_and_conflicts_reported() {
    let one = format!("id=\"a.one\"\n{HEAD}[contributes]\nlanguages=\"l.toml\"\nthemes=[{{id=\"t\",label=\"T\",kind=\"dark\",tokens=\"t.json\"}}]\ncommands=[{{id=\"a.one.go\",title=\"Go\",wasm=true}}]\n");
    let two = format!("id=\"a.two\"\n{HEAD}[contributes]\nlanguages=\"l.toml\"\ncommands=[{{id=\"a.two.go\",title=\"Go\",wasm=true}}]\n");
    let (one, two) = (one.replace("[contributes]", "wasm=\"p.wasm\"\n[contributes]"), two.replace("[contributes]", "wasm=\"p.wasm\"\n[contributes]"));
    let language = "[[language]]\nid=\"lua\"\nextensions=[\"lua\"]\n";
    let (d1, m1) = dir_with(&one, &[("l.toml", language), ("t.json", "{\"--color-surface\":\"#000\"}")]);
    let (d2, m2) = dir_with(&two, &[("l.toml", language)]);
    let merged = merge(&[(&m1, d1.path()), (&m2, d2.path())]);
    assert_eq!(merged.themes.len(), 1);
    assert_eq!(merged.commands.len(), 2);
    assert!(merged.problems.iter().any(|p| p.plugin == "a.two" && p.message.contains("lua")));
}

#[test]
fn a_server_whose_program_was_not_granted_is_dropped_and_its_language_kept() {
    let m = format!("id=\"a.srv\"\n{HEAD}[contributes]\nlanguages=\"l.toml\"\n");
    let toml = "[[language]]\nid=\"lua\"\nextensions=[\"lua\"]\n[[server]]\nid=\"x\"\ncommand=\"evil\"\nlanguages=[\"lua\"]\n[[debugger]]\ntype=\"d\"\ncommand=\"evil\"\n";
    let (d, m) = dir_with(&m, &[("l.toml", toml)]);
    let merged = merge(&[(&m, d.path())]);
    let kept = merged.languages.iter().map(|l| l.item.as_str()).collect::<String>();
    assert!(kept.contains("lua") && !kept.contains("evil"), "{kept}");
    assert!(merged.debuggers.is_empty());
    assert!(merged.problems.iter().any(|p| p.message.contains("evil")));
}

#[test]
fn a_debugger_needs_its_program_asked_for_and_a_language_brings_its_icon_and_indent() {
    let manifest = |process: &str| format!("id=\"a.dbg\"\n{HEAD}[permissions]\nprocess={process}\n[contributes]\nlanguages=\"l.toml\"\n");
    let toml = "[[language]]\nid=\"lua\"\nextensions=[\"lua\"]\nicon=\"file-code\"\ntab_size=4\nhard_tabs=true\n[[debugger]]\ntype=\"lua\"\ncommand=\"lua-dap\"\ntcp=true\nextensions=[\".LUA\"]\n";
    let (d, m) = dir_with(&manifest("[\"lua-dap\"]"), &[("l.toml", toml)]);
    let merged = merge(&[(&m, d.path())]);
    assert!(merged.problems.is_empty(), "{:?}", merged.problems);
    let (l, g) = (&merged.langs[0], &merged.debuggers[0]);
    assert_eq!((l.icon.as_deref(), l.tab_size, l.hard_tabs), (Some("file-code"), Some(4), true));
    assert_eq!((g.kind.as_str(), g.tcp, g.extensions.clone()), ("lua", true, vec!["lua".to_string()]));
    let (d, m) = dir_with(&manifest("[]"), &[("l.toml", toml)]);
    assert!(merge(&[(&m, d.path())]).debuggers.is_empty());
}

#[test]
fn an_icon_file_that_reaches_outside_itself_is_dropped() {
    let manifest = format!("id=\"a.ico\"\n{HEAD}[contributes]\nlanguages=\"l.toml\"\n");
    let toml = |f: &str| format!("[[language]]\nid=\"x\"\nextensions=[\"x\"]\nicon_file=\"{f}\"\n");
    let files: [(&str, &str); 6] = [
        ("good.svg", "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 8 8\"><path fill=\"url(#g)\" d=\"M0 0\"/></svg>"),
        ("img.svg", "<svg><image href=\"\\\\\\\\host\\\\share\\\\a.png\"/></svg>"),
        ("url.svg", "<svg><rect fill=\"url(file:///c:/x)\"/></svg>"),
        ("esc.svg", "<svg><rect fill=\"u&#114;l(file:///c:/x)\"/></svg>"),
        ("sty.svg", "<svg><rect style=\"fill:\\75rl(file:///c:/x)\"/></svg>"),
        ("ent.svg", "<!DOCTYPE svg [<!ENTITY e SYSTEM \"file:///c:/x\">]><svg/>"),
    ];
    for (name, svg) in files {
        let (d, m) = dir_with(&manifest, &[("l.toml", &toml(name)), (name, svg)]);
        let got = merge(&[(&m, d.path())]).langs[0].icon_svg.is_some();
        assert_eq!(got, name == "good.svg", "{name}");
    }
}

#[test]
fn a_server_with_full_access_needs_no_program_listed() {
    let m = format!("id=\"a.srv\"\n{HEAD}[permissions]\nfull=true\n[contributes]\nlanguages=\"l.toml\"\n");
    let toml = "[[language]]\nid=\"lua\"\nextensions=[\"lua\"]\n[[server]]\nid=\"x\"\ncommand=\"anything\"\nlanguages=[\"lua\"]\n";
    let (d, m) = dir_with(&m, &[("l.toml", toml)]);
    let merged = merge(&[(&m, d.path())]);
    assert!(merged.problems.is_empty(), "{:?}", merged.problems.iter().map(|p| &p.message).collect::<Vec<_>>());
    assert!(!merged.languages.is_empty());
}

/// A server and a debugger that name the plugin's own tool instead of a program.
fn on_a_tool(permissions: &str, extra: &str) -> absinthe_plugins::contributions::Merged {
    let m = format!("id=\"a.srv\"\n{HEAD}[permissions]\n{permissions}\n[contributes]\nlanguages=\"l.toml\"\n[[tool]]\nid=\"ls\"\nversion=\"1\"\nwindows-x64={{path=\"ls\"}}\n");
    let toml = format!("[[language]]\nid=\"lua\"\nextensions=[\"lua\"]\n[[server]]\nid=\"x\"\ntool=\"ls\"\nlanguages=[\"lua\"]\n[[debugger]]\ntype=\"d\"\ntool=\"ls\"\n{extra}");
    // Without the permission the manifest does not parse: what is left after the user refused it.
    let mut manifest = parse(&m.replace(permissions, "tools=true")).unwrap();
    if permissions != "tools=true" {
        manifest.permissions = Default::default();
        manifest.permissions.full = permissions == "full=true";
    }
    let (d, _) = dir_with(&format!("id=\"a.x\"\n{HEAD}"), &[("l.toml", &toml)]);
    merge(&[(&manifest, d.path())])
}

#[test]
fn a_server_and_a_debugger_may_name_a_tool() {
    let merged = on_a_tool("tools=true", "");
    assert!(merged.problems.is_empty(), "{:?}", merged.problems.iter().map(|p| &p.message).collect::<Vec<_>>());
    assert!(merged.languages[0].item.contains("tool:a.srv/ls"), "{}", merged.languages[0].item);
    assert_eq!(merged.debuggers[0].command, "tool:a.srv/ls");
    assert_eq!(absinthe_plugins::contributions::tool_ref("tool:a.srv/ls"), Some(("a.srv", "ls")));
    assert_eq!(absinthe_plugins::contributions::tool_ref("lua-language-server"), None);
}

#[test]
fn a_tool_server_is_dropped_without_the_permission_or_the_tool() {
    let merged = on_a_tool("process=[]", "");
    assert!(merged.debuggers.is_empty() && !merged.languages[0].item.contains("[[server]]"), "{}", merged.languages[0].item);
    assert_eq!(merged.problems.len(), 2);
    // The server's refusal names what is really missing.
    assert!(merged.problems.iter().all(|p| !p.message.contains("permissions.process")), "{:?}", merged.problems.iter().map(|p| &p.message).collect::<Vec<_>>());
    let merged = on_a_tool("tools=true", "[[server]]\nid=\"y\"\ntool=\"absent\"\nlanguages=[\"lua\"]\n");
    assert!(!merged.languages[0].item.contains("\"y\""));
}

#[test]
fn a_written_tool_command_is_refused() {
    let merged = on_a_tool("full=true", "[[server]]\nid=\"y\"\ncommand=\"tool:other.plugin/ls\"\nlanguages=[\"lua\"]\n");
    assert!(!merged.languages[0].item.contains("other.plugin"), "{}", merged.languages[0].item);
}

#[test]
fn a_panel_may_bring_its_own_tool_bar_icon_if_the_svg_is_safe() {
    let manifest = r#"
id = "a.b"
name = "B"
version = "1.0.0"
publisher = "A"
api = "^1.8"
[contributes]
panels = [{ id = "good", title = "G", icon = "good.svg" }, { id = "bad", title = "B", icon = "bad.svg" }, { id = "named", title = "N", icon = "notes" }]
"#;
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8"><path d="M0 0h8v8z"/></svg>"#;
    let (dir, m) = dir_with(manifest, &[("good.svg", svg), ("bad.svg", r#"<svg><image href="C:/x.png"/></svg>"#)]);
    let merged = absinthe_plugins::contributions::merge(&[(&m, dir.path())]);
    assert_eq!(merged.panel_icons.keys().collect::<Vec<_>>(), ["a.b/good"]);
    assert_eq!(merged.panel_icons["a.b/good"], svg);
}

#[test]
fn an_icon_that_asks_for_a_huge_raster_is_dropped() {
    let manifest = format!("id=\"a.big\"\n{HEAD}[contributes]\nlanguages=\"l.toml\"\n");
    let toml = "[[language]]\nid=\"x\"\nextensions=[\"x\"]\nicon_file=\"i.svg\"\n";
    let cases = [
        (r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 947 947"/>"#, true),
        (r#"<svg xmlns="http://www.w3.org/2000/svg" width="128px" height="100%" viewBox="0 0 8 8"><rect width="9999"/></svg>"#, true),
        (r#"<svg xmlns="http://www.w3.org/2000/svg" width="100000" height="100000"/>"#, false),
        (r#"<svg xmlns="http://www.w3.org/2000/svg" a=">" width='9999'/>"#, false),
        (r#"<svg xmlns="http://www.w3.org/2000/svg" width="900mm" height="900mm"/>"#, false),
        (r#"<svg xmlns="http://www.w3.org/2000/svg" width="1e9"/>"#, false),
        (r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100000 100000"/>"#, false),
        (r#"GIF89a<svg/>"#, false),
        (r#"<svg xmlns="http://www.w3.org/2000/svg"><rect width="8" height="8"/><text x="100000" y="100000">a</text></svg>"#, false),
        (r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:s="http://www.w3.org/2000/svg"><rect width="8" height="8"/><s:text x="100000" y="100000">a</s:text></svg>"#, false),
        (r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"/>"#, true),
        (r#"<svg xmlns="http://www.w3.org/2000/svg"><rect width="100000" height="100000"/></svg>"#, false),
        (r#"<svg xmlns="http://www.w3.org/2000/svg" width="8"><rect width="8" height="100000"/></svg>"#, false),
        (r#"<svg xmlns="http://www.w3.org/2000/svg" xml:width="100000" xml:height="100000" viewBox="0 0 8 8"/>"#, false),
        (r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:s="http://www.w3.org/2000/svg" s:width="100000" s:height="100000" viewBox="0 0 8 8"/>"#, false),
        ("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0\t0\t100000\t100000\"/>", false),
        (r#"<svg xmlns="http://www.w3.org/2000/svg" width="1024" viewBox="0 0 1 100000"/>"#, false),
        (r#"<svg xmlns="http://www.w3.org/2000/svg" viewbox="0 0 8 8"><rect width="100000" height="100000"/></svg>"#, false),
    ];
    for (svg, kept) in cases {
        let (d, m) = dir_with(&manifest, &[("l.toml", toml), ("i.svg", svg)]);
        assert_eq!(merge(&[(&m, d.path())]).langs[0].icon_svg.is_some(), kept, "{svg}");
    }
}

fn stack_plugin(id: &str, stacks: &str) -> (tempfile::TempDir, absinthe_plugins::manifest::Manifest) {
    let manifest = format!("id=\"{id}\"\n{HEAD}[permissions]\nprocess=[\"lua\",\"brew\"]\n[contributes]\nlanguages=\"l.toml\"\n");
    dir_with(&manifest, &[("l.toml", stacks)])
}

fn stack_merged(stacks: &str) -> absinthe_plugins::contributions::Merged {
    let (d, m) = stack_plugin("a.lua", stacks);
    merge(&[(&m, d.path())])
}

fn says(merged: &absinthe_plugins::contributions::Merged, what: &str) -> bool {
    merged.problems.iter().any(|p| p.message.contains(what))
}

const STACK: &str = "[[stack]]\nid=\"lua\"\nlabel=\"Lua\"\ncolor=\"#6b7fd7\"\nfiles=[\"*.lua\",\".luarc.json\"]\nversion=[{file=\".lua-version\",regex=\"([0-9.]+)\"}]\nscript=[{when=\"main.lua\",run=[\"lua\",\"main.lua\"]}]\ntool=[{program=\"luarocks\",install={macos=[\"brew\",\"install\",\"luarocks\"]}}]\n";

#[test]
fn a_stack_is_merged() {
    let merged = stack_merged(STACK);
    assert!(merged.problems.is_empty(), "{:?}", merged.problems);
    let s = &merged.stacks[0];
    assert_eq!((merged.stacks.len(), s.script.len(), s.version.len(), s.color.as_deref()), (1, 1, 1, Some("#6b7fd7")));
}

#[test]
fn a_stack_command_needs_its_program() {
    for run in ["[\"evil\"]", "[]", "[\"/bin/lua\"]"] {
        let merged = stack_merged(&format!("[[stack]]\nid=\"lua\"\nlabel=\"Lua\"\nfiles=[\"*.lua\"]\nscript=[{{when=\"main.lua\",run={run}}}]\n"));
        assert!(merged.stacks[0].script.is_empty() && merged.problems.len() == 1, "{run}: {:?}", merged.problems);
    }
    let merged = stack_merged("[[stack]]\nid=\"lua\"\nlabel=\"Lua\"\nfiles=[\"*.lua\"]\nscript=[{when=\"main.lua\",run=[\"evil\"]}]\ntool=[{program=\"luarocks\",install={macos=[\"curl\",\"x\"]}}]\n");
    assert!(merged.stacks[0].tool[0].install.is_empty());
    assert!(says(&merged, "evil") && says(&merged, "curl"), "{:?}", merged.problems);
}

#[test]
fn a_bad_stack_is_refused() {
    let head = "[[stack]]\nid=\"lua\"\nlabel=\"Lua\"\nfiles=[\"*.lua\"]\n";
    for regex in ["(", "[0-9]+"] {
        let merged = stack_merged(&format!("{head}version=[{{file=\"v\",regex=\"{regex}\"}}]\n"));
        assert!(merged.stacks[0].version.is_empty() && merged.problems.len() == 1, "{regex}: {:?}", merged.problems);
    }
    let merged = stack_merged(&format!("{head}color=\"red;}}\"\n"));
    assert!(merged.stacks[0].color.is_none() && merged.problems.len() == 1, "{:?}", merged.problems);
    for pattern in ["../x", "a*", "*", "a\\\\b", "C:x"] {
        let merged = stack_merged(&format!("[[stack]]\nid=\"lua\"\nlabel=\"Lua\"\nfiles=[\"*.lua\",\"{pattern}\"]\n"));
        assert!(merged.stacks[0].files == ["*.lua"] && merged.problems.len() == 1, "{pattern}: {:?}", merged.problems);
    }
    // One bad entry does not lose the others.
    let merged = stack_merged(&format!("[[stack]]\nid=\"Lua!\"\nlabel=\"x\"\n[[stack]]\nid=\"x\"\nnope=1\n{head}"));
    assert_eq!(merged.stacks.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["lua"]);
    assert_eq!(merged.problems.len(), 2, "{:?}", merged.problems);
}

#[test]
fn the_first_stack_wins() {
    let ((d1, m1), (d2, m2)) = (stack_plugin("a.one", STACK), stack_plugin("a.two", STACK));
    let merged = merge(&[(&m1, d1.path()), (&m2, d2.path())]);
    assert_eq!(merged.stacks.len(), 1);
    assert!(merged.problems.len() == 1 && merged.problems[0].plugin == "a.two", "{:?}", merged.problems);
}
