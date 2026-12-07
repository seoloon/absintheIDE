//! Which program runs a server (conception §7): the user's `languages.toml`, then the module updated in
//! `<data>/servers`, then the one shipped with the IDE, then `PATH`. npm servers run with the shipped Node.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::config::{Registry, ServerConfig};

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    User,
    Updated,
    Bundled,
    System,
    /// A debug adapter not shipped and not installed yet (codelldb): never looked for on the `PATH`.
    Missing,
}

#[derive(Debug, PartialEq)]
pub struct Resolved {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub source: Source,
}

#[derive(Clone, Debug, Default)]
pub struct Dirs {
    /// `<data>/servers`: modules updated from « Réglages › Modules », one folder each.
    pub updated: Option<PathBuf>,
    /// `<resources>/servers/<platform>`: what the installer shipped (`node/`, `npm/`, one folder per binary).
    pub bundled: Option<PathBuf>,
}

/// Folder of the shipped servers for this machine, as `scripts/fetch-servers.mjs` names it.
pub const PLATFORM: &str = if cfg!(windows) {
    "windows-x64"
} else if cfg!(target_arch = "aarch64") {
    "macos-arm64"
} else {
    "macos-x64"
};

impl Dirs {
    /// The shipped Node, which runs every npm server.
    pub fn node(&self) -> Option<PathBuf> {
        let node = self.bundled.as_ref()?.join("node");
        let node = if cfg!(windows) { node.join("node.exe") } else { node.join("bin").join("node") };
        node.is_file().then_some(node)
    }
}

/// Where `cfg`'s module is installed, the update first: (folder, file that starts the server, source).
/// The folder of a shipped npm module is the npm prefix all shipped packages share.
pub fn installed(cfg: &ServerConfig, dirs: &Dirs) -> Option<(PathBuf, PathBuf, Source)> {
    let module = cfg.module.as_deref()?;
    let updated = dirs.updated.as_ref().map(|d| (d.join(module), Source::Updated));
    let bundled = dirs.bundled.as_ref().map(|d| (d.join(if cfg.package.is_some() { "npm" } else { module }), Source::Bundled));
    [updated, bundled].into_iter().flatten().find_map(|(dir, source)| Some((dir.clone(), entry(cfg, &dir)?, source)))
}

/// The file that starts `cfg` in `dir`: its executable, or the script its npm package declares in `bin`.
fn entry(cfg: &ServerConfig, dir: &Path) -> Option<PathBuf> {
    let file = match &cfg.package {
        Some(package) => {
            let pkg = dir.join("node_modules").join(package);
            let json: serde_json::Value = serde_json::from_slice(&std::fs::read(pkg.join("package.json")).ok()?).ok()?;
            let bin = json.get("bin")?;
            pkg.join(bin.as_str().or_else(|| bin.get(&cfg.command)?.as_str())?)
        }
        None => dir.join(format!("{}{}", cfg.command, std::env::consts::EXE_SUFFIX)),
    };
    file.is_file().then_some(file)
}

/// The version of `cfg`'s module installed in `dir` (its npm package's, or the `version` file of a binary).
pub fn version(cfg: &ServerConfig, dir: &Path) -> Option<String> {
    match &cfg.package {
        Some(package) => {
            let json: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join("node_modules").join(package).join("package.json")).ok()?).ok()?;
            Some(json.get("version")?.as_str()?.to_string())
        }
        None => Some(std::fs::read_to_string(dir.join("version")).ok()?.trim().to_string()),
    }
}

/// Sets aside every updated module the shipped one has caught up with, so an old update never hides a newer server
/// installed by an IDE update (conception phase 6 §4.4). Returns the modules set aside.
pub fn retire_outdated(registry: &Registry, dirs: &Dirs) -> Vec<String> {
    let (Some(updated), Some(bundled)) = (&dirs.updated, &dirs.bundled) else { return Vec::new() };
    let mut retired = Vec::new();
    for cfg in registry.servers() {
        let Some(module) = cfg.module.as_deref() else { continue };
        let current = updated.join(module);
        let shipped = bundled.join(if cfg.package.is_some() { "npm" } else { module });
        let (Some(mine), Some(theirs)) = (version(cfg, &current), version(cfg, &shipped)) else { continue };
        // `.ancien-`: deleted the next time « Modules » is listed.
        if caught_up(&theirs, &mine) && std::fs::rename(&current, updated.join(format!(".ancien-{module}"))).is_ok() {
            retired.push(module.to_string());
        }
    }
    retired
}

