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
    /// The manifest's key when it is not the name: Cargo's rename (`json = { package = "serde_json" }`), uv's extras
    /// (`httpx[http2]`).
    pub rename: Option<String>,
    /// Cargo: `workspace = true` (its requirement is the workspace's `[workspace.dependencies]`).
    pub inherited: bool,
    /// Its platform: Cargo's `[target.'cfg(…)'.dependencies]`, uv's environment marker (`python_version < '3.11'`).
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
    /// uv: the dev dependencies are `[tool.uv] dev-dependencies` (the older form).
    #[serde(skip)]
    pub legacy_dev: bool,
}

impl Section {
    pub(crate) fn new(manager: PmKind, dir: &str, manifest: &str) -> Section {
        Section { manager, dir: dir.into(), manifest: join(dir, manifest), lockfile: None, deps: Vec::new(), error: None, note: None, missing: None, berry: false, legacy_dev: false }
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
                PmKind::Cargo => whole(cargo::check(&s, &crates).await),
                PmKind::Uv => whole(python::outdated(&dir).await),
                PmKind::Npm | PmKind::Pnpm | PmKind::Yarn | PmKind::Bun if !s.berry => node::check(s.manager, &dir).await,
                _ => (HashMap::new(), None),
            };
            (s.manager, s.dir, found, error)
        });
    }
    // `cargo audit` once per lockfile (a workspace's packages share it), beside the sections' checks.
    let mut locks: Vec<String> = sections.iter().filter(|s| s.manager == PmKind::Cargo && s.missing.is_none() && s.error.is_none()).filter_map(|s| s.lockfile.clone()).collect();
    locks.sort();
    locks.dedup();
    let mut audits = tokio::task::JoinSet::new();
    if crate::detect::on_path("cargo-audit") {
        for lock in locks {
            let root = root.to_path_buf();
            audits.spawn(async move {
                let result = cargo::audit(&root.join(Path::new(&lock).parent().unwrap_or(Path::new("")))).await;
                (lock, result)
            });
        }
    }
    let mut out = Checked::default();
    while let Some(Ok((manager, dir, found, error))) = set.join_next().await {
        out.found.extend(found.into_iter().map(|(name, f)| ((manager, dir.clone(), name), f)));
        if let Some(e) = error {
            out.errors.insert((manager, dir), e);
        }
    }
    while let Some(Ok((lock, result))) = audits.join_next().await {
        merge_audit(&mut out, sections, &lock, result);
    }
    out
}

/// A lockfile's `cargo audit`: its advisories go to the dependencies of the sections using that lockfile (same crate,
/// same version); a failed audit is said in those sections, their updates kept.
pub fn merge_audit(out: &mut Checked, sections: &[Section], lock: &str, result: Result<Vec<(String, String, Issue)>, String>) {
    for s in sections.iter().filter(|s| s.manager == PmKind::Cargo && s.lockfile.as_deref() == Some(lock)) {
        match &result {
            Ok(issues) => {
                for (name, version, issue) in issues {
                    if s.deps.iter().any(|d| &d.name == name && d.resolved.as_deref() == Some(version.as_str())) {
                        out.found.entry((PmKind::Cargo, s.dir.clone(), name.clone())).or_default().issues.push(issue.clone());
                    }
                }
            }
            Err(e) => {
                out.errors.entry((PmKind::Cargo, s.dir.clone())).or_insert_with(|| format!("Audit impossible : {e}"));
            }
        }
    }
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
                // shortcut: a name in two tables of one manifest (normal and dev) shares the check's result; it is
                // the same package, its versions are the same.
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
    /// `table`: the dependency's kind, for a name listed in two tables (normal and dev); the first one otherwise.
    Update {
        name: String,
        to: String,
        #[serde(default)]
        table: Option<DepKind>,
    },
    Remove {
        name: String,
        #[serde(default)]
        table: Option<DepKind>,
    },
}

