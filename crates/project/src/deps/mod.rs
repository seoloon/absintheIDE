//! Dependencies (conception phase 3 §6): listed from the manifests and lockfiles (no network), checked against the
//! registries on demand (network), and changed only by the manager's own command (`command`), which the window shows,
//! the user confirms and a visible terminal runs: the IDE never writes a manifest or a lockfile itself.

pub mod cargo;
pub mod node;
pub mod python;
pub mod registry;

use std::collections::HashMap;
use std::path::Path;
use std::process::{Output, Stdio};
use std::sync::Arc;
use std::time::Duration;

use absinthe_core::fs::Fs;
use absinthe_core::process::shell_quote;
use serde::{Deserialize, Serialize};

use crate::detect::{join, tool_hint, which, PmKind, ProjectProfile, Scan, ToolHint};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum DepKind {
    Normal,
    Dev,
    Build,
    Optional,
    Peer,
}

/// A known vulnerability or warning (`npm audit`, `pnpm audit`, `cargo audit`). `severity`: `critical`, `high`,
/// `moderate`, `low`, `info` as the tool says; `vulnerability` / `unmaintained`… for `cargo audit`.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Issue {
    pub severity: String,
    pub id: String,
    pub title: String,
    pub url: Option<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Dependency {
    pub name: String,
    pub manager: PmKind,
    /// Folder of its manifest, relative to the root, `/`-separated (`""`: the root).
    pub dir: String,
    pub kind: DepKind,
    /// As the manifest asks (`^1.0.100`, `1.2.0`, `>=1.15,<1.17`).
    pub requirement: String,
    /// The version the lockfile (or `node_modules`) holds.
    pub resolved: Option<String>,
    /// After « Vérifier les mises à jour »: the registry's latest release, and the latest one the requirement allows.
    pub latest: Option<String>,
    pub latest_compatible: Option<String>,
    pub issues: Vec<Issue>,
    /// Cargo: the manifest's key when renamed (`json = { package = "serde_json" }`).
    pub rename: Option<String>,
    /// Cargo: `workspace = true` (its requirement is the workspace's `[workspace.dependencies]`).
    pub inherited: bool,
    /// Cargo: the platform of a `[target.'cfg(…)'.dependencies]` entry.
    pub target: Option<String>,
    /// From the manager's registry (crates.io, npm, PyPI): it has a latest version and a page there.
    pub registry: bool,
}

/// One manager in one folder: its dependencies, or why they could not be listed.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Section {
    pub manager: PmKind,
    /// Where the manager's commands run, relative to the root.
    pub dir: String,
    /// The manifest and the lockfile its commands change, relative to the root.
    pub manifest: String,
    pub lockfile: Option<String>,
    pub deps: Vec<Dependency>,
    pub error: Option<String>,
    /// Something not supported here (yarn berry's `outdated`, pip).
    pub note: Option<String>,
    /// The manager is not in the `PATH`: how to install it.
    pub missing: Option<ToolHint>,
    /// Yarn 2+ (`.yarnrc.yml`, `packageManager: yarn@4…`): `yarn up`, no `outdated`.
    #[serde(skip)]
    pub berry: bool,
}

impl Section {
    pub(crate) fn new(manager: PmKind, dir: &str, manifest: &str) -> Section {
        Section { manager, dir: dir.into(), manifest: join(dir, manifest), lockfile: None, deps: Vec::new(), error: None, note: None, missing: None, berry: false }
    }

    /// When the manager's program (`cargo`, `node` for npm…) is not in the `PATH`: the hint to install it.
    pub(crate) fn check_tool(&mut self, program: &str, tool: &str) -> bool {
        if which(program).is_some() {
            return true;
        }
        self.missing = Some(tool_hint(tool));
        false
    }
}

/// Every manager's dependencies, folder by folder: Cargo workspaces (`cargo metadata --no-deps --locked --offline`
/// and `Cargo.lock`), each `package.json` (its `node_modules`), uv projects (`uv.lock`). Nothing goes to the network.
pub async fn list(fs: &dyn Fs, root: &Path, profile: &ProjectProfile) -> Vec<Section> {
    let scan = Scan::new(fs, root).await;
    let mut out = Vec::new();
    for m in &profile.package_managers {
        match m.kind {
            PmKind::Cargo => out.extend(cargo::list(fs, root, &m.dir).await),
            PmKind::Uv => out.push(python::list(&scan, &m.dir).await),
            PmKind::Pip => {
                let mut s = Section::new(PmKind::Pip, &m.dir, "requirements.txt");
                s.note = Some("pip (requirements.txt) : non pris en charge, seuls les projets uv (pyproject.toml) sont listés.".into());
                out.push(s);
            }
            _ => {}
        }
    }
    out.extend(node::list_all(&scan).await);
    out
}

