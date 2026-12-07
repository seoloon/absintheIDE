//! npm, pnpm, yarn, bun: each `package.json` of the project (a monorepo's too), its dependencies by table, the
//! versions in `node_modules` (looked up to the root, where workspaces hoist them); `<pm> outdated` (each manager's own
//! format) and `npm` / `pnpm audit` on demand. Yarn 2+ has no `outdated`: said, not guessed.

use absinthe_i18n::tr;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::process::Output;
use std::time::Duration;

use serde_json::{Map, Value};

use super::{failure, run, DepKind, Dependency, Found, Issue, Section};
use crate::detect::node::{manager_of, packages, LOCKFILES};
use crate::detect::{join, parent, PmKind, Scan};

const TABLES: [(&str, DepKind); 4] = [
    ("dependencies", DepKind::Normal),
    ("devDependencies", DepKind::Dev),
    ("optionalDependencies", DepKind::Optional),
    ("peerDependencies", DepKind::Peer),
];

/// Specs that do not come from the registry (no latest version, no npmjs page).
fn from_registry(spec: &str) -> bool {
    !["file:", "link:", "workspace:", "portal:", "git", "github:", "http:", "https:", "npm:"].iter().any(|p| spec.starts_with(p))
}

/// The installed version of `name` for the package in `dir`: its `node_modules`, else a parent's (hoisted).
async fn installed(s: &Scan<'_>, dir: &str, name: &str) -> Option<String> {
    let mut at = Some(dir);
    while let Some(d) = at {
        if let Some(text) = s.read(&join(d, &format!("node_modules/{name}/package.json"))).await {
            return serde_json::from_str::<Value>(&text).ok()?.get("version")?.as_str().map(str::to_string);
        }
        at = parent(d);
    }
    None
}

/// Yarn 2+: a `.yarnrc.yml` from `dir` up to the root, or `packageManager: yarn@2…`.
fn berry(s: &Scan<'_>, pkg: &Value, dir: &str) -> bool {
    let declared = pkg.get("packageManager").and_then(Value::as_str).and_then(|p| p.strip_prefix("yarn@")).and_then(|v| v.split('.').next()?.parse::<u32>().ok());
    if let Some(major) = declared {
        return major >= 2;
    }
    let mut at = Some(dir);
    while let Some(d) = at {
        if s.has(d, ".yarnrc.yml") {
            return true;
        }
        at = parent(d);
    }
    false
}

/// One section per `package.json`, root first, with the manager that owns it (`packageManager`, else the lockfile up
/// the tree, else npm).
pub(crate) async fn list_all(s: &Scan<'_>) -> Vec<Section> {
    let all = packages(s).await;
    let mut out = Vec::new();
    for dir in s.dirs_with("package.json") {
        let Some(pkg) = s.read(&join(dir, "package.json")).await.and_then(|t| serde_json::from_str::<Value>(&t).ok()) else { continue };
        let kind = manager_of(s, &all, dir);
        let mut section = Section::new(kind, dir, "package.json");
        let mut at = Some(dir);
        while let (Some(d), None) = (at, &section.lockfile) {
            section.lockfile = LOCKFILES.iter().find(|(k, f)| *k == kind && s.has(d, f)).map(|(_, f)| join(d, f));
            at = parent(d);
        }
        section.berry = kind == PmKind::Yarn && berry(s, &pkg, dir);
        if section.berry {
            section.note = Some(tr!("rs.project.node.yarn_2_and_later_yarn").into());
        }
        let (program, tool) = if kind == PmKind::Npm { ("npm", "node") } else { (kind.name(), kind.name()) };
        section.check_tool(program, tool);
        for (table, dep_kind) in TABLES {
            for (name, spec) in pkg.get(table).and_then(Value::as_object).into_iter().flatten() {
                let spec = spec.as_str().unwrap_or("").to_string();
                section.deps.push(Dependency {
                    name: name.clone(),
                    manager: kind,
                    dir: dir.to_string(),
                    kind: dep_kind,
                    registry: from_registry(&spec),
                    requirement: spec,
                    resolved: installed(s, dir, name).await,
                    latest: None,
                    latest_compatible: None,
                    issues: Vec::new(),
                    rename: None,
                    inherited: false,
                    target: None,
                });
            }
        }
        out.push(section);
    }
    out
}