/// Whether `shipped` is at least `updated`: semver or `AAAA-MM-JJ`, number by number. Anything else is not comparable
/// and the user's update stays.
fn caught_up(shipped: &str, updated: &str) -> bool {
    let numbers = |v: &str| v.trim_start_matches('v').split(['.', '-']).map(|n| n.parse::<u64>().ok()).collect::<Option<Vec<_>>>();
    shipped == updated || matches!((numbers(shipped), numbers(updated)), (Some(s), Some(u)) if s >= u)
}

#[cfg(test)]
mod retire_tests {
    use super::caught_up;

    #[test]
    fn an_update_is_kept_only_while_newer_than_the_shipped_one() {
        assert!(caught_up("1.10.0", "1.9.3"));
        assert!(caught_up("2026-11-30", "2026-11-30"));
        assert!(!caught_up("2026-11-30", "2026-12-07"));
        assert!(!caught_up("1.0.0", "nightly"));
    }
}

/// A module shipped with the IDE, as « Réglages › Modules » lists it.
#[derive(Serialize, Debug, PartialEq)]
pub struct Module {
    pub id: String,
    /// Its servers' ids, in `languages.toml` order.
    pub servers: Vec<String>,
    pub version: Option<String>,
    /// Where its servers run from; `User` when the user's `languages.toml` replaced one of them.
    pub source: Source,
    /// Bytes on disk (an npm package with the packages it depends on).
    pub size: u64,
    /// In the installer. Not (codelldb): « Installer » gets the pinned version, removing it uninstalls it.
    pub shipped: bool,
}

/// Every module of the default `languages.toml`, as installed now. Reads the disk.
pub fn modules(effective: &Registry, dirs: &Dirs) -> Vec<Module> {
    let mut out: Vec<Module> = Vec::new();
    for cfg in Registry::load(None).0.servers() {
        let Some(id) = &cfg.module else { continue };
        let user = effective.server(&cfg.id).is_some_and(|s| s.user);
        if let Some(m) = out.iter_mut().find(|m| &m.id == id) {
            m.servers.push(cfg.id.clone());
            if user {
                m.source = Source::User;
            }
            continue;
        }
        let found = installed(cfg, dirs);
        out.push(Module {
            id: id.clone(),
            servers: vec![cfg.id.clone()],
            version: found.as_ref().and_then(|(dir, _, _)| version(cfg, dir)),
            source: if user { Source::User } else { found.as_ref().map_or(Source::System, |f| f.2) },
            size: found.as_ref().map_or(0, |(dir, _, _)| match &cfg.package {
                Some(package) => npm_size(dir, package, &mut HashSet::new()),
                None => dir_size(dir),
            }),
            shipped: true,
        });
    }
    out
}

