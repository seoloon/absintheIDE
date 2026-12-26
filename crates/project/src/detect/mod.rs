//! What a project is made of, found by independent detectors that only **read** files through `Fs` and never run
//! anything: Cargo, Tauri, Slint, Node (with Next.js, React, Vite, Tailwind), Python (uv, pip), Docker Compose,
//! `.env.example`. Tools are « present » when found in the `PATH` (looked up, never started).

use absinthe_i18n::tr;
mod cargo;
pub mod compose;
pub(crate) mod node;
pub mod stack;
mod python;
mod slint;
mod tauri;

use std::path::{Path, PathBuf};

use absinthe_core::fs::{DirEntry, Fs};
use absinthe_core::process::shell_quote;
use serde::Serialize;

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectProfile {
    pub technologies: Vec<Tech>,
    pub package_managers: Vec<PackageManager>,
    pub scripts: Vec<Script>,
    pub cargo: Option<CargoInfo>,
    pub services: Vec<Service>,
    pub recommended_tools: Vec<ToolHint>,
    pub warnings: Vec<String>,
}

/// `rust` « Rust » 1.91, `tauri` « Tauri » 2, `react`, `vite`, `next`, `tailwind`, `slint`, `python`, `compose`.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Tech {
    pub id: String,
    pub label: String,
    pub version: Option<String>,
    /// A declared stack's own chip color.
    pub color: Option<String>,
}

#[derive(Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum PmKind {
    Cargo,
    Npm,
    Pnpm,
    Yarn,
    Bun,
    Uv,
    Pip,
    /// A declared stack's manager: only `PackageManager::name` names it.
    Other,
}

impl PmKind {
    pub fn name(self) -> &'static str {
        match self {
            PmKind::Cargo => "cargo",
            PmKind::Npm => "npm",
            PmKind::Pnpm => "pnpm",
            PmKind::Yarn => "yarn",
            PmKind::Bun => "bun",
            PmKind::Uv => "uv",
            PmKind::Pip => "pip",
            PmKind::Other => "other",
        }
    }
}

/// `dir`: relative to the root, `/`-separated (`""`: the root).
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct PackageManager {
    pub kind: PmKind,
    pub name: String,
    pub dir: String,
    pub lockfile: Option<String>,
}

impl PackageManager {
    pub fn new(kind: PmKind, dir: String, lockfile: Option<String>) -> Self {
        PackageManager { kind, name: kind.name().into(), dir, lockfile }
    }
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ScriptSource {
    PackageJson,
    Cargo,
    Tauri,
    Uv,
    /// Declared by a stack: `stack:<stack id>:<folder>:<n>`.
    Stack,
}

/// A task found in the manifests. `id` is stable (`npm:ui:test`, `cargo:test:absinthe-core`); `cwd` relative to the root.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Script {
    pub id: String,
    pub label: String,
    pub command: String,
    pub cwd: String,
    pub source: ScriptSource,
}

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct CargoInfo {
    /// Package names, workspace members first.
    pub members: Vec<String>,
    pub targets: Vec<Target>,
}

/// `kind`: `bin`, `example`, `test` or `bench`.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Target {
    pub package: String,
    pub name: String,
    pub kind: String,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Service {
    pub name: String,
    pub image: Option<String>,
}

/// A tool the project needs; `install`: the command proposed when it is missing (shown, confirmed, run in a terminal).
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct ToolHint {
    pub id: String,
    pub label: String,
    pub present: bool,
    pub install: Option<String>,
}

/// Folders skipped by the scan: dependencies, build output, environments.
const SKIP: [&str; 9] = ["node_modules", "target", "dist", "build", "out", "venv", "__pycache__", "vendor", "coverage"];
/// The root and the folders under it, down to this depth (a monorepo's `apps/web`).
const DEPTH: usize = 2;