/// What « Vérifier les mises à jour » found, by dependency (`manager`, `dir`, `name`), and why a section's check failed.
#[derive(Default, Clone, Debug)]
pub struct Checked {
    pub found: HashMap<(PmKind, String, String), Found>,
    pub errors: HashMap<(PmKind, String), String>,
}

#[derive(Default, Clone, Debug, PartialEq)]
pub struct Found {
    pub current: Option<String>,
    pub latest: Option<String>,
    pub latest_compatible: Option<String>,
    pub issues: Vec<Issue>,
}

/// Each section's registry: crates.io's sparse index (versions cached for the session, `crates`), `<pm> outdated`
/// and `npm` / `pnpm audit`, `cargo audit` when installed, `uv pip list --outdated`. Network: on demand only. The
/// sections are checked side by side; each process ends with the future (dropped: killed with its job).
pub async fn check(root: &Path, sections: &[Section], crates: Arc<registry::Crates>) -> Checked {
    let mut set = tokio::task::JoinSet::new();
    for s in sections.iter().filter(|s| s.missing.is_none() && s.error.is_none()) {
        let (s, root, crates) = (s.clone(), root.to_path_buf(), crates.clone());
        set.spawn(async move {
            let dir = root.join(&s.dir);
            let whole = |r: Result<HashMap<String, Found>, String>| r.map_or_else(|e| (HashMap::new(), Some(e)), |f| (f, None));
            let (found, error) = match s.manager {
                PmKind::Cargo => whole(cargo::check(&root, &s, &crates).await),
                PmKind::Uv => whole(python::outdated(&dir).await),
                PmKind::Npm | PmKind::Pnpm | PmKind::Yarn | PmKind::Bun if !s.berry => node::check(s.manager, &dir).await,
                _ => (HashMap::new(), None),
            };
            (s.manager, s.dir, found, error)
        });
    }
    let mut out = Checked::default();
    while let Some(Ok((manager, dir, found, error))) = set.join_next().await {
        out.found.extend(found.into_iter().map(|(name, f)| ((manager, dir.clone(), name), f)));
        if let Some(e) = error {
            out.errors.insert((manager, dir), e);
        }
    }
    out
}

/// `sections` with what the last check found (kept across reloads: a manifest changed, the list is read again).
/// A Cargo dependency's compatible version follows its requirement as it is now (the session's cached index).
pub fn apply(sections: &mut [Section], checked: &Checked, crates: &registry::Crates) {
    for s in sections.iter_mut() {
        if let Some(e) = checked.errors.get(&(s.manager, s.dir.clone())) {
            s.error = Some(e.clone());
        }
        for d in s.deps.iter_mut() {
            let key = (d.manager, d.dir.clone(), python::normalize_if(d.manager, &d.name));
            if let Some(f) = checked.found.get(&key) {
                d.latest = f.latest.clone();
                d.latest_compatible = f.latest_compatible.clone();
                d.issues = f.issues.clone();
                if d.resolved.is_none() {
                    d.resolved = f.current.clone();
                }
            }
            if d.manager == PmKind::Cargo && d.registry
                && let Some(versions) = crates.cached(&d.name)
            {
                (d.latest, d.latest_compatible) = registry::pick(&versions, &d.requirement);
            }
        }
    }
}

/// What the user asks of a manager.
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Action {
    Add { name: String, version: Option<String>, dev: bool },
    Update { name: String, to: String },
    Remove { name: String },
}

/// The line typed in the terminal, the folder it runs in and the files it changes (relative to the root).
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CommandLine {
    pub line: String,
    pub cwd: String,
    pub touches: Vec<String>,
}

/// One word of the line: shell-quoted (a cloned project's names never add a statement), never an option (`-…`).
fn word(s: &str) -> Result<String, String> {
    if s.is_empty() || s.starts_with('-') {
        return Err(format!("« {} » : nom ou version refusé dans une commande.", s.escape_debug()));
    }
    shell_quote(s)
}

