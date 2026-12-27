//! The plugins' tools: where they are, asking before a download, and downloading them.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use absinthe_i18n::tr;
use absinthe_plugins::manifest::{ToolDecl, platform};
use absinthe_lsp::resolve::{Module, Source, dir_size};
use absinthe_plugins::store::{Installed, Store};

use super::{Action, Shell, off_at};

/// Which tools are being installed, and which the user refused: a plugin and a tool id.
#[derive(Default)]
pub(super) struct Installs {
    refused: Mutex<HashSet<(String, String)>>,
    /// One per tool being asked for and installed: two needs make one card.
    busy: Mutex<HashMap<(String, String), Arc<Busy>>>,
}

#[derive(Default)]
struct Busy {
    /// Attempts made so far.
    attempts: AtomicU64,
    /// Held while one is made; why the last one failed.
    failed: Mutex<Option<String>>,
}

/// An offer to install a tool, as « Modules » shows it: what is accepted is what gets installed.
pub struct Offer {
    pub plugin: String,
    pub message: String,
    decl: ToolDecl,
}

impl Installs {
    /// `ask`: `None` when there is nobody to ask. A refusal holds until a need the user `asked` for.
    fn run(&self, key: &(String, String), asked: bool, installed: impl Fn() -> bool, ask: impl FnOnce() -> Option<bool>, install: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
        let busy = self.busy.lock().unwrap().entry(key.clone()).or_default().clone();
        let seen = busy.attempts.load(Ordering::Acquire);
        let mut failed = busy.failed.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if installed() {
            return Ok(());
        }
        // The attempt this need waited for answers it too.
        if busy.attempts.load(Ordering::Acquire) != seen
            && let Some(e) = &*failed
        {
            return Err(e.clone());
        }
        let refusal = || tr!("rs.app.plugins.tool_install_refused", tool = key.1.as_str());
        if asked {
            self.refused.lock().unwrap().remove(key);
        } else if self.refused.lock().unwrap().contains(key) {
            return Err(refusal());
        }
        let done = match ask() {
            Some(true) => install(),
            Some(false) => {
                self.refused.lock().unwrap().insert(key.clone());
                Err(refusal())
            }
            None => Err(tr!("rs.app.plugins.nobody_to_ask").into()),
        };
        *failed = done.as_ref().err().cloned();
        busy.attempts.fetch_add(1, Ordering::Release);
        done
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
            let installed = tools.installed_version(plugin, &decl.id);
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
async fn fetch_tool(url: &str, max: u64, progress: impl FnMut(u64)) -> Result<Vec<u8>, String> {
    let policy = reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() > 5 || attempt.url().scheme() != "https" { attempt.error(tr!("rs.app.plugins.redirect_refused")) } else { attempt.follow() }
    });
    let client = reqwest::Client::builder().redirect(policy).https_only(true).connect_timeout(Duration::from_secs(30)).read_timeout(Duration::from_secs(60)).build().map_err(|e| e.to_string())?;
    match super::read_with(client.get(url), max, progress).await? {
        (200, body) => Ok(body),
        (status, _) => Err(tr!("rs.app.plugins.answer", url = url, status = status)),
    }
}

/// The window that shows a card: the one that asked, else the oldest of the closest project holding `root`, else the
/// oldest of all.
fn pick(open: &[(u64, &Path)], window: Option<u64>, root: Option<&Path>) -> Option<u64> {
    let asked = window.filter(|id| open.iter().any(|(w, _)| w == id));
    let holding = || open.iter().filter(|(_, p)| root.is_some_and(|r| r.starts_with(p))).max_by_key(|(id, p)| (p.components().count(), std::cmp::Reverse(*id))).map(|(id, _)| *id);
    asked.or_else(holding).or_else(|| open.iter().map(|(id, _)| *id).min())
}

/// Takes a download off the list when its installation ends, however it ends.
struct Download<'a>(&'a Shell, (String, String));

impl Drop for Download<'_> {
    fn drop(&mut self) {
        self.0.set_download(&self.1, None);
    }
}

