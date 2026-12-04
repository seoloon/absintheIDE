//! Node: `package.json` (scripts in their order, dependencies: Next.js, React, Vite, Tailwind), the package manager
//! (`packageManager`, else the lockfile, looked up to the root), and lockfiles of several managers side by side.

use std::collections::BTreeMap;
use std::fmt;

use serde::de::{MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::Value;

use super::{join, major, parent, word, PackageManager, PmKind, ProjectProfile, Scan, Script, ScriptSource};

/// `package.json`'s scripts, in the file's order (a JSON object's order is otherwise lost).
#[derive(Default)]
pub(crate) struct Scripts(pub Vec<(String, String)>);

impl<'de> Deserialize<'de> for Scripts {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Ordered;
        impl<'de> Visitor<'de> for Ordered {
            type Value = Scripts;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("an object of scripts")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Scripts, A::Error> {
                let mut v = Vec::new();
                while let Some((k, val)) = map.next_entry::<String, Value>()? {
                    if let Value::String(s) = val {
                        v.push((k, s));
                    }
                }
                Ok(Scripts(v))
            }
        }
        d.deserialize_map(Ordered)
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PackageJson {
    #[serde(default)]
    pub scripts: Scripts,
    #[serde(default)]
    pub dependencies: BTreeMap<String, Value>,
    #[serde(default)]
    pub dev_dependencies: BTreeMap<String, Value>,
    pub package_manager: Option<String>,
}

impl PackageJson {
    /// The requirement of `name` (dependencies or devDependencies).
    pub fn dep(&self, name: &str) -> Option<&str> {
        self.dependencies.get(name).or_else(|| self.dev_dependencies.get(name)).map(|v| v.as_str().unwrap_or(""))
    }
}

/// Every readable `package.json` of the scanned folders, root first.
pub(crate) async fn packages(s: &Scan<'_>) -> Vec<(String, PackageJson)> {
    let mut out = Vec::new();
    for dir in s.dirs_with("package.json") {
        if let Some(p) = s.read(&join(dir, "package.json")).await.and_then(|t| serde_json::from_str::<PackageJson>(&t).ok()) {
            out.push((dir.to_string(), p));
        }
    }
    out
}

/// In the order a choice falls back to (when nothing says which).
pub(crate) const LOCKFILES: [(PmKind, &str); 6] = [
    (PmKind::Pnpm, "pnpm-lock.yaml"),
    (PmKind::Yarn, "yarn.lock"),
    (PmKind::Bun, "bun.lock"),
    (PmKind::Bun, "bun.lockb"),
    (PmKind::Npm, "package-lock.json"),
    (PmKind::Npm, "npm-shrinkwrap.json"),
];

fn lockfiles(s: &Scan<'_>, dir: &str) -> Vec<(PmKind, &'static str)> {
    LOCKFILES.iter().copied().filter(|(_, f)| s.has(dir, f)).collect()
}

/// `pnpm@9.15.0` → pnpm.
fn declared(field: &str) -> Option<PmKind> {
    match field.split('@').next()? {
        "pnpm" => Some(PmKind::Pnpm),
        "yarn" => Some(PmKind::Yarn),
        "bun" => Some(PmKind::Bun),
        "npm" => Some(PmKind::Npm),
        _ => None,
    }
}

/// The manager of the package in `dir`: `packageManager`, else a lockfile, from `dir` up to the root; npm otherwise.
pub(crate) fn manager_of(s: &Scan<'_>, all: &[(String, PackageJson)], dir: &str) -> PmKind {
    let mut at = Some(dir);
    while let Some(d) = at {
        if let Some(kind) = all.iter().find(|(p, _)| p == d).and_then(|(_, p)| p.package_manager.as_deref()).and_then(declared) {
            return kind;
        }
        if let Some((kind, _)) = lockfiles(s, d).first() {
            return *kind;
        }
        at = parent(d);
    }
    PmKind::Npm
}

/// How the manager runs a binary of the package's dependencies (`tauri dev`).
pub(super) fn exec(kind: PmKind) -> &'static str {
    match kind {
        PmKind::Pnpm => "pnpm exec",
        PmKind::Yarn => "yarn",
        PmKind::Bun => "bunx",
        _ => "npx",
    }
}

/// The label (as written) and the command (the name quoted: one word of the line).
fn run(kind: PmKind, name: &str, quoted: &str) -> (String, String) {
    let pm = kind.name();
    let label = if kind == PmKind::Npm { format!("npm run {name}") } else { format!("{pm} {name}") };
    (label, format!("{pm} run {quoted}"))
}

pub(super) async fn detect(s: &Scan<'_>, p: &mut ProjectProfile, all: &[(String, PackageJson)]) {
    if all.is_empty() {
        return;
    }
    // Managers: one entry per folder that says or locks one; several lockfiles are all listed and reported.
    for (dir, pkg) in all {
        let locks = lockfiles(s, dir);
        let declared = pkg.package_manager.as_deref().and_then(declared);
        let mut kinds: Vec<(PmKind, Option<&str>)> = Vec::new();
        if let Some(k) = declared {
            kinds.push((k, locks.iter().find(|(l, _)| *l == k).map(|(_, f)| *f)));
        }
        for (k, f) in &locks {
            if !kinds.iter().any(|(x, _)| x == k) {
                kinds.push((*k, Some(f)));
            }
        }
        if locks.len() > 1 {
            let mut names: Vec<&str> = locks.iter().map(|(_, f)| *f).collect();
            names.sort();
            let place = if dir.is_empty() { "à la racine".to_string() } else { format!("dans « {dir} »") };
            let chosen = kinds[0].0.name();
            p.warnings.push(format!(
                "Plusieurs lockfiles {place} : {}. Les scripts utilisent {chosen} ; supprimez ceux en trop, ou indiquez le gestionnaire dans « packageManager » de package.json.",
                names.join(", ")
            ));
        }
        for (kind, lockfile) in kinds {
            p.package_managers.push(PackageManager { kind, dir: dir.clone(), lockfile: lockfile.map(str::to_string) });
            p.tool(if kind == PmKind::Npm { "node" } else { kind.name() });
        }
    }

    for (dir, pkg) in all {
        for (id, label, dep) in [("next", "Next.js", "next"), ("react", "React", "react"), ("vite", "Vite", "vite"), ("tailwind", "Tailwind CSS", "tailwindcss")] {
            if let Some(spec) = pkg.dep(dep) {
                p.tech(id, label, if id == "next" { major(spec) } else { None });
            }
        }
        let kind = manager_of(s, all, dir);
        if !p.package_managers.iter().any(|m| m.kind == kind) {
            p.tool(if kind == PmKind::Npm { "node" } else { kind.name() });
        }
        for (name, _) in &pkg.scripts.0 {
            let Some(quoted) = word(p, "Script", name) else { continue };
            let (label, command) = run(kind, name, &quoted);
            p.scripts.push(Script { id: format!("npm:{dir}:{name}"), label, command, cwd: dir.clone(), source: ScriptSource::PackageJson });
        }
    }
}