/// The manager's command for `action` in `section` (`cargo add serde@1.0.210`, `pnpm add -D vitest`, `uv add httpx`):
/// shown, confirmed, then typed in a terminal of `section.dir`. Never an edit of a file by the IDE.
pub fn command(action: &Action, section: &Section) -> Result<CommandLine, String> {
    let dep = |name: &str| section.deps.iter().find(|d| d.name == name).ok_or_else(|| format!("« {name} » n’est pas une dépendance de {}.", section.manifest));
    let both = || [Some(section.manifest.clone()), section.lockfile.clone()].into_iter().flatten().collect::<Vec<_>>();
    let pm = section.manager;
    let (line, touches) = match (pm, action) {
        (PmKind::Pip, _) => return Err("pip : non pris en charge (utilisez uv).".into()),
        (PmKind::Cargo, _) => return cargo::command(action, section),
        (_, Action::Add { name, version, dev }) => {
            let spec = match (version, pm) {
                (Some(v), PmKind::Uv) => word(&format!("{name}=={v}"))?,
                (Some(v), _) => word(&format!("{name}@{v}"))?,
                (None, _) => word(name)?,
            };
            let dev_flag = match pm {
                PmKind::Npm | PmKind::Pnpm => " -D",
                PmKind::Yarn | PmKind::Uv => " --dev",
                _ => " -d",
            };
            let verb = if pm == PmKind::Npm { "npm i".to_string() } else { format!("{} add", pm.name()) };
            (format!("{verb} {spec}{}", if *dev { dev_flag } else { "" }), both())
        }
        (_, Action::Update { name, to }) => {
            let d = dep(name)?;
            if d.kind == DepKind::Peer {
                return Err(format!("« {name} » est une peerDependency : son intervalle se change à la main dans package.json."));
            }
            match pm {
                PmKind::Uv => (format!("uv add {}{}", word(&format!("{name}>={to}"))?, if d.kind == DepKind::Dev { " --dev" } else { "" }), both()),
                _ => {
                    let verb = match pm {
                        PmKind::Npm => "npm i",
                        PmKind::Pnpm => "pnpm up",
                        PmKind::Yarn if section.berry => "yarn up",
                        PmKind::Yarn => "yarn upgrade",
                        _ => "bun update",
                    };
                    (format!("{verb} {}", word(&format!("{name}@{to}"))?), both())
                }
            }
        }
        (_, Action::Remove { name }) => {
            let d = dep(name)?;
            if d.kind == DepKind::Peer {
                return Err(format!("« {name} » est une peerDependency : retirez-la à la main de package.json."));
            }
            let verb = if pm == PmKind::Npm { "npm uninstall".to_string() } else { format!("{} remove", pm.name()) };
            let dev = if pm == PmKind::Uv && d.kind == DepKind::Dev { " --dev" } else { "" };
            (format!("{verb} {}{dev}", word(name)?), both())
        }
    };
    Ok(CommandLine { line, cwd: section.dir.clone(), touches })
}

/// `program args` in `cwd`: no console window, held by a job, killed when the future is dropped or after `limit`.
/// The output is returned whatever the exit code (`npm outdated` exits with 1 when something is outdated).
pub(crate) async fn run(program: &str, args: &[&str], cwd: &Path, limit: Duration) -> Result<Output, String> {
    let path = which(program).ok_or_else(|| format!("« {program} » est introuvable dans le PATH."))?;
    let mut cmd = absinthe_core::process::command(&path);
    cmd.args(args).current_dir(cwd).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    cmd.env("NO_COLOR", "1").env("FORCE_COLOR", "0").env("CARGO_TERM_COLOR", "never").env("NPM_CONFIG_UPDATE_NOTIFIER", "false");
    let child = cmd.spawn().map_err(|e| format!("{program} : {e}"))?;
    let _job = absinthe_core::process::hold(&child);
    match tokio::time::timeout(limit, child.wait_with_output()).await {
        Ok(out) => out.map_err(|e| format!("{program} : {e}")),
        Err(_) => Err(format!("{program} {} n’a pas répondu en {} s.", args.join(" "), limit.as_secs())),
    }
}

