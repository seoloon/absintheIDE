//! The plugins' tools: where they are, asking before a download, and downloading them.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use absinthe_i18n::tr;
use absinthe_plugins::manifest::{ToolDecl, platform};
use absinthe_lsp::resolve::{Module, Source, dir_size};
use absinthe_plugins::store::{Installed, Store};

use super::{Action, Shell};

/// Which tools are being installed, and which the user refused: a plugin and a tool id.
#[derive(Default)]
pub(super) struct Installs {
    refused: Mutex<HashSet<(String, String)>>,
    /// Each held while its tool is asked for and installed: two needs make one card.
    busy: Mutex<HashMap<(String, String), Arc<Mutex<()>>>>,
}

impl Installs {
    /// `ask`: `None` when there is nobody to ask. A refusal holds until a need the user `asked` for.
    fn run(&self, key: &(String, String), asked: bool, installed: impl Fn() -> bool, ask: impl FnOnce() -> Option<bool>, install: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
        let busy = self.busy.lock().unwrap().entry(key.clone()).or_default().clone();
        let _busy = busy.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if installed() {
            return Ok(());
        }
        let refusal = || tr!("rs.app.plugins.tool_install_refused", tool = key.1.as_str());
        if asked {
            self.refused.lock().unwrap().remove(key);
        } else if self.refused.lock().unwrap().contains(key) {
            return Err(refusal());
        }
        match ask() {
            Some(true) => install(),
            Some(false) => {
                self.refused.lock().unwrap().insert(key.clone());
                Err(refusal())
            }
            None => Err(tr!("rs.app.plugins.nobody_to_ask").into()),
        }
    }
}

/// A tool in « Settings › Modules »: `plugins/<plugin>/<tool>`, its folder under the servers'.
pub fn tool_ref_of_module(id: &str) -> Option<(&str, &str)> {
    id.strip_prefix("plugins/")?.split_once('/')
}

/// The downloaded tools of the enabled plugins that may use them; one installed at another version says both.
pub fn tool_modules(store: &Store) -> Vec<Module> {
    let tools = store.tools();
    let mut all = Vec::new();
    for i in store.list().into_iter().filter(|i| i.enabled && i.revoked.is_none() && i.granted().allows_tools()) {
        for decl in i.manifest.tools.iter().filter(|t| t.platforms.get(platform()).is_some_and(|s| s.url.is_some())) {
            let plugin = i.manifest.id.as_str();
            let dir = tools.dir(plugin, &decl.id);
            let installed = std::fs::read_to_string(dir.join("version")).ok().and_then(|m| Some(m.lines().next()?.to_string()));
            let current = tools.program(plugin, &i.dir, decl).is_some();
            let version = match &installed {
                Some(old) if !current => format!("{old} → {}", decl.version),
                _ => decl.version.clone(),
            };
            all.push(Module {
                id: format!("plugins/{plugin}/{}", decl.id),
                servers: vec![decl.id.clone()],
                version: Some(version),
                source: if installed.is_some() { Source::Updated } else { Source::Missing },
                size: installed.map_or(0, |_| dir_size(&dir)),
                shipped: false,
            });
        }
    }
    all
}

/// The archive at `url`: HTTPS all the way, `max` bytes at most.
async fn fetch_tool(url: &str, max: u64) -> Result<Vec<u8>, String> {
    let policy = reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() > 5 || attempt.url().scheme() != "https" { attempt.error(tr!("rs.app.plugins.redirect_refused")) } else { attempt.follow() }
    });
    let client = reqwest::Client::builder().redirect(policy).https_only(true).connect_timeout(Duration::from_secs(30)).read_timeout(Duration::from_secs(60)).build().map_err(|e| e.to_string())?;
    match super::read(client.get(url), max).await? {
        (200, body) => Ok(body),
        (status, _) => Err(tr!("rs.app.plugins.answer", url = url, status = status)),
    }
}

impl Shell {
    /// Tool `id` as the enabled plugin `plugin` declares it, while it may use tools.
    pub(super) fn declared_tool(&self, plugin: &str, id: &str) -> Option<(Installed, ToolDecl)> {
        let installed = self.plugin_store().list().into_iter().find(|i| i.manifest.id == plugin && i.enabled && i.revoked.is_none())?;
        let decl = installed.manifest.tools.iter().find(|t| t.id == id)?.clone();
        Some((installed, decl))
    }