impl Shell {
    /// Tool `id` as the enabled plugin `plugin` declares it; `root`: not where the plugin is turned off.
    pub(crate) fn declared_tool(&self, plugin: &str, id: &str, root: Option<&Path>) -> Option<(Installed, ToolDecl)> {
        let installed = self.plugin_store().list().into_iter().find(|i| i.manifest.id == plugin && i.enabled && i.revoked.is_none())?;
        if root.is_some_and(|root| off_at(&installed, root)) {
            return None;
        }
        let decl = installed.manifest.tools.iter().find(|t| t.id == id)?.clone();
        Some((installed, decl))
    }

    /// The same, while it may use tools.
    fn usable_tool(&self, plugin: &str, id: &str, root: Option<&Path>) -> Option<(Installed, ToolDecl)> {
        self.declared_tool(plugin, id, root).filter(|(i, _)| i.granted().allows_tools())
    }

    /// The tool's program at the declared version, installed or shipped; `None` when it must be installed, or may not
    /// be used.
    pub(crate) fn tool_program(&self, plugin: &str, id: &str, root: Option<&Path>) -> Option<PathBuf> {
        let (installed, decl) = self.usable_tool(plugin, id, root)?;
        self.plugin_store().tools().program(plugin, &installed.dir, &decl)
    }

    /// What a server on a tool starts with, and whether the declared version is still to be asked for: the version in
    /// place serves until then.
    pub(crate) fn server_tool(&self, plugin: &str, id: &str, root: Option<&Path>) -> (Option<PathBuf>, bool) {
        if self.usable_tool(plugin, id, root).is_none() {
            return (None, false);
        }
        match self.tool_program(plugin, id, root) {
            Some(program) => (Some(program), false),
            None => (self.plugin_store().tools().previous(plugin, id), true),
        }
    }

    /// Installs tool `id`, asking first in a window (`window`, else one of `root`, else any). `asked`: the user's own
    /// action. Blocking, off the async threads.
    pub(crate) fn need_tool(&self, plugin: &str, id: &str, asked: bool, window: Option<u64>, root: Option<&Path>) -> Result<(), String> {
        let unusable = || tr!("rs.app.plugins.tool_unusable", tool = id);
        let (_, decl) = self.usable_tool(plugin, id, root).ok_or_else(unusable)?;
        if self.tool_program(plugin, id, root).is_some() {
            return Ok(());
        }
        let message = install_message(&decl).ok_or_else(unusable)?;
        let wanted = || self.usable_tool(plugin, id, root).is_some();
        let ask = || self.ask_install(plugin, &message, window, root, wanted);
        let install = || {
            let done = self.download_tool(plugin, &decl, root);
            // A need of the user's own shows its failure where they asked; the others have nowhere else to.
            if let (false, Err(e)) = (asked, &done) {
                self.to_window(window, root, Action::Notice { plugin: plugin.into(), message: e.clone() });
            }
            done
        };
        self.plugins.installs.run(&(plugin.to_string(), id.to_string()), asked, || self.tool_program(plugin, id, root).is_some(), ask, install)
    }

    /// « Install » and « Reinstall » of « Modules »: what it shows before anything is downloaded.
    pub(crate) fn tool_offer(&self, plugin: &str, id: &str) -> Result<Offer, String> {
        let unusable = || tr!("rs.app.plugins.tool_unusable", tool = id);
        let (_, decl) = self.usable_tool(plugin, id, None).ok_or_else(unusable)?;
        let message = install_message(&decl).ok_or_else(unusable)?;
        Ok(Offer { plugin: plugin.into(), message, decl })
    }

    /// The user accepted `offer`. Blocking, off the async threads.
    pub(crate) fn install_offered(&self, offer: Offer) -> Result<(), String> {
        let Offer { plugin, decl, .. } = offer;
        let same = self.usable_tool(&plugin, &decl.id, None).is_some_and(|(_, now)| install_message(&now) == install_message(&decl) && now.platforms.get(platform()).and_then(|s| s.sha256.as_deref()) == decl.platforms.get(platform()).and_then(|s| s.sha256.as_deref()));
        if !same {
            return Err(tr!("rs.app.plugins.tool_unusable", tool = decl.id.as_str()).to_string());
        }
        let key = (plugin.clone(), decl.id.clone());
        self.plugins.installs.run(&key, true, || false, || Some(true), || {
            // Its own programs let go of the files too.
            self.plugins_changed(Some(&plugin));
            let done = self.download_tool(&plugin, &decl, None);
            self.plugins_restart();
            done
        })
    }