/// The folders of the project the detectors look at, each with its entries.
pub(crate) struct Scan<'a> {
    pub fs: &'a dyn Fs,
    pub root: PathBuf,
    /// Relative, `/`-separated, the root (`""`) first.
    pub dirs: Vec<(String, Vec<DirEntry>)>,
}

/// `dir/name` (`name` alone at the root).
pub(crate) fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() { name.to_string() } else { format!("{dir}/{name}") }
}

/// The parent of a relative folder (`""` for a top-level one), `None` for the root.
pub(crate) fn parent(dir: &str) -> Option<&str> {
    if dir.is_empty() { None } else { Some(dir.rsplit_once('/').map_or("", |(p, _)| p)) }
}

impl<'a> Scan<'a> {
    pub(crate) async fn new(fs: &'a dyn Fs, root: &Path) -> Scan<'a> {
        let mut dirs = Vec::new();
        let mut queue = vec![(String::new(), 0)];
        while let Some((rel, depth)) = queue.pop() {
            let Ok(mut entries) = fs.read_dir(&root.join(&rel)).await else { continue };
            entries.sort_by(|a, b| a.name.cmp(&b.name));
            if depth < DEPTH {
                // Reversed: popped in name order.
                for e in entries.iter().rev().filter(|e| e.is_dir && !e.is_symlink && !e.name.starts_with('.') && !SKIP.contains(&e.name.as_str())) {
                    queue.push((join(&rel, &e.name), depth + 1));
                }
            }
            dirs.push((rel, entries));
        }
        Scan { fs, root: root.to_path_buf(), dirs }
    }

    /// Whether the scanned folder `dir` holds the file `name`.
    pub fn has(&self, dir: &str, name: &str) -> bool {
        self.dirs.iter().any(|(d, e)| d == dir && e.iter().any(|e| e.name == name && !e.is_dir))
    }

    /// The scanned folders holding the file `name`, root first.
    pub fn dirs_with<'s>(&'s self, name: &'s str) -> impl Iterator<Item = &'s str> + 's {
        self.dirs.iter().filter(move |(_, e)| e.iter().any(|e| e.name == name && !e.is_dir)).map(|(d, _)| d.as_str())
    }

    /// The text of `rel` (relative to the root), if readable.
    pub async fn read(&self, rel: &str) -> Option<String> {
        String::from_utf8(self.fs.read(&self.root.join(rel)).await.ok()?).ok()
    }

    /// The entries of a folder relative to the root (scanned or not).
    pub async fn list(&self, rel: &str) -> Vec<DirEntry> {
        match self.dirs.iter().find(|(d, _)| d == rel) {
            Some((_, e)) => e.clone(),
            None => self.fs.read_dir(&self.root.join(rel)).await.unwrap_or_default(),
        }
    }
}

impl ProjectProfile {
    pub(crate) fn tech(&mut self, id: &str, label: &str, version: Option<String>) {
        if !self.technologies.iter().any(|t| t.id == id) {
            self.technologies.push(Tech { id: id.into(), label: label.into(), version, color: None });
        }
    }

    pub(crate) fn tool(&mut self, id: &str) {
        if !self.recommended_tools.iter().any(|t| t.id == id) {
            self.recommended_tools.push(tool_hint(id));
        }
    }
}

/// `name`, taken from a manifest or a file name, as one word of the line a task types into the shell (`shell_quote`:
/// a cloned project's names can never add a statement). A name with a control character is not offered: the profile's
/// warnings say which.
pub(crate) fn word(p: &mut ProjectProfile, what: &str, name: &str) -> Option<String> {
    match shell_quote(name) {
        Ok(w) => Some(w),
        Err(_) => {
            p.warnings.push(tr!("rs.project.detect.ignored_its_name_contains_a", what = what, a0 = name.escape_debug()));
            None
        }
    }
}

