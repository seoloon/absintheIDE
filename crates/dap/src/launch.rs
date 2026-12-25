//! `.absinthe/launch.toml`: the project's debug configurations; the one generated for a Cargo target (the executable
//! named by `cargo build --message-format=json`); and the adapters that run them, shipped with the IDE (conception §7):
//! js-debug (Node, Next.js) in the installer, codelldb (Rust) installed in one click from « Réglages › Modules ».
//! Blocking I/O: call from a blocking task.

use absinthe_i18n::tr;
use std::io;
use std::path::{Path, PathBuf};

use absinthe_lsp::cargo::{parse_line, CargoMessage};
use absinthe_lsp::resolve::{self, Dirs, Module, Source};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::session::Adapter;

/// Relative to the project root.
pub const FILE: &str = ".absinthe/launch.toml";

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Request {
    Launch,
    Attach,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct LaunchConfig {
    pub name: String,
    /// `lldb` (codelldb: Rust), `node` or `chrome` (js-debug).
    #[serde(rename = "type")]
    pub kind: String,
    pub request: Request,
    /// The adapter's own options (`program`, `args`, `cwd`, `env`, `port`…), passed on as written; `${workspaceFolder}`
    /// is the project root.
    #[serde(flatten)]
    pub options: Map<String, Value>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct LaunchFile {
    #[serde(default, rename = "configuration")]
    pub configurations: Vec<LaunchConfig>,
}

pub fn parse(text: &str) -> Result<LaunchFile, String> {
    toml::from_str(text).map_err(|e| format!("{FILE} : {e}"))
}

/// A configuration a window sent may hold what TOML cannot write (a JSON `null`).
pub fn to_toml(file: &LaunchFile) -> Result<String, String> {
    toml::to_string(file).map_err(|e| tr!("rs.dap.launch.configuration_cannot_be_written_as", file = FILE, e = e))
}

/// The project's configurations (none without the file).
pub fn load(root: &Path) -> Result<Vec<LaunchConfig>, String> {
    Ok(parse(&read(root)?)?.configurations)
}

/// The text `add` writes: the file as it is, then `config` (what the user confirms, shown whole).
pub fn appended(current: &str, config: &LaunchConfig) -> Result<String, String> {
    let mut text = current.to_string();
    if !text.is_empty() {
        text.push_str(if text.ends_with('\n') { "\n" } else { "\n\n" });
    }
    text.push_str(&to_toml(&LaunchFile { configurations: vec![config.clone()] })?);
    // A file that holds `configuration = [...]` inline, or that was already invalid, is refused rather than broken.
    parse(&text)?;
    Ok(text)
}

/// The file's current text ("" when it does not exist yet).
pub fn read(root: &Path) -> Result<String, String> {
    match std::fs::read_to_string(root.join(FILE)) {
        Ok(t) => Ok(t),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(format!("{FILE} : {e}")),
    }
}

/// Adds `config` at the end of the file (created if needed), after the user confirmed: the rest of the file, comments
/// included, is kept as it is. Written whole or not at all.
pub fn add(root: &Path, config: &LaunchConfig) -> Result<(), String> {
    let text = appended(&read(root)?, config)?;
    absinthe_core::persist::write_atomic_sync(&root.join(FILE), text.as_bytes()).map_err(|e| format!("{FILE} : {e}"))
}

/// The executables a `cargo build --message-format=json` built: (target, path), in cargo's order.
pub fn cargo_executables(json_lines: &str) -> Vec<(String, PathBuf)> {
    json_lines
        .lines()
        .filter_map(|l| match parse_line(l)? {
            CargoMessage::Executable { target, path } => Some((target, PathBuf::from(path))),
            _ => None,
        })
        .collect()
}

/// The configuration that debugs the Cargo target `target` built as `executable` (codelldb), for `add`.
pub fn cargo_configuration(root: &Path, target: &str, executable: &Path) -> LaunchConfig {
    let program = match executable.strip_prefix(root) {
        Ok(rel) => format!("${{workspaceFolder}}/{}", rel.iter().map(|c| c.to_string_lossy()).collect::<Vec<_>>().join("/")),
        Err(_) => executable.display().to_string(),
    };
    let mut options = Map::new();
    options.insert("program".into(), program.into());
    options.insert("args".into(), Value::Array(Vec::new()));
    options.insert("cwd".into(), "${workspaceFolder}".into());
    // The program's output in the debug console: the core refuses `runInTerminal` (codelldb's default asks for it).
    options.insert("terminal".into(), "console".into());
    LaunchConfig { name: target.to_string(), kind: "lldb".into(), request: Request::Launch, options }
}

/// A debug adapter a plugin brings (`[[debugger]]`): never replaces one of the IDE's.
#[derive(Clone, Debug, PartialEq)]
pub struct PluginAdapter {
    pub kind: String,
    pub program: String,
    /// `{port}` is the port it listens on (`tcp`).
    pub args: Vec<String>,
    pub tcp: bool,
    /// The files it debugs (every file when empty).
    pub extensions: Vec<String>,
}

/// Whether a plugin adapter with `extensions` takes the file `path` (all of them when none are listed).
pub fn takes(extensions: &[String], path: &Path) -> bool {
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    extensions.is_empty() || extensions.contains(&ext)
}

/// The DAP type the adapter expects for a configuration's `type`.
fn dap_type(kind: &str) -> &str {
    match kind {
        "node" => "pwa-node",
        "chrome" => "pwa-chrome",
        k => k,
    }
}

/// The `launch` / `attach` arguments of `config` for the project at `root`.
pub fn arguments(config: &LaunchConfig, root: &Path) -> Value {
    fn subst(v: &Value, root: &str) -> Value {
        match v {
            Value::String(s) => Value::String(s.replace("${workspaceFolder}", root)),
            Value::Array(a) => a.iter().map(|x| subst(x, root)).collect(),
            Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), subst(x, root))).collect()),
            x => x.clone(),
        }
    }
    let mut args = subst(&Value::Object(config.options.clone()), &root.display().to_string());
    args["name"] = config.name.clone().into();
    args["type"] = dap_type(&config.kind).into();
    args["request"] = serde_json::to_value(config.request).expect("Request");
    args
}

