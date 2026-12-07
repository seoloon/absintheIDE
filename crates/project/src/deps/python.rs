//! uv: `pyproject.toml`'s `[project] dependencies` and its `dev` group (`[dependency-groups]`, or uv's older
//! `[tool.uv] dev-dependencies`), the versions of `uv.lock`; `uv pip list --outdated --format json` (the project's
//! environment) on demand.

use absinthe_i18n::tr;
use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use serde::Deserialize;
use toml::{Table, Value};

use super::{failure, run, DepKind, Dependency, Found, Section};
use crate::detect::{join, PmKind, Scan};

/// PyPI's form of a name (`Foo_Bar.baz` → `foo-bar-baz`): how the lockfile and uv's output are matched.
pub fn normalize(name: &str) -> String {
    name.to_ascii_lowercase().replace(['_', '.'], "-")
}

/// The name a check's results are keyed by: normalized for uv, as written elsewhere.
pub(super) fn normalize_if(pm: PmKind, name: &str) -> String {
    if pm == PmKind::Uv { normalize(name) } else { name.to_string() }
}

/// A PEP 508 requirement: `httpx[http2]>=0.27 ; python_version>'3.8'` → name `httpx`, key `httpx[http2]` (the name
/// with its extras), version `>=0.27`, marker `python_version>'3.8'`.
struct Spec {
    name: String,
    key: String,
    version: String,
    marker: Option<String>,
}

fn split(spec: &str) -> Spec {
    let (req, marker) = spec.split_once(';').map_or((spec, None), |(r, m)| (r, Some(m.trim().to_string()).filter(|m| !m.is_empty())));
    let req = req.trim();
    let end = req.find(|c: char| !(c.is_ascii_alphanumeric() || "-_.".contains(c))).unwrap_or(req.len());
    let rest = req[end..].trim_start();
    let (extras, version) = match rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
        Some((e, v)) => (format!("[{}]", e.trim()), v.trim()),
        None => (String::new(), rest),
    };
    Spec { name: req[..end].to_string(), key: format!("{}{extras}", &req[..end]), version: version.to_string(), marker }
}

fn strings(v: Option<&Value>) -> impl Iterator<Item = &str> {
    v.and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str)
}

pub(crate) async fn list(s: &Scan<'_>, dir: &str) -> Section {
    let mut section = Section::new(PmKind::Uv, dir, "pyproject.toml");
    section.check_tool("uv", "uv");
    let Some(py) = s.read(&join(dir, "pyproject.toml")).await else {
        section.error = Some(tr!("rs.project.python.pyproject_toml_not_found").into());
        return section;
    };
    let t: Table = match py.parse() {
        Ok(t) => t,
        Err(e) => {
            section.error = Some(tr!("rs.project.python.unreadable_pyproject_toml", e = e));
            return section;
        }
    };
    #[derive(Deserialize)]
    struct Lock {
        #[serde(default)]
        package: Vec<Locked>,
    }
    #[derive(Deserialize)]
    struct Locked {
        name: String,
        version: Option<String>,
    }
    let lock_path = join(dir, "uv.lock");
    let lock = s.read(&lock_path).await;
    if lock.is_some() {
        section.lockfile = Some(lock_path);
    }
    let versions: HashMap<String, String> =
        lock.and_then(|l| toml::from_str::<Lock>(&l).ok()).map(|l| l.package.into_iter().filter_map(|p| Some((normalize(&p.name), p.version?))).collect()).unwrap_or_default();
    let project = t.get("project");
    let group = t.get("dependency-groups").and_then(|g| g.get("dev"));
    let legacy = t.get("tool").and_then(|t| t.get("uv")?.get("dev-dependencies"));
    section.legacy_dev = group.is_none() && legacy.is_some();
    let dev = group.or(legacy);
    for (spec, kind) in strings(project.and_then(|p| p.get("dependencies"))).map(|s| (s, DepKind::Normal)).chain(strings(dev).map(|s| (s, DepKind::Dev))) {
        let Spec { name, key, version: requirement, marker } = split(spec);
        let rename = (key != name).then_some(key);
        if name.is_empty() {
            continue;
        }
        section.deps.push(Dependency {
            resolved: versions.get(&normalize(&name)).cloned(),
            name,
            manager: PmKind::Uv,
            dir: dir.to_string(),
            kind,
            requirement,
            latest: None,
            latest_compatible: None,
            issues: Vec::new(),
            rename,
            inherited: false,
            target: marker,
            registry: true,
        });
    }
    section
}