    /// Downloads, checks and puts in place; the servers on it stop for that moment only.
    fn download_tool(&self, plugin: &str, decl: &ToolDecl, root: Option<&Path>) -> Result<(), String> {
        let unusable = || tr!("rs.app.plugins.tool_unusable", tool = decl.id.as_str());
        let source = decl.platforms.get(platform()).ok_or_else(unusable)?;
        let (url, size) = (source.url.clone().ok_or_else(unusable)?, source.size.unwrap_or_default());
        // Called from a blocking thread of the runtime.
        let key = (plugin.to_string(), decl.id.clone());
        let mut percent = 0;
        self.set_download(&key, Some((0, size)));
        let archive = self.rt.handle().block_on(fetch_tool(&url, size, |done| {
            // The windows are redrawn once a percent, not at each chunk.
            let now = done * 100 / size.max(1);
            if now != percent {
                percent = now;
                self.set_download(&key, Some((done, size)));
            }
        }));
        // Shown until the tool is in place (unpacking takes its time too).
        let _shown = Download(self, key);
        let archive = archive?;
        // Taken back while the card or the download were open: nothing is put in place.
        self.usable_tool(plugin, &decl.id, root).ok_or_else(unusable)?;
        let staged = self.plugin_store().tools().prepare(plugin, decl, &archive)?;
        self.replacing_tool(&format!("tool:{plugin}/{}", decl.id), || staged.commit().map(drop))
    }

    fn set_download(&self, key: &(String, String), at: Option<(u64, u64)>) {
        {
            let mut all = self.plugins.downloads.lock().unwrap();
            match at {
                Some(at) => all.insert(key.clone(), at),
                None => all.remove(key),
            };
        }
        self.plugins.download_listeners.lock().unwrap().retain(|l| l.unbounded_send(()).is_ok());
    }

    /// The tools being downloaded: plugin, tool, bytes read and expected.
    pub(crate) fn downloads(&self) -> Vec<(String, String, u64, u64)> {
        self.plugins.downloads.lock().unwrap().iter().map(|((p, t), (done, total))| (p.clone(), t.clone(), *done, *total)).collect()
    }

    /// Wakes at each step of `downloads`.
    pub(crate) fn downloads_changed(&self) -> futures::channel::mpsc::UnboundedReceiver<()> {
        let (tx, rx) = futures::channel::mpsc::unbounded();
        self.plugins.download_listeners.lock().unwrap().push(tx);
        rx
    }

    /// « Uninstall » of « Modules »: what runs it stops, and nothing asks for it again before the user does.
    pub(crate) fn uninstall_tool(&self, plugin: &str, id: &str) -> Result<(), String> {
        self.plugins.installs.refused.lock().unwrap().insert((plugin.to_string(), id.to_string()));
        let command = format!("tool:{plugin}/{id}");
        self.stop_debugging(|d| d.adapter.program == command);
        self.plugins_changed(Some(plugin));
        let done = self.replacing_tool(&command, || self.plugin_store().tools().remove(plugin, id));
        self.plugins_restart();
        done
    }

    fn to_window(&self, window: Option<u64>, root: Option<&Path>, action: Action) -> bool {
        let windows = self.plugins.windows.lock().unwrap();
        let open: Vec<(u64, &Path)> = windows.iter().filter(|(_, (_, w))| !w.is_closed()).map(|(id, (p, _))| (*id, p.root.as_path())).collect();
        pick(&open, window, root).and_then(|id| windows.get(&id)).is_some_and(|(_, w)| w.unbounded_send(action).is_ok())
    }

    /// `wanted`: whether the tool may still be installed; the card leaves once it may not.
    fn ask_install(&self, plugin: &str, message: &str, window: Option<u64>, root: Option<&Path>, wanted: impl Fn() -> bool) -> Option<bool> {
        let (answer, wait) = std::sync::mpsc::sync_channel(1);
        let waiting = Arc::new(());
        if !self.to_window(window, root, Action::InstallTool { plugin: plugin.into(), message: message.into(), answer, waiting: Arc::downgrade(&waiting) }) {
            return None;
        }
        let end = Instant::now() + Duration::from_secs(300);
        let mut read = Instant::now();
        loop {
            match wait.recv_timeout(Duration::from_millis(100)) {
                Ok(yes) => return Some(yes),
                Err(RecvTimeoutError::Timeout) if Instant::now() < end => {}
                Err(_) => break,
            }
            if read.elapsed() >= Duration::from_secs(1) {
                read = Instant::now();
                if !wanted() {
                    break;
                }
            }
        }
        drop(waiting);
        self.to_window(window, root, Action::Stale);
        None
    }
}