    /// The tool's program, installed or shipped; `None` when it must be installed, or may not be used.
    pub fn tool_program(&self, plugin: &str, id: &str) -> Option<PathBuf> {
        let (installed, decl) = self.declared_tool(plugin, id)?;
        installed.granted().allows_tools().then(|| self.plugin_store().tools().program(plugin, &installed.dir, &decl))?
    }

    /// Installs tool `id`, asking first in a window (`window`, else one of `root`, else any). `asked`: the user's own
    /// action. Blocking, off the async threads.
    pub fn need_tool(&self, plugin: &str, id: &str, asked: bool, window: Option<u64>, root: Option<&Path>) -> Result<(), String> {
        self.install_tool(plugin, id, asked, false, window, root)
    }

    /// « Reinstall » of « Modules »: asks and downloads even when it is there.
    pub(crate) fn reinstall_tool(&self, plugin: &str, id: &str) -> Result<(), String> {
        self.install_tool(plugin, id, true, true, None, None)
    }

    /// « Uninstall » of « Modules »: its servers stop, and nothing asks for it again before the user does.
    pub(crate) fn uninstall_tool(&self, plugin: &str, id: &str) -> Result<(), String> {
        self.plugins.installs.refused.lock().unwrap().insert((plugin.to_string(), id.to_string()));
        self.plugin_store().tools().remove(plugin, id)?;
        self.restart_tool_servers(&format!("tool:{plugin}/{id}"));
        Ok(())
    }

    fn install_tool(&self, plugin: &str, id: &str, asked: bool, again: bool, window: Option<u64>, root: Option<&Path>) -> Result<(), String> {
        let unusable = || tr!("rs.app.plugins.tool_unusable", tool = id);
        let usable = || self.declared_tool(plugin, id).filter(|(i, _)| i.granted().allows_tools()).ok_or_else(unusable);
        let (installed, decl) = usable()?;
        if !again && self.tool_program(plugin, id).is_some() {
            return Ok(());
        }
        // A tool shipped in the package is there or never will be: nothing to download.
        let source = decl.platforms.get(platform()).filter(|s| s.url.is_some()).ok_or_else(unusable)?;
        let (url, size) = (source.url.clone().unwrap_or_default(), source.size.unwrap_or_default());
        let host = reqwest::Url::parse(&url).ok().and_then(|u| u.host_str().map(str::to_string)).ok_or_else(unusable)?;
        let message = tr!("rs.app.plugins.wants_to_install", tool = decl.id.as_str(), version = decl.version.as_str(), size = crate::settings::modules::megabytes(size), host = host);
        let ask = || self.ask_install(plugin, &message, window, root);
        let install = || {
            // Called from a blocking thread of the runtime.
            let archive = self.rt.handle().block_on(fetch_tool(&url, size))?;
            // Taken back while the card or the download were open: nothing is put in place.
            usable()?;
            self.plugin_store().tools().install(plugin, &decl, &archive)?;
            self.restart_tool_servers(&format!("tool:{plugin}/{id}"));
            Ok(())
        };
        self.plugins.installs.run(&(plugin.to_string(), id.to_string()), asked, || !again && self.tool_program(plugin, id).is_some(), ask, install)
    }