/// The major version of a dependency requirement (`^2.5.0`, `~1.8`, `2`, `>=3.12`): `2`, `1`, `3`.
pub(crate) fn major(spec: &str) -> Option<String> {
    let digits: String = spec.trim_start_matches(|c: char| !c.is_ascii_digit()).chars().take_while(char::is_ascii_digit).collect();
    (!digits.is_empty()).then_some(digits)
}

/// `name` is a program of the `PATH` (with `PATHEXT` on Windows). Looked up only: nothing is started.
pub fn on_path(name: &str) -> bool {
    which(name).is_some()
}

/// The program `name` of the `PATH` (with `PATHEXT` on Windows: `pnpm.cmd`), as a process can be started from it.
pub fn which(name: &str) -> Option<PathBuf> {
    which_in(name, &std::env::var_os("PATH")?)
}

/// `which` in the folders of `path` (a `PATH` value) instead of the IDE's own.
pub fn which_in(name: &str, path: &std::ffi::OsStr) -> Option<PathBuf> {
    let exts: Vec<String> = if cfg!(windows) {
        std::env::var("PATHEXT").unwrap_or_else(|_| ".EXE;.CMD;.BAT;.COM".into()).split(';').filter(|e| !e.is_empty()).map(str::to_lowercase).collect()
    } else {
        vec![String::new()]
    };
    std::env::split_paths(&path).find_map(|dir| exts.iter().map(|ext| dir.join(format!("{name}{ext}"))).find(|p| p.is_file()))
}

/// The tools a detector may recommend, and how to install each (the user's own system: shown, confirmed, typed in a
/// visible terminal; never run by the detection).
pub(crate) fn tool_hint(id: &str) -> ToolHint {
    let win = cfg!(windows);
    let (label, program, install): (&str, &str, Option<&str>) = match id {
        "cargo" => ("Rust (rustup)", "cargo", Some(if win { "winget install --id Rustlang.Rustup -e" } else { "curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh" })),
        "node" => ("Node.js", "node", Some(if win { "winget install --id OpenJS.NodeJS.LTS -e" } else { "brew install node" })),
        "pnpm" => ("pnpm", "pnpm", Some("corepack enable pnpm")),
        "yarn" => ("Yarn", "yarn", Some("corepack enable yarn")),
        "bun" => ("Bun", "bun", Some(if win { "winget install --id Oven-sh.Bun -e" } else { "curl -fsSL https://bun.sh/install | bash" })),
        "uv" => ("uv", "uv", Some(if win { "winget install --id astral-sh.uv -e" } else { "curl -LsSf https://astral.sh/uv/install.sh | sh" })),
        "python" => ("Python", if win { "python" } else { "python3" }, Some(if win { "winget install --id Python.Python.3.13 -e" } else { "brew install python" })),
        "cargo-tauri" => ("Tauri CLI (cargo tauri)", "cargo-tauri", Some("cargo install tauri-cli --version \"^2\" --locked")),
        "docker" => ("Docker", "docker", if win { Some("winget install --id Docker.DockerDesktop -e") } else { None }),
        _ => (id, id, None),
    };
    ToolHint { id: id.into(), label: label.into(), present: on_path(program), install: install.map(str::to_string) }
}