/// js-debug starts a Node program with `node` from the PATH unless told otherwise: the IDE's own Node then, so a
/// machine without Node can debug too (the configuration's `runtimeExecutable` wins).
pub fn default_runtime(arguments: &mut Value, node: Option<&Path>) {
    if arguments["type"] == "pwa-node"
        && arguments["request"] == "launch"
        && arguments.get("runtimeExecutable").is_none()
        && let Some(node) = node
    {
        arguments["runtimeExecutable"] = node.display().to_string().into();
    }
}

/// Whether the adapter of DAP type `adapter` debugs the file `path` (its breakpoints go only there: codelldb has no
/// use for a `.ts`, nor js-debug for a `.rs`). An unknown adapter gets every file.
pub fn debugs(adapter: &str, path: &Path) -> bool {
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    match adapter {
        "lldb" => ["rs", "c", "h", "cc", "cpp", "cxx", "hpp", "m", "mm", "swift", "zig"].contains(&ext.as_str()),
        "pwa-node" | "pwa-chrome" => ["js", "mjs", "cjs", "jsx", "ts", "mts", "cts", "tsx", "vue", "svelte", "html"].contains(&ext.as_str()),
        _ => true,
    }
}

/// A debug adapter shipped with the IDE (`servers/manifest.toml`), in the folder of its module.
pub struct AdapterModule {
    pub module: &'static str,
    /// The configuration `type`s it runs.
    pub kinds: &'static [&'static str],
    /// The file that starts it, in its folder.
    entry: &'static str,
    /// A script of the shipped Node, listening on a port (js-debug's `dapDebugServer.js <port> <host>`); else an
    /// executable listening on a port too (`--port`): on stdin / stdout, a program printing would write into the
    /// DAP stream (seen with codelldb: the debuggee inherits the adapter's stdout).
    node: bool,
    /// In the installer (else installed from « Réglages › Modules », at the manifest's pinned version).
    pub shipped: bool,
}

