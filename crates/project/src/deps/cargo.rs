//! Cargo: `cargo metadata --format-version 1 --no-deps --locked --offline` (requirements as Cargo reads them:
//! `workspace = true` resolved, renames, targets) and `Cargo.lock` (versions); crates.io's index for the latest ones,
//! `cargo audit --json` when it is installed. `cargo metadata` never writes the lockfile with these flags.

use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use absinthe_core::fs::Fs;
use semver::{Version, VersionReq};
use serde::Deserialize;
use toml::Table;

use super::registry::Crates;
use super::{run, word, Action, CommandLine, DepKind, Dependency, Found, Issue, Section};
use crate::detect::{join, PmKind};

#[derive(Deserialize)]
struct Metadata {
    packages: Vec<Package>,
    workspace_root: String,
}

#[derive(Deserialize)]
struct Package {
    manifest_path: String,
    dependencies: Vec<MetaDep>,
}

#[derive(Deserialize)]
struct MetaDep {
    name: String,
    req: String,
    kind: Option<String>,
    rename: Option<String>,
    #[serde(default)]
    optional: bool,
    source: Option<String>,
    target: Option<String>,
}

#[derive(Deserialize)]
struct Lock {
    #[serde(default)]
    package: Vec<LockPackage>,
}

#[derive(Deserialize)]
struct LockPackage {
    name: String,
    version: String,
}

const CRATES_IO: [&str; 2] = ["registry+https://github.com/rust-lang/crates.io-index", "sparse+https://index.crates.io/"];

/// `path`, below `base` (both as Cargo writes them), `/`-separated.
fn below(path: &str, base: &str) -> String {
    path.strip_prefix(base).unwrap_or(path).replace('\\', "/").trim_matches('/').to_string()
}

/// Whether `key` is `workspace = true` in the manifest's table for its kind and target.
fn inherited(manifest: Option<&Table>, kind: Option<&str>, target: Option<&str>, key: &str) -> bool {
    let table = match kind {
        Some("dev") => "dev-dependencies",
        Some("build") => "build-dependencies",
        _ => "dependencies",
    };
    let mut t = manifest;
    if let Some(target) = target {
        t = t.and_then(|m| m.get("target")?.as_table()?.get(target)?.as_table());
    }
    t.and_then(|m| m.get(table)?.as_table()?.get(key)?.get("workspace")?.as_bool()) == Some(true)
}

/// The sections of a Cargo workspace (one per package with dependencies) from `cargo metadata`'s output `meta`, its
/// `Cargo.lock` and the packages' manifests (text, by folder relative to the root). `dir`: the workspace's folder.
pub fn parse(meta: &str, lock: Option<&str>, dir: &str, manifests: &HashMap<String, String>) -> Result<Vec<Section>, String> {
    let meta: Metadata = serde_json::from_str(meta).map_err(|e| format!("cargo metadata illisible : {e}"))?;
    let mut locked: HashMap<String, Vec<Version>> = HashMap::new();
    if let Some(lock) = lock.and_then(|l| toml::from_str::<Lock>(l).ok()) {
        for p in lock.package {
            if let Ok(v) = Version::parse(&p.version) {
                locked.entry(p.name).or_default().push(v);
            }
        }
    }
    let lockfile = lock.map(|_| join(dir, "Cargo.lock"));
    let mut out = Vec::new();
    for p in &meta.packages {
        let member = join(dir, &below(p.manifest_path.trim_end_matches("Cargo.toml"), &meta.workspace_root));
        let manifest = manifests.get(&member).and_then(|t| t.parse::<Table>().ok());
        let mut section = Section::new(PmKind::Cargo, &member, "Cargo.toml");
        section.lockfile = lockfile.clone();
        // Path dependencies are the project's own packages: nothing to update.
        for d in p.dependencies.iter().filter(|d| d.source.is_some()) {
            let kind = match d.kind.as_deref() {
                Some("dev") => DepKind::Dev,
                Some("build") => DepKind::Build,
                _ if d.optional => DepKind::Optional,
                _ => DepKind::Normal,
            };
            let req = VersionReq::parse(&d.req).ok();
            // The lockfile's version the requirement allows (a crate may be there in several majors).
            let resolved = locked.get(&d.name).and_then(|vs| match &req {
                Some(r) => vs.iter().filter(|v| r.matches(v)).max(),
                None => vs.iter().max(),
            });
            let key = d.rename.as_deref().unwrap_or(&d.name);
            section.deps.push(Dependency {
                name: d.name.clone(),
                manager: PmKind::Cargo,
                dir: member.clone(),
                kind,
                requirement: d.req.clone(),
                resolved: resolved.map(Version::to_string),
                latest: None,
                latest_compatible: None,
                issues: Vec::new(),
                rename: d.rename.clone(),
                inherited: inherited(manifest.as_ref(), d.kind.as_deref(), d.target.as_deref(), key),
                target: d.target.clone(),
                registry: d.source.as_deref().is_some_and(|s| CRATES_IO.contains(&s)),
            });
        }
        out.push(section);
    }
    Ok(out)
}