#[derive(Deserialize)]
struct Outdated {
    name: String,
    version: String,
    latest_version: String,
}

/// `uv pip list --outdated --format json`: `[{ name, version, latest_version }]`, by normalized name.
pub fn parse_uv_outdated(json: &str) -> Result<HashMap<String, Found>, String> {
    let list: Vec<Outdated> = serde_json::from_str(json).map_err(|e| tr!("rs.project.python.unreadable_uv", e = e))?;
    Ok(list.into_iter().map(|o| (normalize(&o.name), Found { current: Some(o.version), latest: Some(o.latest_version), ..Found::default() })).collect())
}

pub async fn outdated(dir: &Path) -> Result<HashMap<String, Found>, String> {
    let o = run("uv", &["pip", "list", "--outdated", "--format", "json"], dir, Duration::from_secs(120)).await?;
    if !o.status.success() {
        return Err(failure("uv pip list", &o));
    }
    parse_uv_outdated(&String::from_utf8_lossy(&o.stdout))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::deps::tests::fixture;
    use absinthe_core::fs::LocalFs;

    #[test]
    fn uv_outdated_is_parsed() {
        let found = parse_uv_outdated(&fixture("uv-outdated.json")).unwrap();
        let mut got: Vec<(&str, Option<&str>, Option<&str>)> = found.iter().map(|(n, f)| (n.as_str(), f.current.as_deref(), f.latest.as_deref())).collect();
        got.sort();
        assert_eq!(got, [("idna", Some("3.6"), Some("3.21")), ("iniconfig", Some("2.0.0"), Some("2.3.1")), ("six", Some("1.16.0"), Some("1.17.0"))]);
        assert!(parse_uv_outdated("error").is_err());
        let s = split("httpx[http2]>=0.27 ; python_version > '3.8'");
        assert_eq!((s.name.as_str(), s.key.as_str(), s.version.as_str(), s.marker.as_deref()), ("httpx", "httpx[http2]", ">=0.27", Some("python_version > '3.8'")));
        let s = split("six");
        assert_eq!((s.key.as_str(), s.version.as_str(), s.marker), ("six", "", None));
        assert_eq!(normalize("Typing_Extensions"), "typing-extensions");
    }

    #[tokio::test]
    async fn uv_project_is_listed_with_its_lock() {
        let dir = tempfile::tempdir().unwrap();
        // The fixture project (`uv-outdated.json` was made in it after `uv sync`).
        std::fs::write(dir.path().join("pyproject.toml"), "[project]\nname = \"deps-fixture\"\nversion = \"0.1.0\"\nrequires-python = \">=3.12\"\ndependencies = [\n    \"idna==3.6\",\n    \"six>=1.15,<1.17\",\n]\n\n[dependency-groups]\ndev = [\"iniconfig==2.0.0\"]\n").unwrap();
        std::fs::write(dir.path().join("uv.lock"), "version = 1\n\n[[package]]\nname = \"idna\"\nversion = \"3.6\"\n\n[[package]]\nname = \"six\"\nversion = \"1.16.0\"\n").unwrap();
        let fs = LocalFs;
        let scan = Scan::new(&fs, dir.path()).await;
        let s = list(&scan, "").await;
        let deps: Vec<(&str, DepKind, &str, Option<&str>)> = s.deps.iter().map(|d| (d.name.as_str(), d.kind, d.requirement.as_str(), d.resolved.as_deref())).collect();
        assert_eq!(deps, [("idna", DepKind::Normal, "==3.6", Some("3.6")), ("six", DepKind::Normal, ">=1.15,<1.17", Some("1.16.0")), ("iniconfig", DepKind::Dev, "==2.0.0", None)]);
        assert_eq!(s.lockfile.as_deref(), Some("uv.lock"));
    }
}