fn found(current: Option<&str>, wanted: Option<&str>, latest: Option<&str>) -> Found {
    let s = |v: Option<&str>| v.filter(|v| !v.is_empty() && *v != "-").map(str::to_string);
    Found { current: s(current), latest_compatible: s(wanted), latest: s(latest), issues: Vec::new() }
}

/// `npm outdated --json` and `pnpm outdated --format json`: `{ name: { current, wanted, latest } }` (npm gives an
/// array when several packages of a workspace depend on it).
pub fn parse_npm_outdated(json: &str) -> Result<HashMap<String, Found>, String> {
    if json.trim().is_empty() {
        return Ok(HashMap::new());
    }
    let map: Map<String, Value> = serde_json::from_str(json).map_err(|e| tr!("rs.project.node.unreadable_output", e = e))?;
    // npm's own failure (`{ "error": { "code", "summary" } }`), not a package named `error`.
    if let Some(Value::Object(e)) = map.get("error")
        && (e.contains_key("summary") || e.contains_key("code"))
    {
        return Err(e.get("summary").or(e.get("code")).and_then(Value::as_str).unwrap_or(tr!("rs.project.node.error")).to_string());
    }
    Ok(map
        .into_iter()
        .filter_map(|(name, v)| {
            let v = if let Value::Array(a) = &v { a.first()?.clone() } else { v };
            let f = |k: &str| v.get(k).and_then(Value::as_str);
            Some((name, found(f("current"), f("wanted"), f("latest"))))
        })
        .collect())
}

/// `yarn outdated --json` (yarn 1): JSON lines, the `table` one has `Package, Current, Wanted, Latest…` rows.
pub fn parse_yarn_outdated(lines: &str) -> Result<HashMap<String, Found>, String> {
    let mut out = HashMap::new();
    for v in lines.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()) {
        if v["type"] == "error" {
            return Err(v["data"].as_str().unwrap_or(tr!("rs.project.node.error")).to_string());
        }
        if v["type"] != "table" {
            continue;
        }
        let head: Vec<&str> = v["data"]["head"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let col = |name: &str| head.iter().position(|h| *h == name);
        let (Some(p), Some(c), Some(w), Some(l)) = (col("Package"), col("Current"), col("Wanted"), col("Latest")) else {
            return Err(tr!("rs.project.node.unexpected_yarn_outdated_table").into());
        };
        for row in v["data"]["body"].as_array().into_iter().flatten() {
            let cell = |i: usize| row.get(i).and_then(Value::as_str);
            if let Some(name) = cell(p) {
                out.insert(name.to_string(), found(cell(c), cell(w), cell(l)));
            }
        }
    }
    Ok(out)
}

/// `bun outdated`: a text table `| Package | Current | Update | Latest |` (a `Workspace` column in a workspace), the
/// columns found by their header; names suffixed ` (dev)`, ` (peer)`….
pub fn parse_bun_outdated(text: &str) -> HashMap<String, Found> {
    let mut cols: Option<HashMap<String, usize>> = None;
    let mut out = HashMap::new();
    for l in text.lines() {
        let Some(cells) = l.trim().strip_prefix('|').and_then(|l| l.strip_suffix('|')).map(|l| l.split('|').map(str::trim).collect::<Vec<_>>()) else { continue };
        if cells.first() == Some(&"Package") {
            cols = Some(cells.iter().enumerate().map(|(i, c)| (c.to_string(), i)).collect());
            continue;
        }
        let Some(cols) = &cols else { continue };
        let cell = |name: &str| cols.get(name).and_then(|&i| cells.get(i)).copied();
        let Some(name) = cell("Package").filter(|n| !n.is_empty() && !n.starts_with('-')) else { continue };
        let name = name.rsplit_once(" (").map_or(name, |(n, _)| n);
        out.insert(name.to_string(), found(cell("Current"), cell("Update"), cell("Latest")));
    }
    out
}

