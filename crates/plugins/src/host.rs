//! Runs a plugin's WebAssembly. It reaches the world only through the functions of `wit/absinthe-plugin.wit`, each
//! checked here against what the user granted; WASI is given no folder, no network and no environment.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use wasmtime::component::{Component, HasSelf, Linker, ResourceTable};
use wasmtime::{Config, Engine, Store, StoreLimits, StoreLimitsBuilder, Trap};
use wasmtime_wasi::{WasiCtx, WasiCtxBuilder, WasiCtxView, WasiView};

use crate::manifest::{Permissions, is_inside};

mod wit {
    wasmtime::component::bindgen!({ world: "plugin", path: "wit" });
}

use wit::absinthe::plugin::host::{Error, Output, Request, Response};

const TICK: Duration = Duration::from_millis(100);
/// Ticks a command may run; activation gets less.
const COMMAND: u64 = 50;
const ACTIVATE: u64 = 10;
const MEMORY: usize = 256 << 20;
const FILE: u64 = 20 << 20;
const OUTPUT: u64 = 1 << 20;

/// What the application gives a plugin. Everything defaults to « not available ».
pub trait Host: Send + Sync {
    fn project_root(&self) -> Option<PathBuf> {
        None
    }
    /// Whether the project is trusted: programs do not run otherwise.
    fn trusted(&self) -> bool {
        false
    }
    fn log(&self, _plugin: &str, _message: &str) {}
    fn notify(&self, _plugin: &str, _message: &str) {}
    fn document_text(&self, _path: &Path) -> Result<String, String> {
        Err("documents indisponibles".into())
    }
    /// `url`'s host was checked; redirects must not be followed.
    fn fetch(&self, _method: &str, _url: &str, _headers: &[(String, String)], _body: Option<Vec<u8>>) -> Result<(u16, Vec<u8>), String> {
        Err("réseau indisponible".into())
    }
    fn secret(&self, _service: &str, _name: &str) -> Result<Option<String>, String> {
        Err("trousseau indisponible".into())
    }
    fn set_secret(&self, _service: &str, _name: &str, _value: Option<&str>) -> Result<(), String> {
        Err("trousseau indisponible".into())
    }
}

struct State {
    plugin: String,
    granted: Permissions,
    data: PathBuf,
    host: Arc<dyn Host>,
    denied: u32,
    wasi: WasiCtx,
    table: ResourceTable,
    limits: StoreLimits,
}

impl WasiView for State {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView { ctx: &mut self.wasi, table: &mut self.table }
    }
}

fn failed(e: impl std::fmt::Display) -> Error {
    Error::Failed(e.to_string())
}

/// The host name of an `https://` URL with no credentials, or `None`.
fn https_host(url: &str) -> Option<&str> {
    let authority = url.strip_prefix("https://")?.split(['/', '?', '#']).next()?;
    if authority.contains(['@', '\\']) {
        return None;
    }
    let host = authority.split_once(':').map_or(authority, |(h, port)| if port.bytes().all(|b| b.is_ascii_digit()) { h } else { "" });
    (!host.is_empty()).then_some(host)
}

/// A program of the `PATH`, by name only. Absolute folders only (never one relative to the project), executables only.
fn find_program(name: &str) -> Option<PathBuf> {
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    std::env::split_paths(&std::env::var_os("PATH")?).filter(|d| d.is_absolute()).map(|d| d.join(&file)).find(|p| p.is_file())
}

fn configures_programs(path: &Path) -> bool {
    path.components().any(|c| {
        // Windows ignores case and trailing dots and spaces.
        let name = c.as_os_str().to_string_lossy().trim_end_matches(['.', ' ']).to_ascii_lowercase();
        [".git", ".absinthe", ".vscode", ".husky"].contains(&name.as_str()) || name.starts_with("git~")
    })
}

impl State {
    fn deny<T>(&mut self, what: &str) -> Result<T, Error> {
        self.denied += 1;
        self.host.log(&self.plugin, &format!("accès refusé : {what}"));
        Err(Error::Denied(what.to_string()))
    }

    fn need(&mut self, ok: bool, what: &str) -> Result<(), Error> {
        if ok { Ok(()) } else { self.deny(what) }
    }

    /// `path` inside the project, links followed then checked again.
    fn project_path(&mut self, path: &str, write: bool) -> Result<PathBuf, Error> {
        let access = if write { "project:write" } else { "project:read" };
        let granted = self.granted.fs.iter().any(|a| a == access);
        self.need(granted, &format!("fs:{access}"))?;
        let root = self.host.project_root().ok_or_else(|| failed("aucun projet"))?.canonicalize().map_err(failed)?;
        if path == "." {
            return Ok(root);
        }
        if !is_inside(path) {
            return self.deny(&format!("chemin hors du projet : {path}"));
        }
        // The deepest part that exists is resolved: a link on the way cannot lead out.
        let full = root.join(path);
        let existing = full.ancestors().find(|p| p.symlink_metadata().is_ok()).unwrap_or(&root);
        match existing.canonicalize() {
            // Writing where Git, the IDE or an editor look for commands would be a way to run programs.
            Ok(real) if write && (configures_programs(Path::new(path)) || real.strip_prefix(&root).is_ok_and(configures_programs)) => {
                self.deny(&format!("écriture protégée : {path}"))
            }
            Ok(real) if real.starts_with(&root) => Ok(full),
            _ => self.deny(&format!("chemin hors du projet : {path}")),
        }
    }