/// What the project at `root` is made of. Only reads (through `fs`); a manifest that cannot be read or parsed is
/// skipped, or reported in `warnings`.
pub async fn detect(fs: &dyn Fs, root: &Path, stacks: &[stack::StackDecl]) -> ProjectProfile {
    let scan = Scan::new(fs, root).await;
    let mut p = ProjectProfile::default();
    // Read once for the three detectors that look at `package.json`.
    let packages = node::packages(&scan).await;
    cargo::detect(&scan, &mut p).await;
    tauri::detect(&scan, &mut p, &packages).await;
    node::detect(&scan, &mut p, &packages).await;
    slint::detect(&scan, &mut p, &packages).await;
    python::detect(&scan, &mut p).await;
    compose::detect(&scan, &mut p).await;
    stack::detect(&scan, &mut p, stacks).await;
    if scan.has("", ".env.example") && !scan.has("", ".env") {
        p.warnings.push(tr!("rs.project.detect.env_example_without_env_copy").into());
    }
    // What the selector offers first: the app (Tauri), the package scripts, then Python and Cargo's per-target tasks.
    let rank = |s: &Script| match s.source {
        ScriptSource::Tauri => 0,
        ScriptSource::PackageJson => 1,
        ScriptSource::Uv => 2,
        ScriptSource::Cargo => 3,
        ScriptSource::Stack => 4,
    };
    p.scripts.sort_by_key(rank);
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use absinthe_core::fs::LocalFs;

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("fixtures").join(name)
    }

    async fn profile(name: &str) -> ProjectProfile {
        detect(&LocalFs, &fixture(name), &[]).await
    }

    fn techs(p: &ProjectProfile) -> Vec<(&str, Option<&str>)> {
        p.technologies.iter().map(|t| (t.id.as_str(), t.version.as_deref())).collect()
    }

    fn script<'p>(p: &'p ProjectProfile, label: &str) -> &'p Script {
        p.scripts.iter().find(|s| s.label == label).unwrap_or_else(|| panic!("no « {label} » in {:#?}", p.scripts))
    }

    fn tools(p: &ProjectProfile) -> Vec<&str> {
        p.recommended_tools.iter().map(|t| t.id.as_str()).collect()
    }

    #[tokio::test]
    async fn tauri_app() {
        let p = profile("tauri-app").await;
        assert_eq!(techs(&p), [("rust", Some("1.91")), ("tauri", Some("2")), ("react", None), ("vite", None)]);
        let pms: Vec<(PmKind, &str, Option<&str>)> = p.package_managers.iter().map(|m| (m.kind, m.dir.as_str(), m.lockfile.as_deref())).collect();
        assert_eq!(pms, [(PmKind::Cargo, "src-tauri", None), (PmKind::Pnpm, "", Some("pnpm-lock.yaml"))]);
        // The app first: the project's own Tauri CLI, through its package manager.
        assert_eq!(p.scripts[0], Script { id: "tauri::dev".into(), label: "tauri dev".into(), command: "pnpm exec tauri dev".into(), cwd: "".into(), source: ScriptSource::Tauri });
        assert_eq!(script(&p, "tauri build").command, "pnpm exec tauri build");
        assert_eq!(script(&p, "pnpm dev").command, "pnpm run dev");
        assert_eq!(script(&p, "cargo run -p tauri-app --bin tauri-app").cwd, "src-tauri");
        assert_eq!(tools(&p), ["cargo", "pnpm"]);
        assert!(p.recommended_tools.iter().all(|t| t.install.is_some()));
        assert!(p.warnings.is_empty(), "{:?}", p.warnings);
    }

    #[tokio::test]
    async fn next_pnpm() {
        let p = profile("next-pnpm").await;
        assert_eq!(techs(&p), [("next", Some("15")), ("react", None), ("tailwind", None)]);
        assert_eq!(p.package_managers, [PackageManager::new(PmKind::Pnpm, "".into(), Some("pnpm-lock.yaml".into()))]);
        let labels: Vec<&str> = p.scripts.iter().map(|s| s.label.as_str()).collect();
        assert_eq!(labels, ["pnpm dev", "pnpm build", "pnpm start", "pnpm lint"], "in package.json's order");
        assert_eq!(script(&p, "pnpm start"), &Script { id: "npm::start".into(), label: "pnpm start".into(), command: "pnpm run start".into(), cwd: "".into(), source: ScriptSource::PackageJson });
        let pnpm = p.recommended_tools.iter().find(|t| t.id == "pnpm").unwrap();
        assert_eq!(pnpm.install.as_deref(), Some("corepack enable pnpm"));
        assert_eq!(p.cargo, None);
    }

    #[tokio::test]
    async fn slint_app() {
        let p = profile("slint-app").await;
        assert_eq!(techs(&p), [("rust", None), ("slint", Some("1"))]);
        let cargo = p.cargo.as_ref().unwrap();
        assert_eq!(cargo.members, ["slint-app"]);
        let targets: Vec<(&str, &str)> = cargo.targets.iter().map(|t| (t.kind.as_str(), t.name.as_str())).collect();
        assert_eq!(targets, [("bin", "slint-app"), ("example", "gallery")]);
        assert_eq!(script(&p, "cargo run -p slint-app --example gallery").command, "cargo run -p slint-app --example gallery");
        assert_eq!(script(&p, "cargo test -p slint-app").source, ScriptSource::Cargo);
    }

    #[tokio::test]
    async fn uv_project() {
        let p = profile("uv-project").await;
        assert_eq!(techs(&p), [("python", Some("3.12"))]);
        assert_eq!(p.package_managers, [PackageManager::new(PmKind::Uv, "".into(), Some("uv.lock".into()))]);
        assert_eq!(p.scripts, [Script { id: "uv::api".into(), label: "uv run api".into(), command: "uv run api".into(), cwd: "".into(), source: ScriptSource::Uv }]);
        assert_eq!(tools(&p), ["uv"]);
    }

    #[tokio::test]
    async fn conflicting_lockfiles_reported() {
        let p = profile("two-lockfiles").await;
        // No silent choice: both managers listed, and a warning names both lockfiles.
        let kinds: Vec<PmKind> = p.package_managers.iter().map(|m| m.kind).collect();
        assert_eq!(kinds, [PmKind::Pnpm, PmKind::Npm]);
        assert_eq!(p.warnings.len(), 1, "{:?}", p.warnings);
        assert!(p.warnings[0].contains("package-lock.json") && p.warnings[0].contains("pnpm-lock.yaml"), "{}", p.warnings[0]);
        assert_eq!(script(&p, "pnpm test").command, "pnpm run test", "the warning says which one the scripts use");
        assert!(p.warnings[0].contains("pnpm"));
    }

    #[tokio::test]
    async fn compose_services_listed() {
        let p = profile("compose").await;
        let services: Vec<(&str, Option<&str>)> = p.services.iter().map(|s| (s.name.as_str(), s.image.as_deref())).collect();
        assert_eq!(services, [("db", Some("postgres:16")), ("cache", Some("redis:7-alpine")), ("api", None)]);
        assert_eq!(techs(&p), [("compose", None)]);
        assert_eq!(tools(&p), ["docker"]);
        assert_eq!(p.warnings, ["« .env.example » sans « .env » : copiez-le en « .env » et remplissez les valeurs."]);
    }

    #[tokio::test]
    async fn cargo_workspace_members_and_targets() {
        let dir = tempfile::tempdir().unwrap();
        let w = |rel: &str, text: &str| {
            let p = dir.path().join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        };
        w("Cargo.toml", "[workspace]\nmembers = [\"crates/*\", \"app\"]\nexclude = [\"crates/skip\"]\n\n[workspace.package]\nrust-version = \"1.85\"\n");
        w("rust-toolchain.toml", "[toolchain]\nchannel = \"1.91\"\n");
        w("Cargo.lock", "");
        w("crates/core/Cargo.toml", "[package]\nname = \"demo-core\"\nversion = \"0.1.0\"\n");
        w("crates/core/src/lib.rs", "");
        w("crates/core/tests/layout.rs", "");
        w("crates/core/benches/layout.rs", "");
        w("crates/skip/Cargo.toml", "[package]\nname = \"skipped\"\n");
        w("crates/notes/README.md", "");
        w("app/Cargo.toml", "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n\n[[bin]]\nname = \"extra\"\npath = \"src/extra.rs\"\n\n[[example]]\nname = \"tour\"\n");
        w("app/src/main.rs", "");
        w("app/src/bin/tool.rs", "");
        w("app/src/bin/multi/main.rs", "");
        w("app/examples/tour.rs", "");

        let p = detect(&LocalFs, dir.path(), &[]).await;
        let cargo = p.cargo.unwrap();
        assert_eq!(cargo.members, ["demo-core", "demo"], "globs expanded, excluded folder and folders without Cargo.toml skipped");
        let targets: Vec<(&str, &str, &str)> = cargo.targets.iter().map(|t| (t.package.as_str(), t.kind.as_str(), t.name.as_str())).collect();
        assert_eq!(
            targets,
            [
                ("demo-core", "test", "layout"),
                ("demo-core", "bench", "layout"),
                ("demo", "bin", "extra"),
                ("demo", "bin", "demo"),
                ("demo", "bin", "multi"),
                ("demo", "bin", "tool"),
                ("demo", "example", "tour"),
            ]
        );
        assert_eq!(p.technologies, [Tech { id: "rust".into(), label: "Rust".into(), version: Some("1.91".into()), color: None }], "the toolchain file wins");
        assert_eq!(p.package_managers, [PackageManager::new(PmKind::Cargo, "".into(), Some("Cargo.lock".into()))]);
        let labels: Vec<&str> = p.scripts.iter().map(|s| s.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "cargo test -p demo-core",
                "cargo test -p demo-core --test layout",
                "cargo bench -p demo-core --bench layout",
                "cargo test -p demo",
                "cargo run -p demo --bin extra",
                "cargo run -p demo --bin demo",
                "cargo run -p demo --bin multi",
                "cargo run -p demo --bin tool",
                "cargo run -p demo --example tour",
            ]
        );
        assert!(p.scripts.iter().all(|s| s.cwd.is_empty() && s.source == ScriptSource::Cargo), "run from the workspace");
        assert_eq!(p.scripts[1].id, "cargo:test:demo-core:layout");
    }

    #[tokio::test]
    async fn manifest_names_are_one_quoted_word_or_refused() {
        let dir = tempfile::tempdir().unwrap();
        let w = |rel: &str, text: &str| {
            let p = dir.path().join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        };
        // A cloned repository's names, made to add a statement to the task's shell line.
        w("package.json", r#"{ "scripts": { "dev": "vite", "build; calc": "x", "x$(calc)": "x", "fix l’erreur": "x", "a\nb": "x" } }"#);
        w("Cargo.toml", "[package]\nname = \"demo\"\n");
        w("src/bin/x$(calc).rs", "");
        let p = detect(&LocalFs, dir.path(), &[]).await;
        let command = |id: &str| p.scripts.iter().find(|s| s.id == id).map(|s| s.command.clone()).unwrap_or_else(|| panic!("no {id}: {:#?}", p.scripts));
        assert_eq!(command("npm::dev"), "npm run dev", "a plain name stays as it is");
        for key in ["build; calc", "x$(calc)", "fix l’erreur"] {
            let quoted = shell_quote(key).unwrap();
            assert!(quoted.starts_with('\'') && quoted.ends_with('\''), "{quoted}");
            assert_eq!(command(&format!("npm::{key}")), format!("npm run {quoted}"));
        }
        assert_eq!(command("cargo:bin:demo:x$(calc)"), "cargo run -p demo --bin 'x$(calc)'");
        assert!(p.cargo.as_ref().unwrap().targets.iter().any(|t| t.name == "x$(calc)"));
        // A control character cannot be quoted for a typed line: not offered, and said.
        assert!(!p.scripts.iter().any(|s| s.id.contains('\n')));
        assert_eq!(p.warnings, ["Script « a\\nb » ignoré : son nom contient un caractère de contrôle."]);
    }

    #[test]
    fn majors() {
        assert_eq!(major("^2.5.0").as_deref(), Some("2"));
        assert_eq!(major(">=3.12").as_deref(), Some("3"));
        assert_eq!(major("workspace:*"), None);
    }
}
