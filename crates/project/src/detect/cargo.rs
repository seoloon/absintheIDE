//! Cargo: workspaces and their members (`members` globs, `exclude`), lone packages, targets (`bin`, `example`, `test`,
//! `bench`: declared or found where Cargo looks), the Rust version (`rust-toolchain(.toml)`, else `rust-version`).

use absinthe_i18n::tr;
use toml::{Table, Value};

use super::{join, word, CargoInfo, PackageManager, PmKind, ProjectProfile, Scan, Script, ScriptSource, Target};

struct Package {
    name: String,
    /// Folder of the package, relative to the root.
    dir: String,
    manifest: Table,
    /// Where its tasks run: its workspace's folder, else its own.
    run_dir: String,
}

async fn manifest(s: &Scan<'_>, dir: &str) -> Option<Table> {
    s.read(&join(dir, "Cargo.toml")).await?.parse::<Table>().ok()
}

fn str_at<'t>(t: &'t Table, path: &[&str]) -> Option<&'t str> {
    let (last, tables) = path.split_last()?;
    let mut t = t;
    for k in tables {
        t = t.get(*k)?.as_table()?;
    }
    t.get(*last)?.as_str()
}

/// `crates/*`, `app`: the member folders that hold a `Cargo.toml`.
async fn expand(s: &Scan<'_>, ws_dir: &str, pattern: &str) -> Vec<String> {
    let pattern = pattern.trim_end_matches('/');
    match pattern.strip_suffix("/*").or((pattern == "*").then_some("")) {
        Some(base) => {
            let base = join(ws_dir, base);
            let mut out = Vec::new();
            let mut entries = s.list(&base).await;
            entries.sort_by(|a, b| a.name.cmp(&b.name));
            for e in entries.iter().filter(|e| e.is_dir) {
                let dir = join(&base, &e.name);
                if s.fs.read(&s.root.join(&dir).join("Cargo.toml")).await.is_ok() {
                    out.push(dir);
                }
            }
            out
        }
        // shortcut: only `dir/*` globs are expanded (Cargo's usual form); others are read as a plain folder.
        None => vec![join(ws_dir, pattern)],
    }
}

fn file_names(entries: &[absinthe_core::fs::DirEntry], ext: &str) -> Vec<String> {
    let mut v: Vec<String> = entries.iter().filter(|e| !e.is_dir).filter_map(|e| e.name.strip_suffix(ext).map(str::to_string)).collect();
    v.sort();
    v
}

/// Targets of a package: those declared, then those Cargo finds by itself (unless `auto*` is off).
async fn targets(s: &Scan<'_>, p: &Package) -> Vec<Target> {
    let mut out: Vec<Target> = Vec::new();
    let mut push = |kind: &str, name: String| {
        if !out.iter().any(|t| t.kind == kind && t.name == name) {
            out.push(Target { package: p.name.clone(), name, kind: kind.into() });
        }
    };
    for (kind, auto, folder) in [("bin", "autobins", "src/bin"), ("example", "autoexamples", "examples"), ("test", "autotests", "tests"), ("bench", "autobenches", "benches")] {
        for t in p.manifest.get(kind).and_then(Value::as_array).into_iter().flatten() {
            if let Some(name) = t.get("name").and_then(Value::as_str) {
                push(kind, name.to_string());
            }
        }
        if p.manifest.get("package").and_then(|pk| pk.get(auto)).and_then(Value::as_bool) == Some(false) {
            continue;
        }
        if kind == "bin" && s.fs.read(&s.root.join(&p.dir).join("src/main.rs")).await.is_ok() {
            push("bin", p.name.clone());
        }
        let entries = s.list(&join(&p.dir, folder)).await;
        let mut names = file_names(&entries, ".rs");
        for d in entries.iter().filter(|e| e.is_dir) {
            if s.fs.read(&s.root.join(&p.dir).join(folder).join(&d.name).join("main.rs")).await.is_ok() {
                names.push(d.name.clone());
            }
        }
        names.sort();
        for n in names {
            push(kind, n);
        }
    }
    out
}

fn rust_version(text: &str) -> Option<String> {
    // `rust-toolchain.toml` ([toolchain] channel) or the older plain `rust-toolchain` file.
    let channel = match text.parse::<Table>() {
        Ok(t) => str_at(&t, &["toolchain", "channel"])?.to_string(),
        Err(_) => text.trim().to_string(),
    };
    channel.starts_with(|c: char| c.is_ascii_digit()).then_some(channel)
}