/// `npm audit --json` (report v2): the advisories of each package, a direct dependency also getting those of the
/// packages it pulls in (`via` names).
pub fn parse_npm_audit(json: &str) -> Result<HashMap<String, Vec<Issue>>, String> {
    let v: Value = serde_json::from_str(json).map_err(|e| tr!("rs.project.node.unreadable_npm_audit", e = e))?;
    let vulns = v.get("vulnerabilities").and_then(Value::as_object).ok_or(tr!("rs.project.node.npm_audit_no_vulnerabilities"))?;
    fn collect(vulns: &Map<String, Value>, name: &str, seen: &mut HashSet<String>, out: &mut Vec<Issue>) {
        if !seen.insert(name.to_string()) {
            return;
        }
        for via in vulns.get(name).and_then(|v| v["via"].as_array()).into_iter().flatten() {
            match via {
                Value::String(other) => collect(vulns, other, seen, out),
                adv => {
                    let id = adv["url"].as_str().and_then(|u| u.rsplit('/').next()).map(str::to_string).unwrap_or_else(|| adv["source"].to_string());
                    if !out.iter().any(|i| i.id == id) {
                        let s = |k: &str| adv[k].as_str().unwrap_or("").to_string();
                        out.push(Issue { severity: s("severity"), id, title: s("title"), url: adv["url"].as_str().map(str::to_string) });
                    }
                }
            }
        }
    }
    Ok(vulns
        .keys()
        .map(|name| {
            let mut issues = Vec::new();
            collect(vulns, name, &mut HashSet::new(), &mut issues);
            (name.clone(), issues)
        })
        .collect())
}

/// `pnpm audit --json`: advisories, each found along paths `.>direct>…>module`: the direct dependency gets it.
pub fn parse_pnpm_audit(json: &str) -> Result<HashMap<String, Vec<Issue>>, String> {
    let v: Value = serde_json::from_str(json).map_err(|e| tr!("rs.project.node.unreadable_pnpm_audit", e = e))?;
    let mut out: HashMap<String, Vec<Issue>> = HashMap::new();
    for adv in v.get("advisories").and_then(Value::as_object).into_iter().flat_map(|m| m.values()) {
        let s = |k: &str| adv[k].as_str().unwrap_or("").to_string();
        let id = adv["github_advisory_id"].as_str().map(str::to_string).unwrap_or_else(|| adv["id"].to_string());
        let issue = Issue { severity: s("severity"), id, title: s("title"), url: adv["url"].as_str().map(str::to_string) };
        let directs: HashSet<&str> = adv["findings"].as_array().into_iter().flatten().flat_map(|f| f["paths"].as_array().into_iter().flatten()).filter_map(|p| p.as_str()?.split('>').nth(1)).collect();
        for d in directs {
            let list = out.entry(d.to_string()).or_default();
            if !list.iter().any(|i| i.id == issue.id) {
                list.push(issue.clone());
            }
        }
    }
    Ok(out)
}

/// What `<pm> outdated` said: its updates, or why it failed (a failure is never read as « à jour »).
pub fn outdated(pm: PmKind, out: &Output) -> Result<HashMap<String, Found>, String> {
    let text = String::from_utf8_lossy(&out.stdout);
    let parsed = match pm {
        PmKind::Npm | PmKind::Pnpm => parse_npm_outdated(&text),
        PmKind::Yarn => parse_yarn_outdated(&text),
        _ => Ok(parse_bun_outdated(&text)),
    };
    let what = format!("{} outdated", pm.name());
    match parsed {
        // Nothing found but it failed (bun and yarn print no JSON error).
        Ok(f) if f.is_empty() && !out.status.success() => Err(failure(&what, out)),
        Ok(f) => Ok(f),
        // Not its output: what it said instead (`[ERROR] …`).
        Err(e) if e.starts_with(tr!("rs.project.node.unreadable_output_2")) && !(out.stdout.is_empty() && out.stderr.is_empty()) => Err(failure(&what, out)),
        Err(e) => Err(format!("{what} : {e}")),
    }
}

const LIMIT: Duration = Duration::from_secs(120);