impl Section {
    /// The dependency an action names: `name`, of kind `table` when given.
    pub(crate) fn dep(&self, name: &str, table: Option<DepKind>) -> Result<&Dependency, String> {
        self.deps.iter().find(|d| d.name == name && table.is_none_or(|t| t == d.kind)).ok_or_else(|| format!("« {name} » n’est pas une dépendance de {}.", self.manifest))
    }
}

/// The line typed in the terminal, the folder it runs in and the files it changes (relative to the root).
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CommandLine {
    pub line: String,
    pub cwd: String,
    pub touches: Vec<String>,
    /// What the command changes beyond the version, said in the confirmation (uv: the constraint becomes `>=`).
    pub note: Option<String>,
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
    let both = || [Some(section.manifest.clone()), section.lockfile.clone()].into_iter().flatten().collect::<Vec<_>>();
    let pm = section.manager;
    let mut note = None;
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
        (_, Action::Update { name, to, table }) => {
            let d = section.dep(name, *table)?;
            if d.kind == DepKind::Peer {
                return Err(format!("« {name} » est une peerDependency : son intervalle se change à la main dans package.json."));
            }
            legacy_dev(section, d)?;
            match pm {
                PmKind::Uv => {
                    // Its extras and environment marker stay; the constraint itself becomes `>=`.
                    let key = d.rename.as_deref().unwrap_or(name);
                    let marker = d.target.as_ref().map(|m| format!(" ; {m}")).unwrap_or_default();
                    if !d.requirement.is_empty() && d.requirement != format!(">={to}") {
                        note = Some(format!("La contrainte de « {name} » devient « >={to} » (actuellement « {} »).", d.requirement));
                    }
                    (format!("uv add {}{}", word(&format!("{key}>={to}{marker}"))?, if d.kind == DepKind::Dev { " --dev" } else { "" }), both())
                }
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
        (_, Action::Remove { name, table }) => {
            let d = section.dep(name, *table)?;
            if d.kind == DepKind::Peer {
                return Err(format!("« {name} » est une peerDependency : retirez-la à la main de package.json."));
            }
            legacy_dev(section, d)?;
            let verb = if pm == PmKind::Npm { "npm uninstall".to_string() } else { format!("{} remove", pm.name()) };
            let dev = if pm == PmKind::Uv && d.kind == DepKind::Dev { " --dev" } else { "" };
            (format!("{verb} {}{dev}", word(name)?), both())
        }
    };
    Ok(CommandLine { line, cwd: section.dir.clone(), touches, note })
}

/// uv writes `--dev` changes to `[dependency-groups]`: a dependency of the older `[tool.uv] dev-dependencies` would end
/// up declared twice.
fn legacy_dev(section: &Section, d: &Dependency) -> Result<(), String> {
    if section.legacy_dev && d.kind == DepKind::Dev {
        return Err(format!("« {} » est dans [tool.uv] dev-dependencies (ancien format) : uv l’écrirait dans [dependency-groups]. Changez-la à la main dans pyproject.toml, ou migrez vers [dependency-groups].", d.name));
    }
    Ok(())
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
        let update = |name: &str, to: &str| Action::Update { name: name.into(), to: to.into(), table: None };
        let remove = |name: &str| Action::Remove { name: name.into(), table: None };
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
        assert_eq!(c, CommandLine { line: "cargo update -p 'serde@1.0.228' --precise 1.0.229".into(), cwd: "app".into(), touches: vec!["Cargo.lock".into()], note: None });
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
        assert_eq!(c, CommandLine { line: "npm i '@types/node@22.0.0'".into(), cwd: "web".into(), touches: vec!["web/package.json".into(), "web/package-lock.json".into()], note: None });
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
        assert_eq!(command(&add("httpx", None, false), &uv).unwrap(), CommandLine { line: "uv add httpx".into(), cwd: "".into(), touches: vec!["pyproject.toml".into(), "uv.lock".into()], note: None });
        assert_eq!(line(&add("httpx", Some("0.28.1"), true), &uv).unwrap(), "uv add httpx==0.28.1 --dev");
        let c = command(&update("idna", "3.21"), &uv).unwrap();
        assert_eq!(c.line, "uv add 'idna>=3.21'");
        assert_eq!(c.note.as_deref(), Some("La contrainte de « idna » devient « >=3.21 » (actuellement « ==3.6 »)."), "said before confirming");
        assert_eq!(line(&update("iniconfig", "2.3.1"), &uv).unwrap(), "uv add 'iniconfig>=2.3.1' --dev");
        assert_eq!(line(&remove("iniconfig"), &uv).unwrap(), "uv remove iniconfig --dev");
        // Extras and the environment marker stay in the new requirement.
        let mut httpx = dep(PmKind::Uv, "", "httpx", DepKind::Normal, ">=0.27", Some("0.27.0"));
        httpx.rename = Some("httpx[http2]".into());
        httpx.target = Some("python_version > '3.8'".into());
        let uv2 = section(PmKind::Uv, "", "pyproject.toml", "uv.lock", vec![httpx, dep(PmKind::Uv, "", "pytest", DepKind::Dev, ">=8", Some("8.0.0"))]);
        assert_eq!(line(&update("httpx", "0.28.1"), &uv2).unwrap(), format!("uv add {}", shell_quote("httpx[http2]>=0.28.1 ; python_version > '3.8'").unwrap()));
        // `[tool.uv] dev-dependencies` (older form): uv would declare it a second time in `[dependency-groups]`.
        let legacy = Section { legacy_dev: true, ..uv2 };
        assert!(line(&update("pytest", "8.3.0"), &legacy).unwrap_err().contains("[tool.uv] dev-dependencies"));
        assert!(line(&remove("pytest"), &legacy).is_err());
        assert!(line(&update("httpx", "0.28.1"), &legacy).is_ok(), "not a dev dependency");

        // A name in two tables: the action says which.
        let both = section(PmKind::Cargo, "app", "Cargo.toml", "Cargo.lock", vec![
            dep(PmKind::Cargo, "app", "tokio", DepKind::Normal, "^1", Some("1.40.0")),
            dep(PmKind::Cargo, "app", "tokio", DepKind::Dev, "^1", Some("1.40.0")),
        ]);
        assert_eq!(line(&Action::Remove { name: "tokio".into(), table: Some(DepKind::Dev) }, &both).unwrap(), "cargo remove tokio --dev");
        assert_eq!(line(&remove("tokio"), &both).unwrap(), "cargo remove tokio", "the first one without it");
        assert!(line(&Action::Remove { name: "tokio".into(), table: Some(DepKind::Build) }, &both).is_err());

        // Names and versions from a cloned project or a registry: one quoted word, never an option or a statement.
        assert_eq!(line(&add("x; calc", None, false), &npm).unwrap(), "npm i 'x; calc'");
        assert!(line(&add("--registry=http://evil", None, false), &npm).is_err());
        assert!(line(&add("a\nb", None, false), &npm).is_err(), "a control character is refused");
        assert!(line(&update("absent", "1.0.0"), &npm).is_err(), "only a dependency of the section");
    }

    #[test]
    fn audit_failure_keeps_updates_and_each_lockfile_is_audited_once() {
        let app = section(PmKind::Cargo, "app", "Cargo.toml", "Cargo.lock", vec![dep(PmKind::Cargo, "app", "smallvec", DepKind::Normal, "=1.6.0", Some("1.6.0"))]);
        let lib = section(PmKind::Cargo, "lib", "Cargo.toml", "Cargo.lock", vec![dep(PmKind::Cargo, "lib", "itoa", DepKind::Normal, "^1", Some("1.0.1"))]);
        let (app, lib) = (Section { lockfile: Some("Cargo.lock".into()), ..app }, Section { lockfile: Some("Cargo.lock".into()), ..lib });
        let other = section(PmKind::Cargo, "tools", "Cargo.toml", "Cargo.lock", vec![dep(PmKind::Cargo, "tools", "smallvec", DepKind::Normal, "=1.6.0", Some("1.6.0"))]);
        let sections = vec![app, lib, other];
        let mut checked = Checked::default();
        let latest = Found { latest: Some("1.15.0".into()), latest_compatible: Some("1.6.0".into()), ..Found::default() };
        checked.found.insert((PmKind::Cargo, "app".into(), "smallvec".into()), latest.clone());

        // An audit that fails: said in both sections of that lockfile, the crates.io results kept.
        let mut failed = checked.clone();
        merge_audit(&mut failed, &sections, "Cargo.lock", Err("advisory-db injoignable".into()));
        assert_eq!(failed.found[&(PmKind::Cargo, "app".into(), "smallvec".into())], latest);
        assert_eq!(failed.errors.len(), 2);
        assert_eq!(failed.errors[&(PmKind::Cargo, "lib".into())], "Audit impossible : advisory-db injoignable");
        assert!(!failed.errors.contains_key(&(PmKind::Cargo, "tools".into())), "another lockfile");

        // One that succeeds: the advisory goes to the same crate and version of that lockfile's sections only.
        let issue = Issue { severity: "vulnerability".into(), id: "RUSTSEC-2021-0003".into(), title: "t".into(), url: None };
        merge_audit(&mut checked, &sections, "Cargo.lock", Ok(vec![("smallvec".into(), "1.6.0".into(), issue.clone()), ("itoa".into(), "0.4.8".into(), issue.clone())]));
        let app_found = &checked.found[&(PmKind::Cargo, "app".into(), "smallvec".into())];
        assert_eq!((app_found.latest.as_deref(), app_found.issues.len()), (Some("1.15.0"), 1));
        assert!(!checked.found.contains_key(&(PmKind::Cargo, "lib".into(), "itoa".into())), "another version");
        assert!(!checked.found.contains_key(&(PmKind::Cargo, "tools".into(), "smallvec".into())));
    }

    #[test]
    fn apply_keeps_results_across_a_new_listing() {
        let crates = registry::Crates::default();
        crates.remember("semver", ["0.11.0", "1.0.27", "1.0.28"].iter().map(|v| semver::Version::parse(v).unwrap()).collect());
        let mut checked = Checked::default();
        checked.found.insert((PmKind::Pnpm, "".into(), "left-pad".into()), Found { current: Some("1.1.0".into()), latest: Some("1.3.0".into()), latest_compatible: Some("1.1.0".into()), issues: Vec::new() });
        checked.found.insert((PmKind::Uv, "".into(), "typing-extensions".into()), Found { latest: Some("4.12.0".into()), ..Found::default() });
        checked.errors.insert((PmKind::Npm, "web".into()), "npm outdated : E404".into());
        // A new listing (the manifest changed): fresh sections, nothing checked in them.
        let mut sections = vec![
            section(PmKind::Pnpm, "", "package.json", "pnpm-lock.yaml", vec![dep(PmKind::Pnpm, "", "left-pad", DepKind::Dev, "1.1.0", None)]),
            section(PmKind::Uv, "", "pyproject.toml", "uv.lock", vec![dep(PmKind::Uv, "", "Typing_Extensions", DepKind::Normal, ">=4", Some("4.0.0"))]),
            section(PmKind::Npm, "web", "package.json", "package-lock.json", Vec::new()),
            // `cargo add semver@1.0.28` changed the requirement: its compatible version follows, from the cache.
            section(PmKind::Cargo, "app", "Cargo.toml", "Cargo.lock", vec![dep(PmKind::Cargo, "app", "semver", DepKind::Dev, "^1.0.27", Some("1.0.27"))]),
        ];
        apply(&mut sections, &checked, &crates);
        let d = &sections[0].deps[0];
        assert_eq!((d.resolved.as_deref(), d.latest.as_deref()), (Some("1.1.0"), Some("1.3.0")), "installed from outdated when node_modules said nothing");
        assert_eq!(sections[1].deps[0].latest.as_deref(), Some("4.12.0"), "uv names normalized");
        assert_eq!(sections[2].error.as_deref(), Some("npm outdated : E404"));
        let s = &sections[3].deps[0];
        assert_eq!((s.latest.as_deref(), s.latest_compatible.as_deref()), (Some("1.0.28"), Some("1.0.28")));
    }
}