impl AdapterModule {
    fn entry(&self, dir: &Path) -> PathBuf {
        self.entry.split('/').fold(dir.to_path_buf(), |d, part| d.join(part))
    }
}

pub const ADAPTERS: [AdapterModule; 2] = [
    AdapterModule { module: "codelldb", kinds: &["lldb"], entry: if cfg!(windows) { "adapter/codelldb.exe" } else { "adapter/codelldb" }, node: false, shipped: false },
    AdapterModule { module: "js-debug", kinds: &["node", "chrome"], entry: "src/dapDebugServer.js", node: true, shipped: true },
];

/// Where the adapter is installed, the update first.
pub fn module_dir(adapter: &AdapterModule, dirs: &Dirs) -> Option<(PathBuf, Source)> {
    let updated = dirs.updated.as_ref().map(|d| (d.join(adapter.module), Source::Updated));
    let bundled = dirs.bundled.as_ref().map(|d| (d.join(adapter.module), Source::Bundled));
    [updated, bundled].into_iter().flatten().find(|(dir, _)| adapter.entry(dir).is_file())
}

/// What runs configurations of type `kind`. Never from `PATH`: only the adapters of the IDE's folders.
/// `plugins`: the adapters of the plugins active now in this project (checked against their permissions by the caller).
pub fn adapter(kind: &str, dirs: &Dirs, plugins: &[PluginAdapter]) -> Result<Adapter, String> {
    if !ADAPTERS.iter().any(|a| a.kinds.contains(&kind))
        && let Some(p) = plugins.iter().find(|a| a.kind == kind)
    {
        return Ok(Adapter { id: p.kind.clone(), program: p.program.clone(), args: p.args.clone(), tcp: p.tcp, extensions: p.extensions.clone() });
    }
    let m = ADAPTERS.iter().find(|a| a.kinds.contains(&kind)).ok_or_else(|| tr!("rs.dap.launch.unknown_debug_type_lldb_node", kind = kind))?;
    let (dir, _) = module_dir(m, dirs).ok_or_else(|| tr!("rs.dap.launch.the_debug_adapter_is_not", a0 = m.module))?;
    let entry = m.entry(&dir).display().to_string();
    let id = dap_type(kind).to_string();
    if m.node {
        let node = dirs.node().ok_or_else(|| tr!("rs.dap.launch.the_node_shipped_with_the", a0 = m.module))?;
        return Ok(Adapter { id, program: node.display().to_string(), args: vec![entry, "{port}".into(), "127.0.0.1".into()], tcp: true, extensions: Vec::new() });
    }
    Ok(Adapter { id, program: entry, args: vec!["--port".into(), "{port}".into()], tcp: true, extensions: Vec::new() })
}

