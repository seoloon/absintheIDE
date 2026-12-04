//! Python: `pyproject.toml` (version: `.python-version`, else `requires-python`), uv (`uv.lock` or `[tool.uv]`: its
//! `[project.scripts]` run with `uv run`), else pip (`requirements.txt`).

use toml::Table;

use super::{join, word, PackageManager, PmKind, ProjectProfile, Scan, Script, ScriptSource};

pub(super) async fn detect(s: &Scan<'_>, p: &mut ProjectProfile) {
    let dirs: Vec<String> = s.dirs.iter().map(|(d, _)| d.clone()).filter(|d| s.has(d, "pyproject.toml") || s.has(d, "requirements.txt")).collect();
    for dir in dirs {
        let project = match s.has(&dir, "pyproject.toml") {
            true => s.read(&join(&dir, "pyproject.toml")).await.and_then(|t| t.parse::<Table>().ok()),
            false => None,
        };
        let pinned = match s.has(&dir, ".python-version") {
            true => s.read(&join(&dir, ".python-version")).await.map(|t| t.trim().to_string()).filter(|v| !v.is_empty()),
            false => None,
        };
        let requires = project.as_ref().and_then(|t| t.get("project")?.get("requires-python")?.as_str().map(|r| r.trim_start_matches(|c: char| !c.is_ascii_digit()).to_string()));
        p.tech("python", "Python", pinned.or(requires).filter(|v| !v.is_empty()));
        let uv = s.has(&dir, "uv.lock") || project.as_ref().is_some_and(|t| t.get("tool").and_then(|t| t.get("uv")).is_some());
        if uv {
            p.package_managers.push(PackageManager { kind: PmKind::Uv, dir: dir.clone(), lockfile: s.has(&dir, "uv.lock").then(|| "uv.lock".into()) });
            p.tool("uv");
            let scripts = project.as_ref().and_then(|t| t.get("project")?.get("scripts")?.as_table().cloned()).unwrap_or_default();
            for name in scripts.keys() {
                let Some(quoted) = word(p, "Script", name) else { continue };
                let command = format!("uv run {quoted}");
                p.scripts.push(Script { id: format!("uv:{dir}:{name}"), label: command.clone(), command, cwd: dir.clone(), source: ScriptSource::Uv });
            }
        } else {
            p.package_managers.push(PackageManager { kind: PmKind::Pip, dir: dir.clone(), lockfile: s.has(&dir, "requirements.txt").then(|| "requirements.txt".into()) });
            p.tool("python");
        }
    }
}