/// `<pm> outdated` in `dir`, then the audit (npm, pnpm). An audit that fails does not lose the updates: it is said.
pub async fn check(pm: PmKind, dir: &Path) -> (HashMap<String, Found>, Option<String>) {
    let (program, args): (&str, &[&str]) = match pm {
        PmKind::Npm => ("npm", &["outdated", "--json"]),
        PmKind::Pnpm => ("pnpm", &["outdated", "--format", "json"]),
        PmKind::Yarn => ("yarn", &["outdated", "--json"]),
        _ => ("bun", &["outdated"]),
    };
    let out = match run(program, args, dir, LIMIT).await {
        Ok(o) => o,
        Err(e) => return (HashMap::new(), Some(e)),
    };
    let mut found = match outdated(pm, &out) {
        Ok(f) => f,
        Err(e) => return (HashMap::new(), Some(e)),
    };
    type Parse = fn(&str) -> Result<HashMap<String, Vec<Issue>>, String>;
    let audit: Option<(&str, Parse)> = match pm {
        PmKind::Npm => Some(("npm", parse_npm_audit)),
        PmKind::Pnpm => Some(("pnpm", parse_pnpm_audit)),
        _ => None,
    };
    let mut error = None;
    if let Some((program, parse)) = audit {
        match run(program, &["audit", "--json"], dir, LIMIT).await.and_then(|o| parse(&String::from_utf8_lossy(&o.stdout)).map_err(|e| format!("{e} ({})", failure(program, &o)))) {
            Ok(issues) => {
                for (name, issues) in issues.into_iter().filter(|(_, i)| !i.is_empty()) {
                    found.entry(name).or_default().issues = issues;
                }
            }
            Err(e) => error = Some(tr!("rs.project.node.audit_failed", e = e)),
        }
    }
    (found, error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::deps::tests::fixture;
    use absinthe_core::fs::LocalFs;

    fn f(current: &str, wanted: &str, latest: &str) -> Found {
        found(Some(current), Some(wanted), Some(latest))
    }

    #[test]
    fn npm_pnpm_yarn_bun_outdated_are_parsed() {
        // The same project (is-number ^6.0.0, minimist 1.2.0, dev left-pad 1.1.0) installed by each manager.
        let want = HashMap::from([
            ("is-number".to_string(), f("6.0.0", "6.0.0", "7.0.0")),
            ("left-pad".to_string(), f("1.1.0", "1.1.0", "1.3.0")),
            ("minimist".to_string(), f("1.2.0", "1.2.0", "1.2.8")),
        ]);
        assert_eq!(parse_npm_outdated(&fixture("npm-outdated.json")).unwrap(), want);
        assert_eq!(parse_npm_outdated(&fixture("pnpm-outdated.json")).unwrap(), want);
        assert_eq!(parse_yarn_outdated(&fixture("yarn-outdated.jsonl")).unwrap(), want, "the warning and info lines are skipped");
        assert_eq!(parse_bun_outdated(&fixture("bun-outdated.txt")), want, "« left-pad (dev) » is left-pad");
        assert_eq!(parse_npm_outdated("").unwrap(), HashMap::new(), "nothing outdated");
        assert!(parse_npm_outdated("npm error").is_err());
        assert_eq!(parse_npm_outdated(r#"{"error":{"code":"E404","summary":"Not Found - GET https://registry.npmjs.org/x"}}"#).unwrap_err(), "Not Found - GET https://registry.npmjs.org/x", "npm's error, not a package");
        assert_eq!(parse_yarn_outdated("{\"type\":\"warning\",\"data\":\"w\"}\n{\"type\":\"error\",\"data\":\"An unexpected error occurred\"}\n").unwrap_err(), "An unexpected error occurred");
        // A workspace adds a column: found by its header.
        let ws = "| Package | Current | Update | Latest | Workspace |\n|---|---|---|---|---|\n| react (dev) | 19.0.0 | 19.0.1 | 19.2.0 | web |\n";
        assert_eq!(parse_bun_outdated(ws), HashMap::from([("react".to_string(), f("19.0.0", "19.0.1", "19.2.0"))]));
        assert_eq!(parse_bun_outdated("error: lockfile had changes\n"), HashMap::new(), "no table: its exit status decides (check)");

        let issues = parse_npm_audit(&fixture("npm-audit.json")).unwrap();
        let ids: Vec<(&str, &str)> = issues["minimist"].iter().map(|i| (i.id.as_str(), i.severity.as_str())).collect();
        assert_eq!(ids, [("GHSA-vh95-rmgr-6w4m", "moderate"), ("GHSA-xvch-5gv4-984h", "critical")]);
        assert_eq!(issues["minimist"][1].title, "Prototype Pollution in minimist");
        let pnpm = parse_pnpm_audit(&fixture("pnpm-audit.json")).unwrap();
        let mut ids: Vec<&str> = pnpm["minimist"].iter().map(|i| i.id.as_str()).collect();
        ids.sort();
        assert_eq!(ids, ["GHSA-vh95-rmgr-6w4m", "GHSA-xvch-5gv4-984h"]);

        // A transitive vulnerability shows on the direct dependency that pulls it in.
        let chained = r#"{"vulnerabilities":{"a":{"isDirect":true,"via":["b"]},"b":{"isDirect":false,"via":[{"source":1,"title":"T","url":"https://x/GHSA-1","severity":"high"},"a"]}}}"#;
        assert_eq!(parse_npm_audit(chained).unwrap()["a"][0].id, "GHSA-1");
    }

    fn output(code: i32, stdout: &str, stderr: &str) -> Output {
        #[cfg(windows)]
        let status = std::os::windows::process::ExitStatusExt::from_raw(code as u32);
        #[cfg(unix)]
        let status = std::os::unix::process::ExitStatusExt::from_raw(code << 8);
        Output { status, stdout: stdout.as_bytes().to_vec(), stderr: stderr.as_bytes().to_vec() }
    }

    #[test]
    fn a_failed_outdated_is_never_up_to_date() {
        assert_eq!(outdated(PmKind::Bun, &output(0, "bun outdated v1.4.2
", "")).unwrap(), HashMap::new(), "nothing outdated");
        assert_eq!(outdated(PmKind::Bun, &output(1, "", "error: No package.json was found
")).unwrap_err(), "bun outdated : error: No package.json was found");
        assert!(outdated(PmKind::Yarn, &output(1, "", "")).unwrap_err().starts_with("yarn outdated a échoué"));
        // npm exits with 1 when something is outdated: that is a result.
        assert_eq!(outdated(PmKind::Npm, &output(1, &fixture("npm-outdated.json"), "")).unwrap().len(), 3);
        assert_eq!(outdated(PmKind::Pnpm, &output(1, "[ERROR] Cannot read properties of undefined
pnpm: …
", "")).unwrap_err(), "pnpm outdated : [ERROR] Cannot read properties of undefined");
    }

    #[tokio::test]
    async fn monorepo_packages_each_get_a_section() {
        let dir = tempfile::tempdir().unwrap();
        let w = |rel: &str, text: &str| {
            let p = dir.path().join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        };
        w("package.json", r#"{ "devDependencies": { "typescript": "^5.6.0" } }"#);
        w("pnpm-lock.yaml", "");
        w("pnpm-workspace.yaml", "packages: [apps/*]");
        w("apps/web/package.json", r#"{ "dependencies": { "react": "^19.0.0", "ui": "workspace:*" }, "peerDependencies": { "react-dom": "^19" }, "optionalDependencies": { "fsevents": "2" } }"#);
        w("node_modules/react/package.json", r#"{ "version": "19.0.1" }"#);
        w("apps/web/node_modules/react/package.json", r#"{ "version": "19.2.0" }"#);
        w("legacy/package.json", r#"{ "packageManager": "yarn@4.5.0", "dependencies": { "lodash": "4" } }"#);
        let fs = LocalFs;
        let scan = Scan::new(&fs, dir.path()).await;
        let sections = list_all(&scan).await;
        let summary: Vec<(PmKind, &str, Option<&str>, bool)> = sections.iter().map(|s| (s.manager, s.dir.as_str(), s.lockfile.as_deref(), s.berry)).collect();
        assert_eq!(summary, [(PmKind::Pnpm, "", Some("pnpm-lock.yaml"), false), (PmKind::Pnpm, "apps/web", Some("pnpm-lock.yaml"), false), (PmKind::Yarn, "legacy", None, true)]);
        let web: Vec<(&str, DepKind, Option<&str>, bool)> = sections[1].deps.iter().map(|d| (d.name.as_str(), d.kind, d.resolved.as_deref(), d.registry)).collect();
        assert_eq!(web, [("react", DepKind::Normal, Some("19.2.0"), true), ("ui", DepKind::Normal, None, false), ("fsevents", DepKind::Optional, None, true), ("react-dom", DepKind::Peer, None, true)]);
        assert_eq!(sections[1].manifest, "apps/web/package.json");
        assert!(sections[2].note.is_some(), "yarn berry: said");
    }
}
