//! Slint: the `slint` crate or the `slint-ui` package (its major version), or `.slint` files.

use toml::{Table, Value};

use super::{join, major, node, ProjectProfile, Scan};

pub(super) async fn detect(s: &Scan<'_>, p: &mut ProjectProfile, packages: &[(String, node::PackageJson)]) {
    let mut version = None;
    for dir in s.dirs_with("Cargo.toml") {
        let Some(t) = s.read(&join(dir, "Cargo.toml")).await.and_then(|t| t.parse::<Table>().ok()) else { continue };
        if let Some(v) = t.get("dependencies").and_then(|d| d.get("slint")) {
            version = Some(match v {
                Value::String(s) => major(s),
                v => v.get("version").and_then(Value::as_str).and_then(major),
            });
            break;
        }
    }
    if version.is_none()
        && let Some((_, pkg)) = packages.iter().find(|(_, p)| p.dep("slint-ui").is_some())
    {
        version = Some(pkg.dep("slint-ui").and_then(major));
    }
    let files = s.dirs.iter().any(|(_, e)| e.iter().any(|e| !e.is_dir && e.name.ends_with(".slint")));
    if version.is_some() || files {
        p.tech("slint", "Slint", version.flatten());
    }
}