/// The workspace (or lone package) of `dir`: `cargo metadata` in it (no network, the lockfile untouched).
pub async fn list(fs: &dyn Fs, root: &Path, dir: &str) -> Vec<Section> {
    let mut failed = Section::new(PmKind::Cargo, dir, "Cargo.toml");
    if !failed.check_tool("cargo", "cargo") {
        return vec![failed];
    }
    let args = ["metadata", "--format-version", "1", "--no-deps", "--locked", "--offline"];
    let out = match run("cargo", &args, &root.join(dir), Duration::from_secs(60)).await {
        Ok(o) if o.status.success() => o,
        Ok(o) => {
            failed.error = Some(super::failure("cargo metadata", &o));
            return vec![failed];
        }
        Err(e) => {
            failed.error = Some(e);
            return vec![failed];
        }
    };
    let meta = String::from_utf8_lossy(&out.stdout);
    let lock = fs.read(&root.join(dir).join("Cargo.lock")).await.ok().map(|b| String::from_utf8_lossy(&b).into_owned());
    // The members' manifests, for `workspace = true` (Cargo's output has the requirement it stands for).
    let mut manifests = HashMap::new();
    if let Ok(m) = serde_json::from_str::<Metadata>(&meta) {
        for p in m.packages {
            let member = join(dir, &below(p.manifest_path.trim_end_matches("Cargo.toml"), &m.workspace_root));
            if let Ok(text) = fs.read(Path::new(&p.manifest_path)).await {
                manifests.insert(member, String::from_utf8_lossy(&text).into_owned());
            }
        }
    }
    parse(&meta, lock.as_deref(), dir, &manifests).unwrap_or_else(|e| {
        failed.error = Some(e);
        vec![failed]
    })
}

#[derive(Deserialize)]
struct Audit {
    vulnerabilities: AuditList,
    #[serde(default)]
    warnings: HashMap<String, Vec<AuditItem>>,
}

#[derive(Deserialize)]
struct AuditList {
    list: Vec<AuditItem>,
}

#[derive(Deserialize)]
struct AuditItem {
    advisory: Option<Advisory>,
    package: AuditPackage,
}

#[derive(Deserialize)]
struct Advisory {
    id: String,
    title: String,
    url: Option<String>,
}

#[derive(Deserialize)]
struct AuditPackage {
    name: String,
    version: String,
}

/// `cargo audit --json`'s advisories by crate and version: vulnerabilities, then warnings (unmaintained, unsound…).
pub fn parse_audit(json: &str) -> Result<Vec<(String, String, Issue)>, String> {
    let a: Audit = serde_json::from_str(json).map_err(|e| format!("cargo audit illisible : {e}"))?;
    let tagged = a.vulnerabilities.list.into_iter().map(|i| ("vulnerability".to_string(), i));
    let warnings = a.warnings.into_iter().flat_map(|(kind, items)| items.into_iter().map(move |i| (kind.clone(), i)));
    Ok(tagged
        .chain(warnings)
        .filter_map(|(severity, i)| {
            let adv = i.advisory?;
            Some((i.package.name, i.package.version, Issue { severity, id: adv.id, title: adv.title, url: adv.url }))
        })
        .collect())
}

/// The section's crates against crates.io's index; `cargo audit` of the workspace's lockfile when installed.
pub async fn check(root: &Path, s: &Section, crates: &Crates) -> Result<HashMap<String, Found>, String> {
    let mut out: HashMap<String, Found> = HashMap::new();
    for d in s.deps.iter().filter(|d| d.registry) {
        if let Some((latest, compatible)) = crates.crates_latest(&d.name, &d.requirement).await? {
            out.insert(d.name.clone(), Found { latest: Some(latest), latest_compatible: compatible, ..Found::default() });
        }
    }
    if let Some(lock) = &s.lockfile
        && crate::detect::on_path("cargo-audit")
    {
        let ws = root.join(Path::new(lock).parent().unwrap_or(Path::new("")));
        let o = run("cargo", &["audit", "--json"], &ws, Duration::from_secs(120)).await?;
        for (name, version, issue) in parse_audit(&String::from_utf8_lossy(&o.stdout)).map_err(|e| format!("{e} ({})", super::failure("cargo audit", &o)))? {
            for d in s.deps.iter().filter(|d| d.name == name && d.resolved.as_deref() == Some(version.as_str())) {
                out.entry(d.name.clone()).or_default().issues.push(issue.clone());
            }
        }
    }
    Ok(out)
}