    fn ask_install(&self, plugin: &str, message: &str, window: Option<u64>, root: Option<&Path>) -> Option<bool> {
        let send = |action: Action| {
            let windows = self.plugins.windows.lock().unwrap();
            let open = || windows.iter().filter(|(_, (_, w))| !w.is_closed());
            let chosen = window
                .and_then(|id| open().find(|(w, _)| **w == id))
                .or_else(|| open().filter(|(_, (p, _))| Some(p.root.as_path()) == root).min_by_key(|(id, _)| **id))
                .or_else(|| open().min_by_key(|(id, _)| **id));
            chosen.is_some_and(|(_, (_, w))| w.unbounded_send(action).is_ok())
        };
        let (answer, wait) = std::sync::mpsc::sync_channel(1);
        let waiting = Arc::new(());
        if !send(Action::InstallTool { plugin: plugin.into(), message: message.into(), answer, waiting: Arc::downgrade(&waiting) }) {
            return None;
        }
        let end = Instant::now() + Duration::from_secs(300);
        loop {
            match wait.recv_timeout(Duration::from_millis(100)) {
                Ok(yes) => return Some(yes),
                Err(RecvTimeoutError::Timeout) if Instant::now() < end => {}
                Err(_) => break,
            }
        }
        drop(waiting);
        send(Action::Stale);
        None
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

    use super::{Installs, tool_modules};

    fn key() -> (String, String) {
        ("a.b".into(), "ls".into())
    }

    #[test]
    fn a_refusal_holds_until_the_user_acts() {
        let installs = Installs::default();
        let cards = Cell::new(0);
        let need = |asked, answer| {
            installs.run(&key(), asked, || false, || {
                cards.set(cards.get() + 1);
                answer
            }, || Ok(()))
        };
        assert!(need(false, Some(false)).is_err());
        assert!(need(false, Some(true)).is_err(), "not asked again");
        assert_eq!(cards.get(), 1);
        assert!(need(true, Some(true)).is_ok());
        assert_eq!(cards.get(), 2);
        // Nobody to ask is not a refusal.
        assert!(need(false, None).is_err());
        assert!(need(false, Some(true)).is_ok());
        assert_eq!(cards.get(), 4);
    }

    #[test]
    fn modules_lists_the_downloaded_tools_of_enabled_plugins() {
        use absinthe_lsp::resolve::Source;
        use absinthe_plugins::manifest::platform;
        let tmp = tempfile::tempdir().unwrap();
        let store = absinthe_plugins::store::Store::new(tmp.path().join("plugins"));
        let folder = tmp.path().join("dev");
        std::fs::create_dir_all(&folder).unwrap();
        let hash = "a".repeat(64);
        let manifest = format!("id=\"a.b\"\nname=\"n\"\nversion=\"1.0.0\"\npublisher=\"p\"\napi=\"^1.2\"\n[permissions]\ntools=true\n[[tool]]\nid=\"ls\"\nversion=\"2\"\n{}={{url=\"https://h/x\",sha256=\"{hash}\",size=9,program=\"ls\"}}\n[[tool]]\nid=\"shipped\"\nversion=\"1\"\n{0}={{path=\"x\"}}\n", platform());
        std::fs::write(folder.join("absinthe-plugin.toml"), manifest).unwrap();
        store.install(&folder, &["tools".into()], &["tools".into()]).unwrap();
        let one = || {
            let all = tool_modules(&store);
            assert_eq!(all.len(), 1, "a tool shipped in the package is not a module");
            all.into_iter().next().unwrap()
        };
        let m = one();
        assert_eq!((m.id.as_str(), m.version.as_deref(), m.source, m.shipped), ("plugins/a.b/ls", Some("2"), Source::Missing, false));
        let dir = store.tools().dir("a.b", "ls");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("ls"), "12345").unwrap();
        std::fs::write(dir.join("version"), format!("1\n{hash}")).unwrap();
        let m = one();
        assert_eq!((m.version.as_deref(), m.source), (Some("1 → 2"), Source::Updated), "another version is installed");
        assert!(m.size >= 5);
        store.tools().remove("a.b", "ls").unwrap();
        assert_eq!(one().source, Source::Missing);
        store.set_enabled("a.b", false).unwrap();
        assert!(tool_modules(&store).is_empty());
    }

    #[test]
    fn two_needs_at_once_make_one_card_and_one_download() {
        let installs = Installs::default();
        let (done, cards) = (AtomicBool::new(false), AtomicU32::new(0));
        std::thread::scope(|s| {
            for _ in 0..2 {
                s.spawn(|| {
                    let ask = || {
                        cards.fetch_add(1, Ordering::SeqCst);
                        std::thread::sleep(std::time::Duration::from_millis(50));
                        Some(true)
                    };
                    let install = || {
                        done.store(true, Ordering::SeqCst);
                        Ok(())
                    };
                    installs.run(&key(), false, || done.load(Ordering::SeqCst), ask, install).unwrap();
                });
            }
        });
        assert_eq!(cards.load(Ordering::SeqCst), 1);
    }
}
