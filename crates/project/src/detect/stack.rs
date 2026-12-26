//! Stacks declared by plugins (`[[stack]]` in their `languages.toml`): found like the built-in ones, from data only.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::{on_path, word, PackageManager, PmKind, ProjectProfile, Scan, Script, ScriptSource, ToolHint};

/// Larger version files are not read.
const VERSION_MAX: usize = 256 * 1024;

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct StackDecl {
    pub id: String,
    pub label: String,
    pub color: Option<String>,
    /// Exact names or `*.ext`: one is enough.
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default)]
    pub version: Vec<VersionDecl>,
    #[serde(default)]
    pub package_manager: Vec<ManagerDecl>,
    #[serde(default)]
    pub script: Vec<ScriptDecl>,
    #[serde(default)]
    pub tool: Vec<ToolDeclared>,
}

/// The first group of `regex` in the root's `file`.
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct VersionDecl {
    pub file: String,
    pub regex: String,
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ManagerDecl {
    pub name: String,
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default)]
    pub lockfiles: Vec<String>,
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ScriptDecl {
    pub when: String,
    /// The program, then its arguments.
    pub run: Vec<String>,
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ToolDeclared {
    pub program: String,
    pub label: Option<String>,
    /// By `windows`, `macos`, `linux`: the program, then its arguments.
    #[serde(default)]
    pub install: BTreeMap<String, Vec<String>>,
}

fn matches(pattern: &str, name: &str) -> bool {
    match pattern.strip_prefix('*') {
        Some(end) => name.ends_with(end),
        None => pattern == name,
    }
}

/// The scanned folders holding a file one of `patterns` names, root first.
fn dirs(s: &Scan<'_>, patterns: &[String]) -> Vec<String> {
    s.dirs.iter().filter(|(_, e)| e.iter().any(|e| !e.is_dir && patterns.iter().any(|p| matches(p, &e.name)))).map(|(d, _)| d.clone()).collect()
}

/// A program's name, looked up on the `PATH`: never a path, nothing a shell reads.
pub fn is_program(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-+".contains(&b))
}

/// `argv` as a line for the shell: a plain program name, then each argument as one word.
fn line(p: &mut ProjectProfile, argv: &[String]) -> Option<String> {
    let (program, args) = argv.split_first()?;
    if !is_program(program) {
        return None;
    }
    let mut out = program.clone();
    for a in args {
        out = format!("{out} {}", word(p, "Script", a)?);
    }
    Some(out)
}

async fn version(s: &Scan<'_>, decl: &StackDecl) -> Option<String> {
    for v in &decl.version {
        // Only a file the scan listed at the root: no path, and no link leading out of the project.
        if !s.dirs.iter().any(|(d, e)| d.is_empty() && e.iter().any(|e| e.name == v.file && !e.is_dir && !e.is_symlink)) {
            continue;
        }
        let Some(text) = s.read(&v.file).await.filter(|t| t.len() <= VERSION_MAX) else { continue };
        let found = regex::Regex::new(&v.regex).ok().and_then(|r| r.captures(&text)?.get(1).map(|m| m.as_str().to_string()));
        if found.is_some() {
            return found;
        }
    }
    None
}

/// After the built-in detectors: an id they (or an earlier declaration) already gave is left to them.
pub(super) async fn detect(s: &Scan<'_>, p: &mut ProjectProfile, decls: &[StackDecl]) {
    let os = std::env::consts::OS;
    for decl in decls {
        if p.technologies.iter().any(|t| t.id == decl.id) || dirs(s, &decl.files).is_empty() {
            continue;
        }
        p.tech(&decl.id, &decl.label, version(s, decl).await);
        if let Some(t) = p.technologies.last_mut() {
            t.color = decl.color.clone();
        }
        for m in &decl.package_manager {
            for dir in dirs(s, &m.files) {
                let lockfile = m.lockfiles.iter().find(|l| s.has(&dir, l)).cloned();
                p.package_managers.push(PackageManager { kind: PmKind::Other, name: m.name.clone(), dir, lockfile });
            }
        }
        // `n` is the declaration's: another script appearing renames none.
        for (n, script) in decl.script.iter().enumerate() {
            for dir in dirs(s, std::slice::from_ref(&script.when)) {
                let Some(command) = line(p, &script.run) else { continue };
                p.scripts.push(Script { id: format!("stack:{}:{dir}:{n}", decl.id), label: script.run.join(" "), command, cwd: dir, source: ScriptSource::Stack });
            }
        }
        for tool in &decl.tool {
            if p.recommended_tools.iter().any(|t| t.id == tool.program) {
                continue;
            }
            let install = tool.install.get(os).and_then(|argv| line(p, argv));
            let label = tool.label.clone().unwrap_or_else(|| tool.program.clone());
            p.recommended_tools.push(ToolHint { id: tool.program.clone(), label, present: on_path(&tool.program), install });
        }
    }
}

/// Whether a change of `path` can change what `decls` find. A `*.ext` marker of a stack already found changes nothing
/// (a manager's or a script's own still does).
pub fn concerns(decls: &[StackDecl], profile: &ProjectProfile, path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else { return false };
    decls.iter().any(|d| {
        let found = profile.technologies.iter().any(|t| t.id == d.id);
        let marker = d.files.iter().any(|p| matches(p, name) && !(found && p.starts_with('*')));
        let others = d.package_manager.iter().flat_map(|m| m.files.iter().chain(&m.lockfiles)).chain(d.script.iter().map(|s| &s.when)).chain(d.version.iter().map(|v| &v.file));
        marker || others.into_iter().any(|p| matches(p, name))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detect::{detect, PmKind, ScriptSource};
    use absinthe_core::fs::LocalFs;
    use absinthe_core::process::shell_quote;

    fn lua() -> StackDecl {
        toml::from_str(
            r#"
            id = "lua"
            label = "Lua"
            files = ["*.lua", ".luarc.json", "*.rockspec"]
            version = [{ file = ".lua-version", regex = "([0-9.]+)" }]
            package_manager = [{ name = "luarocks", files = ["*.rockspec"], lockfiles = ["luarocks.lock"] }]
            script = [{ when = "main.lua", run = ["lua", "main.lua"] }]
            tool = [{ program = "luarocks", label = "LuaRocks", install = { windows = ["winget", "install", "x"], macos = ["brew", "install", "luarocks"], linux = ["apt", "install", "luarocks"] } }]
            "#,
        )
        .unwrap()
    }

    fn project(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (rel, text) in files {
            let p = dir.path().join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        dir
    }

    #[tokio::test]
    async fn lua_project() {
        let dir = project(&[("main.lua", ""), (".lua-version", "5.4\n"), ("app/x.rockspec", ""), ("app/luarocks.lock", "")]);
        let p = detect(&LocalFs, dir.path(), &[lua()]).await;
        let t = &p.technologies[0];
        assert_eq!((t.id.as_str(), t.version.as_deref()), ("lua", Some("5.4")));
        let m = &p.package_managers[0];
        assert_eq!((m.name.as_str(), m.kind, m.dir.as_str(), m.lockfile.as_deref()), ("luarocks", PmKind::Other, "app", Some("luarocks.lock")));
        let s = &p.scripts[0];
        assert_eq!((s.id.as_str(), s.label.as_str(), s.command.as_str(), s.cwd.as_str(), s.source), ("stack:lua::0", "lua main.lua", "lua main.lua", "", ScriptSource::Stack));
        let tool = &p.recommended_tools[0];
        let install = if cfg!(windows) { "winget install x" } else if cfg!(target_os = "macos") { "brew install luarocks" } else { "apt install luarocks" };
        assert_eq!((tool.id.as_str(), tool.label.as_str(), tool.install.as_deref()), ("luarocks", "LuaRocks", Some(install)));
    }

    #[tokio::test]
    async fn dependencies_are_not_markers() {
        let dir = project(&[("node_modules/a.lua", ""), ("vendor/b.lua", "")]);
        let p = detect(&LocalFs, dir.path(), &[lua()]).await;
        assert!(p.technologies.is_empty() && p.scripts.is_empty() && p.package_managers.is_empty() && p.recommended_tools.is_empty(), "{p:?}");
    }

    #[tokio::test]
    async fn no_version() {
        for files in [vec![("a.lua", "")], vec![("a.lua", ""), (".lua-version", "latest")]] {
            let dir = project(&files);
            assert_eq!(detect(&LocalFs, dir.path(), &[lua()]).await.technologies[0].version, None);
        }
    }

    #[tokio::test]
    async fn builtin_wins_and_first_wins() {
        let dir = project(&[("Cargo.toml", "[package]\nname = \"demo\"\n"), ("main.lua", "")]);
        let rust = StackDecl { id: "rust".into(), ..lua() };
        let p = detect(&LocalFs, dir.path(), &[rust, lua(), lua()]).await;
        assert_eq!(p.technologies.iter().filter(|t| t.id == "rust").count(), 1);
        assert_eq!(p.scripts.iter().filter(|s| s.source == ScriptSource::Stack).map(|s| s.id.as_str()).collect::<Vec<_>>(), ["stack:lua::0"]);
        assert_eq!(p.technologies.iter().filter(|t| t.id == "lua").count(), 1);
    }

    #[tokio::test]
    async fn arguments_are_one_word() {
        let with = |arg: &str| {
            let mut d = lua();
            d.script[0].run = vec!["lua".into(), arg.into()];
            d
        };
        let dir = project(&[("main.lua", "")]);
        let p = detect(&LocalFs, dir.path(), &[with("x; calc")]).await;
        assert_eq!(p.scripts[0].command, format!("lua {}", shell_quote("x; calc").unwrap()));
        let p = detect(&LocalFs, dir.path(), &[with("a\nb")]).await;
        assert!(p.scripts.is_empty());
        assert_eq!(p.warnings.len(), 1);
    }

    #[tokio::test]
    async fn a_program_that_is_not_a_name_is_not_run() {
        let dir = project(&[("main.lua", "")]);
        for program in ["lua; calc", "$(calc)", "/bin/lua", ""] {
            let mut d = lua();
            d.script[0].run = vec![program.into()];
            assert!(detect(&LocalFs, dir.path(), &[d]).await.scripts.is_empty(), "{program}");
        }
    }

    #[tokio::test]
    async fn the_version_comes_from_a_plain_file_of_the_root() {
        let dir = project(&[("main.lua", ""), ("v", "1.0"), ("p/main.lua", ""), ("p/sub/v", "2.0")]);
        let mut d = lua();
        for file in ["../v", "sub/v"] {
            d.version[0].file = file.into();
            let p = detect(&LocalFs, &dir.path().join("p"), std::slice::from_ref(&d)).await;
            assert_eq!(p.technologies[0].version, None, "{file}");
        }
    }

    #[test]
    fn a_new_manager_or_script_file_of_a_found_stack_is_seen() {
        let mut d = lua();
        d.script[0].when = "*.test".into();
        let mut found = ProjectProfile::default();
        found.tech("lua", "Lua", None);
        for name in ["p/x.rockspec", "p/a.test"] {
            assert!(concerns(std::slice::from_ref(&d), &found, Path::new(name)), "{name}");
        }
    }

    #[tokio::test]
    async fn a_script_keeps_its_id_when_another_appears() {
        let mut d = lua();
        d.script.push(ScriptDecl { when: "test.lua".into(), run: vec!["lua".into(), "test.lua".into()] });
        let dir = project(&[("test.lua", "")]);
        let id = |p: &ProjectProfile| p.scripts.iter().find(|s| s.label == "lua test.lua").unwrap().id.clone();
        let before = id(&detect(&LocalFs, dir.path(), std::slice::from_ref(&d)).await);
        std::fs::write(dir.path().join("main.lua"), "").unwrap();
        assert_eq!(id(&detect(&LocalFs, dir.path(), std::slice::from_ref(&d)).await), before);
    }

    #[test]
    fn concerns_paths() {
        let (decls, empty) = ([lua()], ProjectProfile::default());
        let mut found = ProjectProfile::default();
        found.tech("lua", "Lua", None);
        assert!(concerns(&decls, &found, Path::new("p/.lua-version")));
        assert!(concerns(&decls, &empty, Path::new("p/a.lua")));
        assert!(!concerns(&decls, &found, Path::new("p/a.lua")));
        assert!(!concerns(&decls, &empty, Path::new("p/a.rs")));
    }
}