/// What a failed command said, for the section's message: the last lines of its error output, else the first line
/// of its output (pnpm writes its errors there).
pub(crate) fn failure(program: &str, out: &Output) -> String {
    let lines = |b: &[u8]| String::from_utf8_lossy(b).lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_string).collect::<Vec<_>>();
    let err = lines(&out.stderr);
    let said = if err.is_empty() { lines(&out.stdout).into_iter().next().unwrap_or_default() } else { err[err.len().saturating_sub(3)..].join(" ") };
    if said.is_empty() { format!("{program} a échoué ({}).", out.status) } else { format!("{program} : {said}") }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::path::PathBuf;

    pub fn fixture(name: &str) -> String {
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/deps").join(name);
        std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
    }

    pub fn dep(manager: PmKind, dir: &str, name: &str, kind: DepKind, requirement: &str, resolved: Option<&str>) -> Dependency {
        Dependency {
            name: name.into(), manager, dir: dir.into(), kind, requirement: requirement.into(), resolved: resolved.map(str::to_string),
            latest: None, latest_compatible: None, issues: Vec::new(), rename: None, inherited: false, target: None, registry: true,
        }
    }

    fn section(manager: PmKind, dir: &str, manifest: &str, lockfile: &str, deps: Vec<Dependency>) -> Section {
        let mut s = Section::new(manager, dir, manifest);
        s.lockfile = Some(join(dir, lockfile));
        s.deps = deps;
        s
    }

    #[test]
    fn commands_per_manager() {
        let add = |name: &str, version: Option<&str>, dev| Action::Add { name: name.into(), version: version.map(str::to_string), dev };
        let update = |name: &str, to: &str| Action::Update { name: name.into(), to: to.into() };
        let remove = |name: &str| Action::Remove { name: name.into() };
        let line = |a: &Action, s: &Section| command(a, s).map(|c| c.line);

        // Cargo: within the requirement, the lockfile only; beyond it, `cargo add` (with the dependency's table).
        let mut serde = dep(PmKind::Cargo, "app", "serde", DepKind::Normal, "^1.0.100", Some("1.0.228"));
        serde.inherited = true;
        let mut json = dep(PmKind::Cargo, "app", "serde_json", DepKind::Normal, "^1.0", Some("1.0.140"));
        json.rename = Some("json".into());
        let semver = dep(PmKind::Cargo, "app", "semver", DepKind::Dev, "^0.11", Some("0.11.0"));
        let mut winapi = dep(PmKind::Cargo, "app", "windows-sys", DepKind::Build, "^0.52", Some("0.52.0"));
        winapi.target = Some("cfg(windows)".into());
        let cargo = section(PmKind::Cargo, "app", "Cargo.toml", "../Cargo.lock", vec![serde, json, semver, winapi]);
        let cargo = Section { lockfile: Some("Cargo.lock".into()), ..cargo };
        let c = command(&update("serde", "1.0.229"), &cargo).unwrap();
        assert_eq!(c, CommandLine { line: "cargo update -p 'serde@1.0.228' --precise 1.0.229".into(), cwd: "app".into(), touches: vec!["Cargo.lock".into()] });
        assert!(line(&update("serde", "2.0.0"), &cargo).unwrap_err().contains("[workspace.dependencies]"), "inherited: never replaced by a member's own requirement");
        let c = command(&update("serde_json", "2.0.0"), &cargo).unwrap();
        assert_eq!(c.line, "cargo add 'serde_json@2.0.0' --rename json");
        assert_eq!(c.touches, ["app/Cargo.toml", "Cargo.lock"]);
        assert_eq!(line(&update("semver", "1.0.28"), &cargo).unwrap(), "cargo add 'semver@1.0.28' --dev");
        assert_eq!(line(&update("windows-sys", "0.61.0"), &cargo).unwrap(), "cargo add 'windows-sys@0.61.0' --build --target 'cfg(windows)'");
        assert_eq!(line(&add("anyhow", Some("1.0.100"), false), &cargo).unwrap(), "cargo add 'anyhow@1.0.100'");
        assert_eq!(line(&add("insta", None, true), &cargo).unwrap(), "cargo add insta --dev");
        assert_eq!(line(&remove("serde_json"), &cargo).unwrap(), "cargo remove json");
        assert_eq!(line(&remove("semver"), &cargo).unwrap(), "cargo remove semver --dev");
        assert_eq!(line(&remove("windows-sys"), &cargo).unwrap(), "cargo remove windows-sys --build --target 'cfg(windows)'");

        let node = |pm: PmKind, lock: &str| {
            let mut peer = dep(pm, "web", "react", DepKind::Peer, "^19", None);
            peer.registry = true;
            section(pm, "web", "package.json", lock, vec![dep(pm, "web", "@types/node", DepKind::Dev, "^20", Some("20.1.0")), dep(pm, "web", "left-pad", DepKind::Normal, "1.1.0", Some("1.1.0")), peer])
        };
        let npm = node(PmKind::Npm, "package-lock.json");
        assert_eq!(line(&add("vitest", None, true), &npm).unwrap(), "npm i vitest -D");
        let c = command(&update("@types/node", "22.0.0"), &npm).unwrap();
        assert_eq!(c, CommandLine { line: "npm i '@types/node@22.0.0'".into(), cwd: "web".into(), touches: vec!["web/package.json".into(), "web/package-lock.json".into()] });
        assert_eq!(line(&remove("left-pad"), &npm).unwrap(), "npm uninstall left-pad");
        let pnpm = node(PmKind::Pnpm, "pnpm-lock.yaml");
        assert_eq!(line(&add("vitest", Some("3.0.0"), true), &pnpm).unwrap(), "pnpm add 'vitest@3.0.0' -D");
        assert_eq!(line(&update("left-pad", "1.3.0"), &pnpm).unwrap(), "pnpm up 'left-pad@1.3.0'");
        assert_eq!(line(&remove("left-pad"), &pnpm).unwrap(), "pnpm remove left-pad");
        let yarn = node(PmKind::Yarn, "yarn.lock");
        assert_eq!(line(&add("vitest", None, true), &yarn).unwrap(), "yarn add vitest --dev");
        assert_eq!(line(&update("left-pad", "1.3.0"), &yarn).unwrap(), "yarn upgrade 'left-pad@1.3.0'");
        assert_eq!(line(&update("left-pad", "1.3.0"), &Section { berry: true, ..yarn.clone() }).unwrap(), "yarn up 'left-pad@1.3.0'");
        assert_eq!(line(&remove("left-pad"), &yarn).unwrap(), "yarn remove left-pad");
        let bun = node(PmKind::Bun, "bun.lock");
        assert_eq!(line(&add("vitest", None, true), &bun).unwrap(), "bun add vitest -d");
        assert_eq!(line(&update("left-pad", "1.3.0"), &bun).unwrap(), "bun update 'left-pad@1.3.0'");
        assert_eq!(line(&remove("left-pad"), &bun).unwrap(), "bun remove left-pad");
        assert!(line(&update("react", "20.0.0"), &npm).is_err(), "a peer dependency is the user's to edit");

        let uv = section(PmKind::Uv, "", "pyproject.toml", "uv.lock", vec![dep(PmKind::Uv, "", "idna", DepKind::Normal, "==3.6", Some("3.6")), dep(PmKind::Uv, "", "iniconfig", DepKind::Dev, "==2.0.0", Some("2.0.0"))]);
        assert_eq!(command(&add("httpx", None, false), &uv).unwrap(), CommandLine { line: "uv add httpx".into(), cwd: "".into(), touches: vec!["pyproject.toml".into(), "uv.lock".into()] });
        assert_eq!(line(&add("httpx", Some("0.28.1"), true), &uv).unwrap(), "uv add httpx==0.28.1 --dev");
        assert_eq!(line(&update("idna", "3.21"), &uv).unwrap(), "uv add 'idna>=3.21'");
        assert_eq!(line(&update("iniconfig", "2.3.1"), &uv).unwrap(), "uv add 'iniconfig>=2.3.1' --dev");
        assert_eq!(line(&remove("iniconfig"), &uv).unwrap(), "uv remove iniconfig --dev");

        // Names and versions from a cloned project or a registry: one quoted word, never an option or a statement.
        assert_eq!(line(&add("x; calc", None, false), &npm).unwrap(), "npm i 'x; calc'");
        assert!(line(&add("--registry=http://evil", None, false), &npm).is_err());
        assert!(line(&add("a\nb", None, false), &npm).is_err(), "a control character is refused");
        assert!(line(&update("absent", "1.0.0"), &npm).is_err(), "only a dependency of the section");
    }
}
