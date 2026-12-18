use std::path::{Path, PathBuf};
use std::sync::Arc;

use absinthe_plugins::contributions::merge;
use absinthe_plugins::host::{Host, Runtime};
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
    assert_eq!(plugin.run_command("connect", "{}").unwrap(), Ok("Cancelled.".into()));
}
