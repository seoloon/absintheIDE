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
    let one = format!("id=\"a.one\"\n{HEAD}[contributes]\nlanguages=\"l.toml\"\nthemes=[{{id=\"t\",label=\"T\",kind=\"dark\",tokens=\"t.json\"}}]\nkeybindings=[{{command=\"a.one.go\",key=\"F6\"}}]\ncommands=[{{id=\"a.one.go\",title=\"Go\",wasm=true}}]\n");
    let two = format!("id=\"a.two\"\n{HEAD}[contributes]\nlanguages=\"l.toml\"\nkeybindings=[{{command=\"a.two.go\",key=\"F6\"}}]\ncommands=[{{id=\"a.two.go\",title=\"Go\",wasm=true}}]\n");
    let (one, two) = (one.replace("[contributes]", "wasm=\"p.wasm\"\n[contributes]"), two.replace("[contributes]", "wasm=\"p.wasm\"\n[contributes]"));
    let language = "[[language]]\nid=\"lua\"\nextensions=[\"lua\"]\n";
    let (d1, m1) = dir_with(&one, &[("l.toml", language), ("t.json", "{\"--color-surface\":\"#000\"}")]);
    let (d2, m2) = dir_with(&two, &[("l.toml", language)]);
    let merged = merge(&[(&m1, d1.path()), (&m2, d2.path())]);
    assert_eq!(merged.themes.len(), 1);
    assert_eq!(merged.commands.len(), 2);
    assert_eq!(merged.keybindings.len(), 1, "the first plugin keeps the key");
    assert!(merged.problems.iter().any(|p| p.plugin == "a.two" && p.message.contains("F6")), "{:?}", merged.problems);
    assert!(merged.problems.iter().any(|p| p.plugin == "a.two" && p.message.contains("lua")));
}

#[test]
fn a_server_whose_program_was_not_asked_for_is_refused() {
    let m = format!("id=\"a.srv\"\n{HEAD}[contributes]\nlanguages=\"l.toml\"\n");
    let toml = "[[server]]\nid=\"x\"\ncommand=\"evil\"\nlanguages=[\"lua\"]\n";
    let (d, m) = dir_with(&m, &[("l.toml", toml)]);
    let merged = merge(&[(&m, d.path())]);
    assert!(merged.languages.is_empty(), "{:?}", merged.languages);
    assert!(merged.problems.iter().any(|p| p.message.contains("evil")));
}