    fn storage(&self) -> BTreeMap<String, String> {
        std::fs::read(self.data.join("storage.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    fn service(&mut self) -> Result<String, Error> {
        let granted = self.granted.secrets;
        self.need(granted, "secrets")?;
        Ok(format!("com.seoloon.absinthe.plugin.{}", self.plugin))
    }
}

impl wit::absinthe::plugin::host::Host for State {
    fn log(&mut self, message: String) {
        self.host.log(&self.plugin, &message.chars().take(4000).collect::<String>());
    }

    fn notify(&mut self, message: String) {
        self.host.notify(&self.plugin, &message.chars().take(500).collect::<String>());
    }

    fn storage_get(&mut self, key: String) -> Option<String> {
        self.storage().remove(&key)
    }

    fn storage_set(&mut self, key: String, value: Option<String>) -> Result<(), Error> {
        let mut all = self.storage();
        match value {
            Some(v) => all.insert(key, v),
            None => all.remove(&key),
        };
        let bytes = serde_json::to_vec(&all).map_err(failed)?;
        if bytes.len() as u64 > FILE {
            return Err(failed("stockage plein"));
        }
        std::fs::create_dir_all(&self.data).map_err(failed)?;
        std::fs::write(self.data.join("storage.json"), bytes).map_err(failed)
    }

    fn document_text(&mut self, path: String) -> Result<String, Error> {
        let granted = self.granted.documents.iter().any(|a| a == "read");
        self.need(granted, "documents:read")?;
        let root = self.host.project_root().ok_or_else(|| failed("aucun projet"))?;
        if !is_inside(&path) {
            return self.deny(&format!("chemin hors du projet : {path}"));
        }
        self.host.document_text(&root.join(path)).map_err(failed)
    }

    fn read_file(&mut self, path: String) -> Result<Vec<u8>, Error> {
        let path = self.project_path(&path, false)?;
        if path.metadata().map_err(failed)?.len() > FILE {
            return Err(failed("fichier trop gros"));
        }
        std::fs::read(path).map_err(failed)
    }

    fn list_dir(&mut self, path: String) -> Result<Vec<String>, Error> {
        let path = self.project_path(&path, false)?;
        std::fs::read_dir(path).map_err(failed)?.map(|e| Ok(e.map_err(failed)?.file_name().to_string_lossy().into_owned())).collect()
    }

    fn write_file(&mut self, path: String, data: Vec<u8>) -> Result<(), Error> {
        let path = self.project_path(&path, true)?;
        std::fs::create_dir_all(path.parent().ok_or_else(|| failed("chemin sans dossier"))?).map_err(failed)?;
        std::fs::write(path, data).map_err(failed)
    }

    fn run(&mut self, program: String, args: Vec<String>, timeout_ms: u32) -> Result<Output, Error> {
        let granted = self.granted.process.contains(&program);
        self.need(granted, &format!("process:{program}"))?;
        let trusted = self.host.trusted();
        self.need(trusted, "projet non approuvé")?;
        let root = self.host.project_root().ok_or_else(|| failed("aucun projet"))?;
        let exe = find_program(&program).ok_or_else(|| failed(format!("{program} introuvable dans le PATH")))?;
        let mut command = std::process::Command::new(exe);
        command.args(args).current_dir(root).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000); // CREATE_NO_WINDOW
        let mut child = command.spawn().map_err(failed)?;
        // Drained on their own threads: a full pipe would block the program.
        let drain = |r: Option<Box<dyn std::io::Read + Send>>| {
            std::thread::spawn(move || {
                let mut kept = Vec::new();
                if let Some(mut r) = r {
                    let _ = std::io::Read::read_to_end(&mut std::io::Read::take(&mut r, OUTPUT), &mut kept);
                    let _ = std::io::copy(&mut r, &mut std::io::sink());
                }
                String::from_utf8_lossy(&kept).into_owned()
            })
        };
        let stdout = drain(child.stdout.take().map(|s| Box::new(s) as _));
        let stderr = drain(child.stderr.take().map(|s| Box::new(s) as _));
        let deadline = Instant::now() + Duration::from_millis(u64::from(timeout_ms.min(600_000)));
        let status = loop {
            if let Some(status) = child.try_wait().map_err(failed)? {
                break status;
            }
            if Instant::now() > deadline {
                let _ = child.kill();
                let _ = child.wait();
                return Err(failed("délai dépassé"));
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        Ok(Output { code: status.code(), stdout: stdout.join().unwrap_or_default(), stderr: stderr.join().unwrap_or_default() })
    }

    fn fetch(&mut self, req: Request) -> Result<Response, Error> {
        let host = https_host(&req.url).map(str::to_ascii_lowercase);
        let allowed = host.as_deref().is_some_and(|h| self.granted.network.iter().any(|n| n.eq_ignore_ascii_case(h)));
        self.need(allowed, &format!("network:{}", host.unwrap_or_else(|| req.url.clone())))?;
        let (status, body) = self.host.fetch(&req.method, &req.url, &req.headers, req.body).map_err(failed)?;
        Ok(Response { status, body })
    }

    fn secret_get(&mut self, name: String) -> Result<Option<String>, Error> {
        let service = self.service()?;
        self.host.secret(&service, &name).map_err(failed)
    }

    fn secret_set(&mut self, name: String, value: Option<String>) -> Result<(), Error> {
        let service = self.service()?;
        self.host.set_secret(&service, &name, value.as_deref()).map_err(failed)
    }
}

#[derive(Debug)]
pub enum PluginError {
    Timeout,
    /// It trapped (crash, memory limit): the reason.
    Trap(String),
    /// Used again after a failure.
    Stopped,
    Load(String),
}

impl std::fmt::Display for PluginError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Timeout => f.write_str("délai dépassé"),
            Self::Trap(e) => write!(f, "plantage : {e}"),
            Self::Stopped => f.write_str("arrêté après une erreur"),
            Self::Load(e) => write!(f, "chargement impossible : {e}"),
        }
    }
}

