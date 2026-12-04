//! Tauri: `tauri.conf.json` (or `.json5`, `Tauri.toml`), its major version (the `tauri` crate, else the JS CLI), and
//! `tauri dev` / `tauri build` through the project's own CLI (`@tauri-apps/cli`), else `cargo tauri`.

use toml::{Table, Value};

use super::{join, major, node, parent, ProjectProfile, Scan, Script, ScriptSource};

const CONFIGS: [&str; 3] = ["tauri.conf.json", "tauri.conf.json5", "Tauri.toml"];

pub(super) async fn detect(s: &Scan<'_>, p: &mut ProjectProfile) {
    let Some(app) = s.dirs.iter().map(|(d, _)| d.as_str()).find(|d| CONFIGS.iter().any(|c| s.has(d, c))).map(str::to_string) else { return };
    let crate_version = match s.read(&join(&app, "Cargo.toml")).await.and_then(|t| t.parse::<Table>().ok()) {
        Some(t) => t.get("dependencies").and_then(|d| d.get("tauri")).and_then(|v| match v {
            Value::String(s) => major(s),
            v => v.get("version").and_then(Value::as_str).and_then(major),
        }),
        None => None,
    };
    let packages = node::packages(s).await;
    // The CLI of the package nearest to the app's folder (the folder itself, then up to the root).
    let mut cli = None;
    let mut at = Some(app.as_str());
    while let Some(d) = at {
        if let Some((dir, pkg)) = packages.iter().find(|(dir, pkg)| dir == d && pkg.dep("@tauri-apps/cli").is_some()) {
            cli = Some((dir.clone(), pkg.dep("@tauri-apps/cli").and_then(major)));
            break;
        }
        at = parent(d);
    }
    p.tech("tauri", "Tauri", crate_version.or_else(|| cli.as_ref().and_then(|(_, v)| v.clone())));
    let (cwd, run) = match &cli {
        Some((dir, _)) => (dir.clone(), node::exec(node::manager_of(s, &packages, dir)).to_string()),
        None => {
            p.tool("cargo-tauri");
            (app.clone(), "cargo".to_string())
        }
    };
    for sub in ["dev", "build"] {
        p.scripts.push(Script { id: format!("tauri:{cwd}:{sub}"), label: format!("tauri {sub}"), command: format!("{run} tauri {sub}"), cwd: cwd.clone(), source: ScriptSource::Tauri });
    }
}