/// `cargo update -p name@resolved --precise v` when `v` is within the requirement (the lockfile only), else
/// `cargo add name@v` in the dependency's own table (`--dev`, `--build`, `--target`, `--rename`). An inherited
/// requirement is the workspace's: `cargo add` in the member would replace `workspace = true`, so it is refused.
pub(super) fn command(action: &Action, s: &Section) -> Result<CommandLine, String> {
    let dep = |name: &str| s.deps.iter().find(|d| d.name == name).ok_or_else(|| format!("« {name} » n’est pas une dépendance de {}.", s.manifest));
    let table = |d: &Dependency| -> Result<String, String> {
        let mut f = String::new();
        match d.kind {
            DepKind::Dev => f.push_str(" --dev"),
            DepKind::Build => f.push_str(" --build"),
            _ => {}
        }
        if let Some(t) = &d.target {
            f.push_str(&format!(" --target {}", word(t)?));
        }
        Ok(f)
    };
    let lock: Vec<String> = s.lockfile.iter().cloned().collect();
    let both: Vec<String> = std::iter::once(s.manifest.clone()).chain(lock.iter().cloned()).collect();
    let (line, touches) = match action {
        Action::Add { name, version, dev } => {
            let spec = match version {
                Some(v) => word(&format!("{name}@{v}"))?,
                None => word(name)?,
            };
            (format!("cargo add {spec}{}", if *dev { " --dev" } else { "" }), both)
        }
        Action::Update { name, to } => {
            let d = dep(name)?;
            let within = VersionReq::parse(&d.requirement).ok().zip(Version::parse(to).ok()).is_some_and(|(r, v)| r.matches(&v));
            if within {
                let package = match &d.resolved {
                    Some(r) => word(&format!("{name}@{r}"))?,
                    None => word(name)?,
                };
                (format!("cargo update -p {package} --precise {}", word(to)?), lock)
            } else if d.inherited {
                return Err(format!(
                    "« {name} » {to} sort de l’intervalle {} hérité du workspace : changez-le dans [workspace.dependencies] du Cargo.toml du workspace.",
                    d.requirement
                ));
            } else {
                let rename = match &d.rename {
                    Some(r) => format!(" --rename {}", word(r)?),
                    None => String::new(),
                };
                (format!("cargo add {}{rename}{}", word(&format!("{name}@{to}"))?, table(d)?), both)
            }
        }
        Action::Remove { name } => {
            let d = dep(name)?;
            (format!("cargo remove {}{}", word(d.rename.as_deref().unwrap_or(name))?, table(d)?), both)
        }
    };
    Ok(CommandLine { line, cwd: s.dir.clone(), touches })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::deps::tests::fixture;
    use absinthe_core::fs::LocalFs;

    // The fixture workspace (`cargo-metadata.json` and `Cargo.lock` were made from it with the real commands).
    const ROOT: &str = "[workspace]\nmembers = [\"app\", \"lib\"]\nresolver = \"2\"\n\n[workspace.dependencies]\nserde = { version = \"1.0.100\", features = [\"derive\"] }\n";
    const APP: &str = "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\nserde = { workspace = true }\njson = { package = \"serde_json\", version = \"1.0\" }\nlib = { path = \"../lib\" }\nlog = { version = \"0.4\", optional = true }\n\n[dev-dependencies]\nsemver = \"0.11\"\n\n[build-dependencies]\ncc = \"1\"\n";
    const LIB: &str = "[package]\nname = \"lib\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\nitoa = \"0.4\"\n";

    /// (name, kind, requirement, resolved, rename, inherited) of each dependency, by section folder.
    type Summary = Vec<(String, Vec<(String, DepKind, String, Option<String>, Option<String>, bool)>)>;

    fn summary(s: &[Section]) -> Summary {
        s.iter()
            .map(|s| (s.dir.clone(), s.deps.iter().map(|d| (d.name.clone(), d.kind, d.requirement.clone(), d.resolved.clone(), d.rename.clone(), d.inherited)).collect()))
            .collect()
    }

    fn expected(dir: &str) -> Summary {
        let d = |n: &str, k, r: &str, v: &str, rename: Option<&str>, inh| (n.to_string(), k, r.to_string(), Some(v.to_string()), rename.map(str::to_string), inh);
        vec![
            (
                join(dir, "app"),
                vec![
                    d("serde_json", DepKind::Normal, "^1.0", "1.0.154", Some("json"), false),
                    d("log", DepKind::Optional, "^0.4", "0.4.35", None, false),
                    d("serde", DepKind::Normal, "^1.0.100", "1.0.229", None, true),
                    d("semver", DepKind::Dev, "^0.11", "0.11.0", None, false),
                    d("cc", DepKind::Build, "^1", "1.13.0", None, false),
                ],
            ),
            (join(dir, "lib"), vec![d("itoa", DepKind::Normal, "^0.4", "0.4.8", None, false)]),
        ]
    }

    #[test]
    fn cargo_workspace_inheritance_and_renames() {
        let manifests = HashMap::from([("rust/app".to_string(), APP.to_string()), ("rust/lib".to_string(), LIB.to_string())]);
        let sections = parse(&fixture("cargo-metadata.json"), Some(&fixture("Cargo.lock")), "rust", &manifests).unwrap();
        // The path dependency (`lib`) is the workspace's own: not listed. `itoa` is in the lockfile in two majors.
        assert_eq!(summary(&sections), expected("rust"));
        assert!(sections.iter().all(|s| s.lockfile.as_deref() == Some("rust/Cargo.lock")));
        assert_eq!(sections[0].manifest, "rust/app/Cargo.toml");
        assert!(sections[0].deps.iter().all(|d| d.registry && d.dir == "rust/app"));
        assert!(parse("{", None, "", &HashMap::new()).is_err());
    }

    #[test]
    fn target_and_dev_tables_are_read_for_inheritance() {
        let m: Table = "[target.'cfg(windows)'.dev-dependencies]\nwin = { workspace = true }\n[dependencies]\nplain = \"1\"\n".parse().unwrap();
        assert!(inherited(Some(&m), Some("dev"), Some("cfg(windows)"), "win"));
        assert!(!inherited(Some(&m), None, Some("cfg(windows)"), "win"));
        assert!(!inherited(Some(&m), None, None, "plain"));
    }

    #[tokio::test]
    async fn cargo_listing_leaves_lockfile_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let w = |rel: &str, text: &str| {
            let p = dir.path().join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        };
        w("Cargo.toml", ROOT);
        // A requirement added without updating the lockfile: `--no-deps` lists it all the same, unresolved.
        w("app/Cargo.toml", &APP.replace("cc = \"1\"\n", "cc = \"1\"\nanyhow = \"1\"\n"));
        w("app/src/main.rs", "fn main() {}\n");
        w("lib/Cargo.toml", LIB);
        w("lib/src/lib.rs", "");
        let lock = fixture("Cargo.lock");
        w("Cargo.lock", &lock);

        let sections = list(&LocalFs, dir.path(), "").await;
        assert_eq!(std::fs::read_to_string(dir.path().join("Cargo.lock")).unwrap(), lock, "byte for byte");
        assert!(!dir.path().join("target").exists());
        let mut want = expected("");
        want[0].1.insert(4, ("anyhow".into(), DepKind::Build, "^1".into(), None, None, false));
        assert_eq!(summary(&sections), want, "{:?}", sections.iter().map(|s| &s.error).collect::<Vec<_>>());

        // A manifest Cargo cannot read: the section says why.
        w("lib/Cargo.toml", "[package\n");
        let sections = list(&LocalFs, dir.path(), "").await;
        assert_eq!(sections.len(), 1);
        assert!(sections[0].error.as_deref().unwrap_or("").starts_with("cargo metadata"), "{:?}", sections[0].error);
        assert_eq!(std::fs::read_to_string(dir.path().join("Cargo.lock")).unwrap(), lock);
    }

    #[test]
    fn cargo_audit_is_parsed() {
        let issues = parse_audit(&fixture("cargo-audit.json")).unwrap();
        assert_eq!(issues.len(), 1);
        let (name, version, issue) = &issues[0];
        assert_eq!((name.as_str(), version.as_str()), ("smallvec", "1.6.0"));
        assert_eq!(issue, &Issue { severity: "vulnerability".into(), id: "RUSTSEC-2021-0003".into(), title: "Buffer overflow in SmallVec::insert_many".into(), url: Some("https://github.com/servo/rust-smallvec/issues/252".into()) });
    }
}