pub(super) async fn detect(s: &Scan<'_>, p: &mut ProjectProfile) {
    let manifests: Vec<String> = s.dirs_with("Cargo.toml").map(str::to_string).collect();
    if manifests.is_empty() {
        return;
    }
    let mut packages: Vec<Package> = Vec::new();
    let mut claimed: Vec<String> = Vec::new();
    let mut managers: Vec<String> = Vec::new();
    let mut rust_versions: Vec<String> = Vec::new();

    // Workspaces first: their members, then their own package if any.
    for dir in &manifests {
        let Some(t) = manifest(s, dir).await else { continue };
        let Some(ws) = t.get("workspace").and_then(Value::as_table) else { continue };
        managers.push(dir.clone());
        if let Some(v) = str_at(&t, &["workspace", "package", "rust-version"]) {
            rust_versions.push(v.to_string());
        }
        let exclude: Vec<String> = ws.get("exclude").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(|e| join(dir, e.trim_end_matches('/'))).collect();
        // Left out on purpose: not listed as lone packages either.
        claimed.extend(exclude.iter().cloned());
        let mut members = Vec::new();
        for pattern in ws.get("members").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
            members.extend(expand(s, dir, pattern).await.into_iter().filter(|m| !exclude.contains(m)));
        }
        if t.contains_key("package") {
            members.push(dir.clone());
        }
        for m in members {
            if claimed.contains(&m) {
                continue;
            }
            let manifest = if &m == dir { Some(t.clone()) } else { manifest(s, &m).await };
            if let Some(manifest) = manifest
                && let Some(name) = str_at(&manifest, &["package", "name"])
            {
                packages.push(Package { name: name.to_string(), dir: m.clone(), manifest: manifest.clone(), run_dir: dir.clone() });
            }
            claimed.push(m);
        }
    }
    // Lone packages (not members of a workspace found above).
    for dir in &manifests {
        if claimed.contains(dir) || managers.contains(dir) {
            continue;
        }
        let Some(t) = manifest(s, dir).await else { continue };
        if let Some(name) = str_at(&t, &["package", "name"]) {
            managers.push(dir.clone());
            packages.push(Package { name: name.to_string(), dir: dir.clone(), manifest: t, run_dir: dir.clone() });
        }
    }
    if packages.is_empty() {
        return;
    }

    for pk in &packages {
        if let Some(v) = str_at(&pk.manifest, &["package", "rust-version"]) {
            rust_versions.push(v.to_string());
        }
    }
    // The toolchain file pins what builds the project: it wins over the declared minimum.
    let mut toolchain = None;
    for dir in std::iter::once("").chain(managers.iter().map(String::as_str)) {
        for f in ["rust-toolchain.toml", "rust-toolchain"] {
            if toolchain.is_none() && s.has(dir, f) {
                toolchain = s.read(&join(dir, f)).await.as_deref().and_then(rust_version);
            }
        }
    }
    p.tech("rust", "Rust", toolchain.or_else(|| rust_versions.into_iter().next()));
    for dir in &managers {
        p.package_managers.push(PackageManager { kind: PmKind::Cargo, dir: dir.clone(), lockfile: s.has(dir, "Cargo.lock").then(|| "Cargo.lock".into()) });
    }
    p.tool("cargo");

    let mut info = CargoInfo::default();
    for pk in &packages {
        // Names from the manifests and from file names: quoted, they stay one word of the line.
        let Some(package) = word(p, tr!("rs.detect.cargo_package"), &pk.name) else { continue };
        info.members.push(pk.name.clone());
        let script = |id: String, command: String| Script { id, label: command.clone(), command, cwd: pk.run_dir.clone(), source: ScriptSource::Cargo };
        p.scripts.push(script(format!("cargo:test:{}", pk.name), format!("cargo test -p {package}")));
        for t in targets(s, pk).await {
            let Some(target) = word(p, tr!("rs.detect.cargo_target"), &t.name) else { continue };
            let (sub, flag) = match t.kind.as_str() {
                "bin" => ("run", "--bin"),
                "example" => ("run", "--example"),
                "test" => ("test", "--test"),
                _ => ("bench", "--bench"),
            };
            p.scripts.push(script(format!("cargo:{}:{}:{}", t.kind, pk.name, t.name), format!("cargo {sub} -p {package} {flag} {target}")));
            info.targets.push(t);
        }
    }
    p.cargo = Some(info);
}