// shortcut: a dependency is the package's own copy (counted with it) or the one at the top of `node_modules`; copies
// nested deeper than one level are not followed. Enough for a size shown to the user.
fn npm_size(prefix: &Path, package: &str, seen: &mut HashSet<String>) -> u64 {
    if !seen.insert(package.to_string()) {
        return 0;
    }
    let dir = prefix.join("node_modules").join(package);
    let json: serde_json::Value = std::fs::read(dir.join("package.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let deps: Vec<String> = json.get("dependencies").and_then(|d| d.as_object()).map(|d| d.keys().cloned().collect()).unwrap_or_default();
    let hoisted = deps.iter().filter(|d| !dir.join("node_modules").join(d).exists());
    dir_size(&dir) + hoisted.map(|d| npm_size(prefix, d, seen)).sum::<u64>()
}

pub fn dir_size(dir: &Path) -> u64 {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    entries.map(|e| e.metadata().map_or(0, |m| if m.is_dir() { dir_size(&e.path()) } else { m.len() })).sum()
}

/// The official installer of the Rust toolchain (rustup.rs), for the terminal's shell.
const RUSTUP_INIT: &str = if cfg!(windows) {
    r#"Invoke-WebRequest https://win.rustup.rs/x86_64 -OutFile "$env:TEMP\rustup-init.exe"; & "$env:TEMP\rustup-init.exe""#
} else {
    "curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh"
};

/// rust-analyzer is shipped, but needs the project's Rust toolchain (`cargo`, `rustc`) and the sources of its
/// standard library: what is missing, as (message, command that installs it). Can't tell in 30 s: nothing.
pub async fn rust_toolchain(root: &Path) -> Option<(String, String)> {
    let out = tokio::time::timeout(std::time::Duration::from_secs(30), sysroot_probe(root).output()).await.ok()?;
    let probe = match out {
        Ok(o) if o.status.success() => Ok(PathBuf::from(String::from_utf8_lossy(&o.stdout).trim())),
        Ok(o) => Err(Some(String::from_utf8_lossy(&o.stderr).lines().next().unwrap_or_default().to_string())),
        Err(_) => Err(None),
    };
    toolchain_problem(probe)
}

fn sysroot_probe(root: &Path) -> tokio::process::Command {
    let mut rustc = tokio::process::Command::new("rustc");
    // rustup would otherwise install the toolchain of the project's rust-toolchain.toml, unasked.
    rustc.args(["--print", "sysroot"]).env("RUSTUP_AUTO_INSTALL", "0").current_dir(root).kill_on_drop(true);
    #[cfg(windows)]
    rustc.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    rustc
}

/// `probe`: the sysroot, or why `rustc` failed (`None`: there is no `rustc`).
fn toolchain_problem(probe: Result<PathBuf, Option<String>>) -> Option<(String, String)> {
    match probe {
        Err(None) => Some(("La chaîne Rust n'est pas installée : rust-analyzer a besoin de cargo et rustc.".into(), RUSTUP_INIT.into())),
        // Most often the toolchain of the project's rust-toolchain.toml, not installed (rustup's own advice).
        Err(Some(why)) => Some((format!("La chaîne Rust du projet n'est pas installée : rust-analyzer en a besoin.\n{why}"), "rustup toolchain install".into())),
        Ok(s) if !s.join("lib").join("rustlib").join("src").is_dir() => {
            Some((format!("Les sources de la bibliothèque standard (rust-src) manquent : rust-analyzer en a besoin.\n{}", s.display()), "rustup component add rust-src".into()))
        }
        Ok(_) => None,
    }
}

pub fn command(cfg: &ServerConfig, dirs: &Dirs) -> Resolved {
    let as_written = |source| Resolved { program: cfg.command.clone().into(), args: cfg.args.clone(), source };
    if cfg.user {
        return as_written(Source::User);
    }
    match (installed(cfg, dirs), &cfg.package) {
        (Some((_, entry, source)), None) => Resolved { program: entry, args: cfg.args.clone(), source },
        (Some((_, entry, source)), Some(_)) => match dirs.node() {
            Some(node) => Resolved { program: node, args: [vec![entry.display().to_string()], cfg.args.clone()].concat(), source },
            None => as_written(Source::System),
        },
        (None, _) => as_written(Source::System),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env::consts::EXE_SUFFIX as EXE;

    fn touch(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    /// Updated and shipped folders in a temp dir, each with rust-analyzer and Node.
    fn dirs(tmp: &Path) -> Dirs {
        let d = Dirs { updated: Some(tmp.join("data")), bundled: Some(tmp.join("res")) };
        for root in ["data", "res"] {
            touch(&tmp.join(root).join("rust-analyzer").join(format!("rust-analyzer{EXE}")), "");
        }
        touch(&node(tmp), "");
        d
    }

    fn node(tmp: &Path) -> PathBuf {
        let node = tmp.join("res").join("node");
        if cfg!(windows) { node.join("node.exe") } else { node.join("bin").join("node") }
    }

    fn server(user: Option<&str>, id: &str) -> ServerConfig {
        Registry::load(user).0.server(id).unwrap().clone()
    }

    #[test]
    fn user_config_wins() {
        let tmp = tempfile::tempdir().unwrap();
        let user = "[[server]]\nid = \"rust-analyzer\"\ncommand = \"C:/outils/ra.exe\"\nmodule = \"rust-analyzer\"\nlanguages = [\"rust\"]\n";
        let r = command(&server(Some(user), "rust-analyzer"), &dirs(tmp.path()));
        assert_eq!(r, Resolved { program: "C:/outils/ra.exe".into(), args: vec![], source: Source::User });
    }

    #[test]
    fn updated_beats_bundled() {
        let tmp = tempfile::tempdir().unwrap();
        let d = dirs(tmp.path());
        let r = command(&server(None, "rust-analyzer"), &d);
        assert_eq!(r.source, Source::Updated);
        assert_eq!(r.program, tmp.path().join("data").join("rust-analyzer").join(format!("rust-analyzer{EXE}")));
        // « Revenir à la version livrée »: the updated folder is gone.
        std::fs::remove_dir_all(tmp.path().join("data").join("rust-analyzer")).unwrap();
        let r = command(&server(None, "rust-analyzer"), &d);
        assert_eq!((r.source, r.program), (Source::Bundled, tmp.path().join("res").join("rust-analyzer").join(format!("rust-analyzer{EXE}"))));
    }

    #[test]
    fn falls_back_to_path() {
        let tmp = tempfile::tempdir().unwrap();
        let d = Dirs { updated: Some(tmp.path().join("data")), bundled: Some(tmp.path().join("res")) };
        let r = command(&server(None, "taplo"), &d);
        assert_eq!(r, Resolved { program: "taplo".into(), args: vec!["lsp".into(), "stdio".into()], source: Source::System });
        assert_eq!(command(&server(None, "taplo"), &Dirs::default()).source, Source::System, "no folders at all");
    }

    #[test]
    fn modules_group_servers_with_version_source_and_size() {
        let tmp = tempfile::tempdir().unwrap();
        let d = dirs(tmp.path());
        touch(&tmp.path().join("data").join("rust-analyzer").join("version"), "2026-12-07\n");
        let npm = tmp.path().join("res").join("npm").join("node_modules");
        touch(&npm.join("vscode-langservers-extracted").join("package.json"), r#"{"version":"4.10.0","bin":{"vscode-eslint-language-server":"j.js","vscode-json-language-server":"j.js"},"dependencies":{"dep":"1","typescript":"4"}}"#);
        touch(&npm.join("vscode-langservers-extracted").join("j.js"), "12345");
        touch(&npm.join("vscode-langservers-extracted").join("node_modules").join("typescript").join("t.js"), "4");
        touch(&npm.join("dep").join("package.json"), "{}");
        // Another package's copy (another version): not counted, nor anything unrelated.
        touch(&npm.join("typescript").join("t.js"), "not counted");
        touch(&npm.join("other").join("big.js"), "not counted");
        let user = "[[server]]\nid = \"taplo\"\ncommand = \"taplo\"\nlanguages = [\"toml\"]\n";
        let all = modules(&Registry::load(Some(user)).0, &d);
        let ra = all.iter().find(|m| m.id == "rust-analyzer").unwrap();
        assert_eq!((ra.version.as_deref(), ra.source, ra.size), (Some("2026-12-07"), Source::Updated, 11), "the update, and its files");
        let ext = all.iter().find(|m| m.id == "vscode-langservers-extracted").unwrap();
        assert_eq!(ext.servers, ["eslint", "css", "html", "json"]);
        let package_json = std::fs::metadata(npm.join("vscode-langservers-extracted").join("package.json")).unwrap().len();
        assert_eq!((ext.version.as_deref(), ext.source, ext.size), (Some("4.10.0"), Source::Bundled, package_json + 5 + 1 + 2), "with its own and its hoisted dependencies");
        assert_eq!(all.iter().find(|m| m.id == "taplo").unwrap().source, Source::User);
        assert_eq!(all.iter().find(|m| m.id == "slint-lsp").unwrap(), &Module { id: "slint-lsp".into(), servers: vec!["slint-lsp".into(), "slint-lsp-rust".into()], version: None, source: Source::System, size: 0, shipped: true });
    }

    #[test]
    fn rust_toolchain_problems_come_with_their_install_command() {
        let (message, install) = toolchain_problem(Err(None)).unwrap();
        assert!(message.starts_with("La chaîne Rust n'est pas installée"), "{message}");
        assert!(install.contains("rustup"), "{install}");
        let (message, install) = toolchain_problem(Err(Some("error: toolchain 'x' is not installed".into()))).unwrap();
        assert!(message.ends_with("error: toolchain 'x' is not installed"), "{message}");
        assert_eq!(install, "rustup toolchain install");
        let sysroot = tempfile::tempdir().unwrap();
        assert_eq!(toolchain_problem(Ok(sysroot.path().into())).unwrap().1, "rustup component add rust-src");
        std::fs::create_dir_all(sysroot.path().join("lib").join("rustlib").join("src")).unwrap();
        assert_eq!(toolchain_problem(Ok(sysroot.path().into())), None);
    }

    #[test]
    fn toolchain_probe_never_installs_one() {
        let probe = sysroot_probe(Path::new("."));
        let envs: Vec<_> = probe.as_std().get_envs().collect();
        assert!(envs.contains(&(std::ffi::OsStr::new("RUSTUP_AUTO_INSTALL"), Some(std::ffi::OsStr::new("0")))), "{envs:?}");
    }

    #[test]
    fn npm_server_runs_with_bundled_node() {
        let tmp = tempfile::tempdir().unwrap();
        let d = dirs(tmp.path());
        let pkg = tmp.path().join("res").join("npm").join("node_modules").join("vscode-langservers-extracted");
        touch(&pkg.join("package.json"), r#"{ "version": "4.10.0", "bin": { "vscode-json-language-server": "bin/vscode-json-language-server" } }"#);
        touch(&pkg.join("bin").join("vscode-json-language-server"), "");
        let r = command(&server(None, "json"), &d);
        // The entry as the package's `bin` writes it.
        assert_eq!(r, Resolved { program: node(tmp.path()), args: vec![pkg.join("bin/vscode-json-language-server").display().to_string(), "--stdio".into()], source: Source::Bundled });
        // Without the shipped Node, never the system's: the command as written, from PATH.
        std::fs::remove_dir_all(tmp.path().join("res").join("node")).unwrap();
        assert_eq!(command(&server(None, "json"), &d).program, PathBuf::from("vscode-json-language-server"));
    }
}