/// One engine for every plugin, and the clock that interrupts them. Created only once a plugin has code to run.
pub struct Runtime {
    engine: Engine,
}

impl Runtime {
    pub fn new() -> Result<Self, PluginError> {
        let mut config = Config::new();
        config.epoch_interruption(true);
        let engine = Engine::new(&config).map_err(|e| PluginError::Load(e.to_string()))?;
        let weak = engine.weak();
        std::thread::spawn(move || {
            while let Some(engine) = weak.upgrade() {
                engine.increment_epoch();
                drop(engine);
                std::thread::sleep(TICK);
            }
        });
        Ok(Runtime { engine })
    }

    /// Compiles and activates. Blocking, like every call of the returned plugin: never on an async thread.
    pub fn load(&self, id: &str, wasm: &Path, granted: Permissions, data: &Path, host: Arc<dyn Host>) -> Result<Plugin, PluginError> {
        let err = |e: wasmtime::Error| PluginError::Load(format!("{e:#}"));
        let component = Component::from_file(&self.engine, wasm).map_err(err)?;
        let mut linker = Linker::<State>::new(&self.engine);
        wasmtime_wasi::p2::add_to_linker_sync(&mut linker).map_err(err)?;
        Bindings::add_to_linker::<_, HasSelf<_>>(&mut linker, |s| s).map_err(err)?;
        let state = State {
            plugin: id.into(),
            granted,
            data: data.into(),
            host,
            denied: 0,
            wasi: WasiCtxBuilder::new().build(),
            table: ResourceTable::new(),
            limits: StoreLimitsBuilder::new().memory_size(MEMORY).build(),
        };
        let mut store = Store::new(&self.engine, state);
        store.limiter(|s| &mut s.limits);
        store.set_epoch_deadline(ACTIVATE);
        let bindings = Bindings::instantiate(&mut store, &component, &linker).map_err(err)?;
        let mut plugin = Plugin { store, bindings, stopped: false };
        plugin.call(ACTIVATE, |b, s| b.call_activate(s))?.map_err(PluginError::Load)?;
        Ok(plugin)
    }
}

type Bindings = wit::Plugin;

pub struct Plugin {
    store: Store<State>,
    bindings: Bindings,
    stopped: bool,
}

impl Plugin {
    fn call<T>(&mut self, ticks: u64, f: impl FnOnce(&Bindings, &mut Store<State>) -> wasmtime::Result<T>) -> Result<T, PluginError> {
        if self.stopped {
            return Err(PluginError::Stopped);
        }
        // shortcut: time spent in host functions (a slow program or request) counts against the deadline only once
        // the plugin runs again; a long `run` can end a command. Count it apart when a plugin needs it.
        self.store.set_epoch_deadline(ticks);
        f(&self.bindings, &mut self.store).map_err(|e| {
            self.stopped = true;
            if matches!(e.downcast_ref::<Trap>(), Some(Trap::Interrupt)) { PluginError::Timeout } else { PluginError::Trap(format!("{e:#}")) }
        })
    }

    pub fn run_command(&mut self, id: &str, args: &str) -> Result<Result<String, String>, PluginError> {
        self.call(COMMAND, |b, s| b.call_run_command(s, id, args))
    }

    /// How many calls were refused since it was loaded.
    pub fn denied(&self) -> u32 {
        self.store.data().denied
    }
}