/// The adapters as « Réglages › Modules » lists them (after the language servers). Reads the disk.
pub fn modules(dirs: &Dirs) -> Vec<Module> {
    ADAPTERS
        .iter()
        .map(|a| {
            let found = module_dir(a, dirs);
            Module {
                id: a.module.to_string(),
                servers: vec![a.module.to_string()],
                version: found.as_ref().and_then(|(d, _)| Some(std::fs::read_to_string(d.join("version")).ok()?.trim().to_string())),
                source: found.as_ref().map_or(Source::Missing, |f| f.1),
                size: found.as_ref().map_or(0, |(d, _)| resolve::dir_size(d)),
                shipped: a.shipped,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_toml_roundtrip() {
        let text = r#"# Mes configurations
[[configuration]]
name = "demo"
type = "lldb"
request = "launch"
program = "${workspaceFolder}/target/debug/demo.exe"
args = ["--verbose", "é😀"]
cwd = "${workspaceFolder}"
env = { RUST_LOG = "debug" }

[[configuration]]
name = "serveur Node"
type = "node"
request = "attach"
port = 9229
"#;
        let file = parse(text).unwrap();
        assert_eq!(file.configurations.len(), 2);
        assert_eq!((file.configurations[1].request, &file.configurations[1].options["port"]), (Request::Attach, &Value::from(9229)));
        assert_eq!(parse(&to_toml(&file).unwrap()).unwrap(), file);

        // The DAP arguments: the project root in place of ${workspaceFolder}, js-debug's own type names.
        let args = arguments(&file.configurations[0], Path::new("C:/p"));
        assert_eq!(args["program"], "C:/p/target/debug/demo.exe");
        assert_eq!(args["env"]["RUST_LOG"], "debug");
        assert_eq!((&args["type"], &args["request"], &args["name"]), (&"lldb".into(), &"launch".into(), &"demo".into()));
        assert_eq!(arguments(&file.configurations[1], Path::new("C:/p"))["type"], "pwa-node");

        // A configuration added (after confirmation) goes at the end; the user's text and comments stay.
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load(dir.path()).unwrap(), [], "no file: no configuration");
        std::fs::create_dir_all(dir.path().join(".absinthe")).unwrap();
        std::fs::write(dir.path().join(FILE), text).unwrap();
        let added = cargo_configuration(dir.path(), "outil", &dir.path().join("target").join("debug").join("outil.exe"));
        add(dir.path(), &added).unwrap();
        let written = std::fs::read_to_string(dir.path().join(FILE)).unwrap();
        assert!(written.starts_with(text), "{written}");
        assert_eq!(load(dir.path()).unwrap(), [file.configurations.clone(), vec![added]].concat());
        // Created when absent.
        let empty = tempfile::tempdir().unwrap();
        add(empty.path(), &file.configurations[1]).unwrap();
        assert_eq!(load(empty.path()).unwrap(), [file.configurations[1].clone()]);

        let error = parse("[[configuration]]\nname = 1\n").unwrap_err();
        assert!(error.starts_with(FILE), "{error}");

        // Refused, the file untouched: an inline `configuration = [...]` (appending would break it), a JSON null.
        let inline = "configuration = [{ name = \"a\", type = \"node\", request = \"launch\" }]\n";
        std::fs::write(empty.path().join(FILE), inline).unwrap();
        assert!(add(empty.path(), &file.configurations[1]).is_err());
        assert_eq!(std::fs::read_to_string(empty.path().join(FILE)).unwrap(), inline);
        let mut null = file.configurations[1].clone();
        null.options.insert("port".into(), Value::Null);
        assert!(appended("", &null).unwrap_err().contains("TOML"), "an error, not a panic");

        // js-debug runs the program with the IDE's Node unless the configuration names one.
        let node = Path::new("C:/ide/node.exe");
        let mut launch = serde_json::json!({ "type": "pwa-node", "request": "launch" });
        default_runtime(&mut launch, Some(node));
        assert_eq!(launch["runtimeExecutable"], "C:/ide/node.exe");
        let mut own = serde_json::json!({ "type": "pwa-node", "request": "launch", "runtimeExecutable": "deno" });
        default_runtime(&mut own, Some(node));
        assert_eq!(own["runtimeExecutable"], "deno");
        let mut attach = serde_json::json!({ "type": "pwa-node", "request": "attach" });
        default_runtime(&mut attach, Some(node));
        assert!(attach.get("runtimeExecutable").is_none());
        // Each adapter gets its own languages' breakpoints.
        assert!(debugs("lldb", Path::new("src/main.rs")) && !debugs("lldb", Path::new("app.ts")));
        assert!(debugs("pwa-node", Path::new("app.TS")) && !debugs("pwa-node", Path::new("src/main.rs")));
    }

    #[test]
    fn cargo_target_executable_is_found() {
        // Captured from `cargo build --message-format=json` on a package with a library, `main.rs` and `src/bin/outil.rs`.
        let exes = cargo_executables(include_str!("../tests/fixtures/cargo-build.jsonl"));
        let root = Path::new(r"C:\projets\demo");
        assert_eq!(exes, [("demo".to_string(), root.join(r"target\debug\demo.exe")), ("outil".to_string(), root.join(r"target\debug\outil.exe"))], "the library has no executable");
        let config = cargo_configuration(root, &exes[1].0, &exes[1].1);
        assert_eq!((config.name.as_str(), config.kind.as_str(), config.request), ("outil", "lldb", Request::Launch));
        assert_eq!(config.options["program"], "${workspaceFolder}/target/debug/outil.exe", "relative to the project: it can move");
        let args = arguments(&config, root);
        assert_eq!(PathBuf::from(args["program"].as_str().unwrap()), root.join("target").join("debug").join("outil.exe"));
        assert_eq!(args["cwd"], r"C:\projets\demo");
    }

    #[test]
    fn adapters_come_from_the_ide_folders_only() {
        let tmp = tempfile::tempdir().unwrap();
        let dirs = Dirs { updated: Some(tmp.path().join("data")), bundled: Some(tmp.path().join("res")) };
        let error = adapter("lldb", &dirs, &[]).unwrap_err();
        assert!(error.contains("Réglages › Modules › codelldb › Installer"), "{error}");
        assert!(adapter("python", &dirs, &[]).unwrap_err().contains("inconnu"));
        // A plugin's adapter is the one the caller found active; it never takes an IDE type.
        let own = PluginAdapter { kind: "lua".into(), program: "lua-dap".into(), args: vec![], tcp: false, extensions: vec!["lua".into()] };
        assert_eq!(adapter("lua", &dirs, std::slice::from_ref(&own)).unwrap().program, "lua-dap");
        assert!(adapter("lua", &dirs, &[]).is_err());
        assert!(takes(&own.extensions, Path::new("a.LUA")) && !takes(&own.extensions, Path::new("a.rs")));
        assert_eq!((modules(&dirs)[0].source, modules(&dirs)[0].size), (Source::Missing, 0), "« Installer » in Modules");
        let exe = ADAPTERS[0].entry(&tmp.path().join("data").join("codelldb"));
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(&exe, "").unwrap();
        std::fs::write(tmp.path().join("data").join("codelldb").join("version"), "1.12.3\n").unwrap();
        let a = adapter("lldb", &dirs, &[]).unwrap();
        assert_eq!((PathBuf::from(&a.program), a.args.clone(), a.tcp), (exe, vec!["--port".to_string(), "{port}".to_string()], true));
        // js-debug: a script of the shipped Node, listening on a port.
        let script = tmp.path().join("res").join("js-debug").join("src").join("dapDebugServer.js");
        std::fs::create_dir_all(script.parent().unwrap()).unwrap();
        std::fs::write(&script, "").unwrap();
        assert!(adapter("node", &dirs, &[]).unwrap_err().contains("Node livré"));
        let node = tmp.path().join("res").join("node").join(if cfg!(windows) { "node.exe" } else { "bin/node" });
        std::fs::create_dir_all(node.parent().unwrap()).unwrap();
        std::fs::write(&node, "").unwrap();
        let a = adapter("node", &dirs, &[]).unwrap();
        assert_eq!((a.id.as_str(), PathBuf::from(&a.program), a.args.clone(), a.tcp), ("pwa-node", node, vec![script.display().to_string(), "{port}".into(), "127.0.0.1".into()], true));
        let m = modules(&dirs);
        assert_eq!((m[0].id.as_str(), m[0].version.as_deref(), m[0].source), ("codelldb", Some("1.12.3"), Source::Updated));
        assert_eq!((m[1].id.as_str(), m[1].version.as_deref(), m[1].source), ("js-debug", None, Source::Bundled));
    }
}