/// What the card says before a download; `None` for a tool with nothing to download (shipped in its package).
fn install_message(decl: &ToolDecl) -> Option<String> {
    let source = decl.platforms.get(platform()).filter(|s| s.url.is_some())?;
    let host = reqwest::Url::parse(source.url.as_deref()?).ok().and_then(|u| u.host_str().map(str::to_string))?;
    let size = crate::settings::modules::megabytes(source.size.unwrap_or_default());
    Some(tr!("rs.app.plugins.wants_to_install", tool = decl.id.as_str(), version = decl.version.as_str(), size = size, host = host))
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
        std::fs::write(dir.join(".absinthe-version"), format!("1\n{hash}\nls")).unwrap();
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

    #[test]
    fn those_who_waited_for_a_failed_attempt_get_its_answer() {
        for answer in [Some(true), None] {
            let installs = Installs::default();
            let cards = AtomicU32::new(0);
            let start = std::sync::Barrier::new(2);
            std::thread::scope(|s| {
                for _ in 0..2 {
                    s.spawn(|| {
                        start.wait();
                        let ask = || {
                            cards.fetch_add(1, Ordering::SeqCst);
                            std::thread::sleep(std::time::Duration::from_millis(100));
                            answer
                        };
                        assert!(installs.run(&key(), false, || false, ask, || Err("offline".into())).is_err());
                    });
                }
            });
            assert_eq!(cards.load(Ordering::SeqCst), 1, "{answer:?}");
            // A later need tries again.
            assert!(installs.run(&key(), false, || false, || Some(true), || Ok(())).is_ok());
        }
    }

    #[test]
    fn a_card_opens_where_the_need_is() {
        use std::path::Path;
        let open = [(1, Path::new("/other")), (2, Path::new("/p")), (3, Path::new("/p/sub")), (4, Path::new("/p"))];
        assert_eq!(super::pick(&open, Some(4), None), Some(4), "the window that asked");
        assert_eq!(super::pick(&open, None, Some(Path::new("/p/src/deep"))), Some(2), "a server rooted inside a project");
        assert_eq!(super::pick(&open, None, Some(Path::new("/p/sub/x"))), Some(3), "the closest project");
        assert_eq!(super::pick(&open, Some(9), Some(Path::new("/nowhere"))), Some(1));
        assert_eq!(super::pick(&[], None, None), None);
    }

    mod with_a_shell {
        use std::path::Path;
        use std::time::{Duration, Instant};

        use absinthe_plugins::manifest::platform;

        use crate::shell::Shell;
        use crate::shell::plugins::Action;

        /// A plugin with tool `ls`, version `version`, downloaded from a port nobody listens on.
        fn plugin(data: &Path, version: &str) {
            let dir = data.join("sources").join("a.b");
            std::fs::create_dir_all(&dir).unwrap();
            let manifest = format!("id=\"a.b\"\nname=\"n\"\nversion=\"1.0.0\"\npublisher=\"p\"\napi=\"^1.2\"\n[permissions]\ntools=true\n[[tool]]\nid=\"ls\"\nversion=\"{version}\"\n{}={{url=\"https://127.0.0.1:1/x\",sha256=\"{}\",size=9,program=\"ls\"}}\n", platform(), "a".repeat(64));
            std::fs::write(dir.join("absinthe-plugin.toml"), manifest).unwrap();
            crate::shell::plugins::store_at(data).install(&dir, &["tools".into()], &["tools".into()]).unwrap();
        }

        fn next(actions: &mut futures::channel::mpsc::UnboundedReceiver<Action>) -> Action {
            let end = Instant::now() + Duration::from_secs(20);
            loop {
                match actions.try_recv() {
                    Ok(Action::Status) => {}
                    Ok(action) => return action,
                    Err(_) => std::thread::sleep(Duration::from_millis(20)),
                }
                assert!(Instant::now() < end, "no action");
            }
        }

        fn need(shell: &std::sync::Arc<Shell>, root: &Path) -> std::thread::JoinHandle<Result<(), String>> {
            let (shell, root) = (shell.clone(), root.to_path_buf());
            std::thread::spawn(move || shell.need_tool("a.b", "ls", false, None, Some(&root)))
        }

        #[test]
        fn a_download_that_fails_says_so() {
            let (data, dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
            plugin(data.path(), "1");
            let shell = Shell::new(data.path().to_path_buf());
            let project = shell.open_project(dir.path().to_path_buf());
            let (_window, mut actions) = project.plugin_window();
            let needing = need(&shell, dir.path());
            let Action::InstallTool { answer, .. } = next(&mut actions) else { panic!("a card first") };
            answer.send(true).unwrap();
            assert!(needing.join().unwrap().is_err());
            let Action::Notice { plugin, .. } = next(&mut actions) else { panic!("the user is told") };
            assert_eq!(plugin, "a.b");
        }

        #[test]
        fn the_card_leaves_with_its_plugin() {
            let (data, dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
            plugin(data.path(), "1");
            let shell = Shell::new(data.path().to_path_buf());
            let project = shell.open_project(dir.path().to_path_buf());
            let (_window, mut actions) = project.plugin_window();
            let needing = need(&shell, dir.path());
            let Action::InstallTool { answer: _answer, waiting, .. } = next(&mut actions) else { panic!("a card first") };
            crate::shell::plugins::store_at(data.path()).set_enabled("a.b", false).unwrap();
            assert!(matches!(next(&mut actions), Action::Stale));
            assert!(waiting.upgrade().is_none());
            assert!(needing.join().unwrap().is_err());
        }

        #[test]
        fn a_tool_is_not_to_be_had_where_its_plugin_is_off() {
            let (data, dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
            plugin(data.path(), "1");
            let shell = Shell::new(data.path().to_path_buf());
            let project = shell.open_project(dir.path().to_path_buf());
            let (_window, mut actions) = project.plugin_window();
            let store = crate::shell::plugins::store_at(data.path());
            store.set_enabled_in("a.b", &dir.path().display().to_string(), false).unwrap();
            assert!(shell.need_tool("a.b", "ls", true, None, Some(dir.path())).is_err());
            assert!(actions.try_recv().is_err(), "no card");
            assert!(shell.declared_tool("a.b", "ls", None).is_some(), "elsewhere it is");
        }

        #[test]
        fn the_version_in_place_serves_until_the_new_one_is() {
            let data = tempfile::tempdir().unwrap();
            plugin(data.path(), "2");
            let shell = Shell::new(data.path().to_path_buf());
            assert_eq!(shell.server_tool("a.b", "ls", None), (None, true));
            let folder = shell.plugin_store().tools().dir("a.b", "ls");
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("ls"), "x").unwrap();
            std::fs::write(folder.join(".absinthe-version"), format!("1\n{}\nls", "b".repeat(64))).unwrap();
            assert_eq!(shell.server_tool("a.b", "ls", None), (Some(folder.join("ls")), true), "used, and the new one asked for");
            std::fs::write(folder.join(".absinthe-version"), format!("2\n{}\nls", "a".repeat(64))).unwrap();
            assert_eq!(shell.server_tool("a.b", "ls", None), (Some(folder.join("ls")), false));
            // Without the permission, neither.
            crate::shell::plugins::store_at(data.path()).revoke("a.b", "tools").unwrap();
            assert_eq!(shell.server_tool("a.b", "ls", None), (None, false));
        }

        #[test]
        fn modules_asks_about_what_it_will_install() {
            let data = tempfile::tempdir().unwrap();
            plugin(data.path(), "1");
            let shell = Shell::new(data.path().to_path_buf());
            let offer = shell.tool_offer("a.b", "ls").unwrap();
            assert!(offer.message.contains("127.0.0.1") && offer.plugin == "a.b", "{}", offer.message);
            // The plugin changed under the card: what was accepted is no longer what would come.
            plugin(data.path(), "2");
            assert!(shell.install_offered(offer).is_err());
        }
    }
}
