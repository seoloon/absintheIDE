//! « Docker » (`DockerPanel.tsx`, the editors' right column, jet-01 Data): the engine's containers (Compose projects,
//! then the others), images, volumes and networks; the selected container's log; every action in the menus, nothing
//! removed without naming it. Compose, `exec`, `pull` and the installation are typed in a visible terminal.
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use absinthe_docker::compose::{self, ComposeAction};
use absinthe_docker::detect::{self, DetectEnv, Os};
use absinthe_docker::logs::Follower;
use absinthe_docker::model::{confirm_remove, Container, LogLine, LogStream, Stats};
use absinthe_docker::watch::{DockerView, Watcher};
use absinthe_docker::{Action, DockerState, Engine};
use absinthe_i18n::tr;
use absinthe_project::detect::Service;
use gpui_kit::assets::IconName;
use gpui_kit::component::dock::{BasePanel, Panel, PanelEvent};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::Workbench;
use crate::style;
use crate::ui::dialog::{self, Answer, Confirm};
use crate::ui::menu::{self, Entry};
use crate::ui::{button, icon, icon_button, Side, Tipped as _, Variant};

/// Where the project's own Compose approvals are kept (the Tauri app's key: the same projects stay approved).
const APPROVED: &str = "compose-approved";
/// Lines kept in the log box (`LOG_CAP`).
const LOG_CAP: usize = 5000;

pub(crate) fn env() -> DetectEnv {
    DetectEnv {
        docker_host: std::env::var("DOCKER_HOST").ok(),
        cli: absinthe_project::detect::which("docker"),
        home: std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(Into::into).unwrap_or_default(),
        os: Os::current(),
    }
}

/// Names the engine and Compose accept: nothing the shell could read as more than one word.
fn plain(s: &str) -> Result<&str, String> {
    let ok = !s.is_empty() && s.len() <= 255 && s.chars().all(|c| c.is_ascii_alphanumeric() || "._:/@-".contains(c)) && !s.starts_with('-');
    ok.then_some(s).ok_or_else(|| tr!("rs.app.docker.name_refused", s = format!("{s:?}")))
}

/// What Compose names the project by default: the folder's name, lower case, without what it refuses.
fn project_name(root: &Path) -> String {
    let n: String = root.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default().chars().filter(|c| c.is_ascii_alphanumeric() || "_-".contains(*c)).collect();
    n.trim_start_matches(['-', '_']).to_string()
}

fn compose_file(root: &Path) -> Option<(String, String)> {
    compose::FILES.iter().find_map(|f| std::fs::read_to_string(root.join(f)).ok().map(|t| (f.to_string(), t)))
}

/// The project's Compose file, its services, and whether the user already allowed this text to run here.
#[derive(Clone)]
struct ComposeInfo {
    file: Option<String>,
    project: String,
    hash: String,
    approved: bool,
    services: Vec<Service>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Containers,
    Images,
    Volumes,
    Networks,
}

/// `groupContainers`: by Compose project, then the others. A project's services defined but not created come last.
struct Group {
    project: Option<String>,
    containers: Vec<Container>,
    missing: Vec<String>,
    running: usize,
    total: usize,
}

fn group_containers(containers: &[Container], defined: Option<(&str, Vec<String>)>) -> Vec<Group> {
    let mut projects: std::collections::BTreeMap<String, Vec<Container>> = Default::default();
    let mut other = Vec::new();
    for c in containers {
        match &c.compose {
            Some((p, _)) => projects.entry(p.clone()).or_default().push(c.clone()),
            None => other.push(c.clone()),
        }
    }
    if let Some((p, services)) = &defined {
        if !services.is_empty() {
            projects.entry(p.to_string()).or_default();
        }
    }
    let make = |project: Option<String>, list: Vec<Container>| {
        let made: HashSet<&str> = list.iter().filter_map(|c| c.compose.as_ref().map(|(_, s)| s.as_str())).collect();
        let missing: Vec<String> = match (&project, &defined) {
            (Some(p), Some((d, services))) if p == d => services.iter().filter(|s| !made.contains(s.as_str())).cloned().collect(),
            _ => Vec::new(),
        };
        let running = list.iter().filter(|c| c.state == "running").count();
        let total = list.len() + missing.len();
        Group { project, containers: list, missing, running, total }
    };
    let mut groups: Vec<Group> = projects.into_iter().map(|(p, l)| make(Some(p), l)).collect();
    if !other.is_empty() {
        groups.push(make(None, other));
    }
    groups
}

/// `postgres:17 · 5432 → 54320` (a port once, IPv4 and IPv6 alike).
fn subtitle(c: &Container) -> String {
    let mut parts = vec![c.image.clone()];
    for p in &c.ports {
        let text = match p.public {
            Some(public) => format!("{} → {public}", p.private),
            None => p.private.to_string(),
        };
        if !parts.contains(&text) {
            parts.push(text);
        }
    }
    parts.join(" · ")
}

/// ANSI colour and cursor sequences removed from a log line.
// shortcut: stripped, not rendered (as in the Tauri app), until the log box draws colours.
fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' && chars.peek() == Some(&'[') {
            chars.next();
            for n in chars.by_ref() {
                if ('@'..='~').contains(&n) {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// `HH:MM:SS` of an engine timestamp, in the local zone.
fn log_time(ts: &str) -> String {
    ts.parse::<jiff::Timestamp>().map(|t| t.to_zoned(jiff::tz::TimeZone::system()).strftime("%H:%M:%S").to_string()).unwrap_or_default()
}

pub struct DockerPanel {
    wb: WeakEntity<Workbench>,
    me: WeakEntity<Self>,
    view: Option<DockerView>,
    failure: Option<String>,
    endpoint: Option<String>,
    /// Kept alive while the panel is: dropping it stops the watching.
    watcher: Option<Watcher>,
    _watching: Option<Task<()>>,
    opening: bool,
    compose: Option<ComposeInfo>,
    tab: Tab,
    selected: Option<String>,
    follow: bool,
    collapsed: HashSet<Option<String>>,
    starting: Option<Task<()>>,
    logs: Vec<LogLine>,
    _follower: Option<Follower>,
    _log_poll: Option<Task<()>>,
    stats: HashMap<String, Stats>,
    _stats: Task<()>,
    pub shown: bool,
    focus: FocusHandle,
    scroll: ScrollHandle,
    log_scroll: ScrollHandle,
}

impl EventEmitter<PanelEvent> for DockerPanel {}

impl DockerPanel {
    pub fn new(wb: WeakEntity<Workbench>, _: &mut Window, cx: &mut Context<Self>) -> Self {
        let me = cx.weak_entity();
        // The workbench is being updated while it makes the panel: read after.
        let first = me.clone();
        cx.defer(move |cx| {
            drop(first.update(cx, |this, cx| {
                this.open(cx);
                this.read_compose(cx);
            }))
        });
        // CPU % of the running containers shown, every 2 s (the engine is asked only while the panel is open).
        let stats = cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let Ok(asked) = this.update(cx, |this, cx| this.ask_stats(cx)) else { return };
            if let Some(asked) = asked {
                let got = asked.await;
                if this.update(cx, |this, cx| {
                    this.stats = got.into_iter().map(|s| (s.id.clone(), s)).collect();
                    cx.notify();
                })
                .is_err()
                {
                    return;
                }
            }
        });
        Self {
            wb,
            me,
            view: None,
            failure: None,
            endpoint: None,
            watcher: None,
            _watching: None,
            opening: false,
            compose: None,
            tab: Tab::Containers,
            selected: None,
            follow: true,
            collapsed: HashSet::new(),
            starting: None,
            logs: Vec::new(),
            _follower: None,
            _log_poll: None,
            stats: HashMap::new(),
            _stats: stats,
            shown: false,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            log_scroll: ScrollHandle::new(),
        }
    }

    fn project(&self, cx: &App) -> Option<crate::shell::Project> {
        self.wb.upgrade().map(|w| w.read(cx).project.clone())
    }

    fn restricted(&self, cx: &App) -> bool {
        self.wb.upgrade().is_some_and(|w| w.read(cx).restricted)
    }

    fn running(&self) -> bool {
        matches!(self.view.as_ref().map(|v| &v.state), Some(DockerState::Running { .. } | DockerState::CliMissing { .. }))
    }

    /// `docker_open`: detects the engine and, when it answers, watches it (its state and snapshot). Asked again
    /// (« Réessayer », « Démarrer Docker Desktop »), it detects again while nothing is watched.
    // shortcut: this machine's engine only (the « Machine » choice of a connected SSH host comes with the SSH connections).
    fn open(&mut self, cx: &mut Context<Self>) {
        if self.watcher.is_some() || self.opening {
            return;
        }
        let Some(project) = self.project(cx) else { return };
        self.opening = true;
        let started = project.shell().spawn(async move {
            let state = detect::detect(&env()).await;
            let (endpoint, context) = match &state {
                DockerState::Running { endpoint, context, .. } => (endpoint.clone(), context.clone()),
                DockerState::CliMissing { endpoint } => (endpoint.clone(), None),
                _ => return (state, None),
            };
            let watcher = Watcher::start(endpoint.clone(), context, Duration::from_millis(200), Duration::from_secs(1));
            (state, Some((watcher, endpoint)))
        });
        cx.spawn(async move |this, cx| {
            let started = started.await;
            this.update(cx, |this, cx| {
                this.opening = false;
                let Some((state, watching)) = started else {
                    this.failure = Some("cancelled".into());
                    return cx.notify();
                };
                this.failure = None;
                // The watcher's own state comes with its first snapshot; what was detected shows until then.
                if !(this.running() && watching.is_none()) {
                    this.view = Some(DockerView { state, snapshot: this.view.take().and_then(|v| v.snapshot) });
                }
                if let Some((watcher, endpoint)) = watching {
                    let mut rx = watcher.subscribe();
                    this.endpoint = Some(endpoint);
                    this.watcher = Some(watcher);
                    this.starting = None;
                    this._watching = Some(cx.spawn(async move |this, cx| {
                        while rx.changed().await.is_ok() {
                            let view = rx.borrow_and_update().clone();
                            if this.update(cx, |this, cx| {
                                this.view = Some(view);
                                cx.notify();
                            })
                            .is_err()
                            {
                                return;
                            }
                        }
                    }));
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn read_compose(&mut self, cx: &mut Context<Self>) {
        let Some(project) = self.project(cx) else { return };
        let shell = project.shell().clone();
        let root = project.root.clone();
        let reading = cx.background_spawn(async move {
            let (file, text) = compose_file(&root).unzip();
            let text = text.unwrap_or_default();
            let hash = absinthe_core::persist::fingerprint(text.as_bytes());
            let approved = file.is_some() && shell.store.is_approved(&root, APPROVED, &hash);
            ComposeInfo { file, project: project_name(&root), hash, approved, services: compose::services(&text) }
        });
        cx.spawn(async move |this, cx| {
            let info = reading.await;
            this.update(cx, |this, cx| {
                this.compose = Some(info);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The engine's actions go through a new connection on the core's runtime (as `docker_act` does).
    fn engine_call<T, F, Fut>(&self, cx: &App, call: F) -> Option<impl std::future::Future<Output = Result<T, String>> + use<T, F, Fut>>
    where
        T: Send + 'static,
        F: FnOnce(Engine) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = Result<T, String>> + Send + 'static,
    {
        let (project, endpoint) = (self.project(cx)?, self.endpoint.clone());
        let done = project.shell().spawn(async move {
            let endpoint = endpoint.ok_or_else(|| tr!("rs.app.docker.docker_is_not_open").to_string())?;
            let engine = Engine::connect(&endpoint).map_err(|e| e.to_string())?;
            call(engine).await
        });
        Some(async move { done.await.unwrap_or_else(|| Err("cancelled".into())) })
    }

    fn ask_stats(&self, cx: &App) -> Option<impl std::future::Future<Output = Vec<Stats>> + use<>> {
        let ids: Vec<String> = self.view.as_ref()?.snapshot.as_ref()?.containers.iter().filter(|c| c.state == "running").map(|c| c.id.clone()).take(20).collect();
        if ids.is_empty() || !self.shown {
            return None;
        }
        let asked = self.engine_call(cx, move |e| async move { Ok(e.stats_once(&ids).await) })?;
        Some(async move { asked.await.unwrap_or_default() })
    }

    /// Start, stop, restart or remove a container; a failure is shown.
    fn act(&self, id: String, action: Action, window: &mut Window, cx: &mut App) {
        let Some(done) = self.engine_call(cx, move |e| async move { e.act(&id, action).await.map_err(|e| e.to_string()) }) else { return };
        window
            .spawn(cx, async move |cx| {
                if let Err(e) = done.await {
                    cx.update(|window, cx| dialog::fail(e, window, cx)).ok();
                }
            })
            .detach();
    }

    /// Follows `id`'s log (`None`: stops); the lines shown start again from the container's last ones.
    fn select(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        self.selected = id.clone();
        self.logs.clear();
        self._follower = None;
        self._log_poll = None;
        cx.notify();
        let (Some(id), Some(project), Some(endpoint)) = (id, self.project(cx), self.endpoint.clone()) else { return };
        let started = project.shell().spawn(async move { Engine::connect(&endpoint).ok().map(|e| Follower::start(Arc::new(e), id, Duration::from_secs(1))) });
        self._log_poll = Some(cx.spawn(async move |this, cx| {
            let Some(Some(follower)) = started.await else { return };
            let reader = follower.reader();
            if this.update(cx, |this, _| this._follower = Some(follower)).is_err() {
                return;
            }
            let mut seq = 0;
            loop {
                cx.background_executor().timer(Duration::from_millis(50)).await;
                let (lines, next) = reader.read_from(seq);
                if lines.is_empty() {
                    continue;
                }
                seq = next;
                let kept = this.update(cx, |this, cx| {
                    this.logs.extend(lines);
                    let over = this.logs.len().saturating_sub(LOG_CAP);
                    this.logs.drain(..over);
                    if this.follow {
                        this.log_scroll.scroll_to_bottom();
                    }
                    cx.notify();
                });
                if kept.is_err() {
                    return;
                }
            }
        }));
    }

    /// Types `line` in a new terminal of the project (shown at the bottom).
    fn terminal(&self, line: String, window: &mut Window, cx: &mut App) {
        self.wb
            .update(cx, |w, cx| {
                let root = w.project.root.clone();
                w.typed_terminal(&root, line, window, cx)
            })
            .ok();
    }

    /// `docker exec -it` with bash when the image has it, else sh.
    fn exec(&self, id: &str, window: &mut Window, cx: &mut App) {
        match plain(id) {
            Ok(id) => self.terminal(format!("docker exec -it {id} sh -c \"command -v bash >/dev/null 2>&1 && exec bash || exec sh\""), window, cx),
            Err(e) => dialog::fail(e, window, cx),
        }
    }

    fn pull(&self, image: &str, window: &mut Window, cx: &mut App) {
        match plain(image) {
            Ok(image) => self.terminal(format!("docker pull {image}"), window, cx),
            Err(e) => dialog::fail(e, window, cx),
        }
    }

    /// `composeRun`: the first `up` of a file this machine has not run lists its services first; `down` names what it
    /// removes. The project must be trusted (its images, mounts and ports run on this machine).
    fn compose_run(&self, action: &'static str, services: Vec<String>, window: &mut Window, cx: &mut App) {
        let Some(info) = self.compose.clone().filter(|i| i.file.is_some()) else {
            return dialog::fail(tr!("dockerPanel.no_compose_file_in_this"), window, cx);
        };
        let file = info.file.clone().unwrap_or_default();
        let asked = match action {
            "up" if !info.approved => {
                let list = info.services.iter().map(|s| format!("{}{}", s.name, s.image.as_ref().map(|i| format!(" · {i}")).unwrap_or_default())).collect::<Vec<_>>().join("\n");
                let body = format!("{}\n\n{list}\n\n{}", tr!("dockerPanel.this_file_has_never_been"), tr!("dockerPanel.read_the_file_before_continuing"));
                Some(dialog::confirm(Confirm { title: tr!("dockerPanel.run", file = file.as_str()).into(), body: Some(body), confirm_label: tr!("dockerPanel.run_2").into(), primary: true, ..Default::default() }, window, cx))
            }
            "down" | "downVolumes" => {
                let volumes = action == "downVolumes";
                let mut body = tr!("dockerPanel.down_removes", flag = if volumes { " -v" } else { "" }, project = info.project.as_str()).to_string();
                if volumes {
                    body.push_str(&format!("\n\n{}", tr!("dockerPanel.the_project_s_named_volumes")));
                }
                let title = if volumes { tr!("dockerPanel.remove_the_containers_and_their") } else { tr!("dockerPanel.stop_and_remove_the_containers") };
                Some(dialog::confirm(Confirm { title: title.into(), body: Some(body), confirm_label: tr!("dockerPanel.remove").into(), ..Default::default() }, window, cx))
            }
            _ => None,
        };
        let (wb, me) = (self.wb.clone(), self.me.clone());
        window
            .spawn(cx, async move |cx| {
                if let Some(asked) = asked {
                    if asked.await != Ok(Answer::Yes) {
                        return;
                    }
                }
                let line = wb.update(cx, |w, _| -> Result<String, String> {
                    let root = w.project.root.clone();
                    if !w.project.is_trusted() {
                        return Err(tr!("projectStore.trust_the_project_to_run").into());
                    }
                    let (file, text) = compose_file(&root).ok_or_else(|| tr!("rs.app.docker.no_compose_file_in_the").to_string())?;
                    let hash = absinthe_core::persist::fingerprint(text.as_bytes());
                    let action = match action {
                        "up" => ComposeAction::Up { services: services.iter().map(|s| plain(s).map(String::from)).collect::<Result<_, _>>()? },
                        "stop" => ComposeAction::Stop,
                        "restart" => ComposeAction::Restart,
                        "down" => ComposeAction::Down { volumes: false },
                        _ => ComposeAction::Down { volumes: true },
                    };
                    // The approval is checked against what runs now: a file changed since the panel read it (approved
                    // or not) is refused, so its new content is shown before it runs.
                    let store = &w.project.shell().store;
                    if matches!(action, ComposeAction::Up { .. }) && !store.is_approved(&root, APPROVED, &hash) {
                        if info.approved || hash != info.hash {
                            return Err(tr!("rs.app.docker.this_compose_file_has_never").into());
                        }
                        store.approve(&root, APPROVED, &hash).map_err(|e| e.to_string())?;
                    }
                    let name = project_name(&root);
                    plain(&name)?;
                    Ok(compose::command(Path::new(&file), &name, action).join(" "))
                });
                match line {
                    Ok(Ok(line)) => {
                        me.update_in(cx, |p, window, cx| {
                            p.read_compose(cx);
                            p.terminal(line, window, cx);
                        })
                        .ok();
                    }
                    Ok(Err(e)) => {
                        me.update_in(cx, |p, window, cx| {
                            p.read_compose(cx);
                            dialog::fail(e, window, cx);
                        })
                        .ok();
                    }
                    Err(_) => {}
                }
            })
            .detach();
    }

    /// The container's removal names it; « Supprimer aussi ses volumes anonymes » is the dialog's second button.
    // shortcut: a second button instead of the Tauri dialog's checkbox, until the dialogs take a checkbox.
    fn remove(&self, c: &Container, window: &mut Window, cx: &mut App) {
        let body = format!("{} {} ({}{}", tr!("dockerPanel.the_container"), c.name, c.image, tr!("dockerPanel.will_be_removed_its_internal"));
        let asked = dialog::confirm(
            Confirm { title: tr!("dockerPanel.remove_container", name = c.name.as_str()).into(), body: Some(body), confirm_label: tr!("dockerPanel.remove").into(), alt_label: Some(tr!("dockerPanel.also_remove_its_anonymous_volumes").into()), ..Default::default() },
            window,
            cx,
        );
        let (me, id, name) = (self.me.clone(), c.id.clone(), c.name.clone());
        window
            .spawn(cx, async move |cx| {
                let volumes = match asked.await {
                    Ok(Answer::Yes) => false,
                    Ok(Answer::Alt) => true,
                    _ => return,
                };
                me.update_in(cx, |p, window, cx| {
                    let checked = p.view.as_ref().and_then(|v| v.snapshot.as_ref()).ok_or_else(|| tr!("rs.app.docker.docker_is_not_open").to_string()).and_then(|s| confirm_remove(s, &id, &name).map_err(|e| e.to_string()));
                    if let Err(e) = checked {
                        return dialog::fail(e, window, cx);
                    }
                    if p.selected.as_deref() == Some(id.as_str()) {
                        p.select(None, cx);
                    }
                    p.act(id.clone(), Action::Remove { volumes }, window, cx);
                })
                .ok();
            })
            .detach();
    }

    fn inspect(&self, c: &Container, window: &mut Window, cx: &mut App) {
        let id = c.id.clone();
        let Some(asked) = self.engine_call(cx, move |e| async move { e.inspect(&id).await.map_err(|e| e.to_string()) }) else { return };
        let name = c.name.clone();
        window
            .spawn(cx, async move |cx| {
                let json = asked.await;
                cx.update(|window, cx| match json {
                    Ok(j) => {
                        let body = serde_json::to_string_pretty(&j).unwrap_or_default();
                        // shortcut: the JSON is the dialog's plain text (the Tauri one is a mono block of half the window's height).
                        drop(dialog::confirm(Confirm { title: tr!("dockerPanel.inspect", name = name.as_str()).into(), body: Some(body), confirm_label: tr!("dockerPanel.close").into(), primary: true, ..Default::default() }, window, cx));
                    }
                    Err(e) => dialog::fail(e, window, cx),
                })
                .ok();
            })
            .detach();
    }

    fn container_menu(&self, c: &Container) -> Vec<Entry> {
        let on = c.state == "running";
        let port = c.ports.iter().find_map(|p| p.public);
        let me = self.me.clone();
        let run = |action: Action| {
            let (me, id) = (me.clone(), c.id.clone());
            move |window: &mut Window, cx: &mut App| drop(me.update(cx, |p, cx| p.act(id.clone(), action_copy(&action), window, cx)))
        };
        let with = |f: fn(&Self, &Container, &mut Window, &mut App)| {
            let (me, c) = (me.clone(), c.clone());
            move |window: &mut Window, cx: &mut App| drop(me.update(cx, |p, cx| f(p, &c, window, cx)))
        };
        let (me2, id2, id3, name) = (me.clone(), c.id.clone(), c.id.clone(), c.name.clone());
        vec![
            if on { Entry::item(tr!("dockerPanel.stop"), run(Action::Stop)).icon(IconName::Square) } else { Entry::item(tr!("dockerPanel.start"), run(Action::Start)).icon(IconName::Play) },
            Entry::item(tr!("dockerPanel.restart"), run(Action::Restart)).icon(IconName::RotateCw),
            Entry::item(tr!("dockerPanel.open_a_terminal"), with(|p, c, w, cx| p.exec(&c.id, w, cx))).icon(IconName::SquareTerminal).disabled(!on),
            Entry::item(tr!("dockerPanel.logs"), move |_, cx| drop(me2.update(cx, |p, cx| p.select(Some(id2.clone()), cx)))).icon(IconName::FileSearch),
            Entry::item(tr!("dockerPanel.inspect_2"), with(|p, c, w, cx| p.inspect(c, w, cx))).icon(IconName::FileSearch),
            Entry::item(port.map_or_else(|| tr!("dockerPanel.open_port").to_string(), |p| tr!("dockerPanel.open_localhost", public = p).to_string()), move |_, cx| {
                if let Some(p) = port {
                    cx.open_url(&format!("http://localhost:{p}"));
                }
            })
            .icon(IconName::ExternalLink)
            .disabled(port.is_none()),
            Entry::Separator,
            Entry::item(tr!("dockerPanel.copy_id"), move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(id3.clone()))).icon(IconName::Copy),
            Entry::item(tr!("dockerPanel.copy_name"), move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(name.clone()))).icon(IconName::Copy),
            Entry::Separator,
            Entry::item(tr!("dockerPanel.remove_2"), with(|p, c, w, cx| p.remove(c, w, cx))).svg("brand/trash-2.svg").danger(),
        ]
    }

    fn group_menu(&self, restricted: bool) -> Vec<Entry> {
        // `None`: the trash can (the Lucide set here has no `Trash2`).
        let item = |label: &str, icon: Option<IconName>, action: &'static str| {
            let me = self.me.clone();
            let label = if restricted { tr!("projectStore.restricted_label", label = label).to_string() } else { label.to_string() };
            let e = Entry::item(label, move |window, cx| drop(me.update(cx, |p, cx| p.compose_run(action, Vec::new(), window, cx)))).disabled(restricted);
            match icon {
                Some(i) => e.icon(i),
                None => e.svg("brand/trash-2.svg"),
            }
        };
        vec![
            item(&tr!("dockerPanel.start_the_project_up_d"), Some(IconName::Play), "up"),
            item(&tr!("dockerPanel.stop"), Some(IconName::Square), "stop"),
            item(&tr!("dockerPanel.restart"), Some(IconName::RotateCw), "restart"),
            Entry::Separator,
            item(&tr!("dockerPanel.remove_containers_down"), None, "down").danger(),
            item(&tr!("dockerPanel.remove_containers_and_volumes_down"), None, "downVolumes").danger(),
        ]
    }

    /// « Démarrer Docker Desktop »: starts the installed application, then asks again every 2 s, 120 s at most.
    fn start_engine(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(hint) = detect::start_hint(&env(), |p| p.exists()) else {
            return dialog::fail(tr!("rs.app.docker.no_docker_application_found"), window, cx);
        };
        // `std::process`: the application must outlive its handle.
        if let Err(e) = std::process::Command::new(hint.program).args(hint.args).spawn() {
            return dialog::fail(e, window, cx);
        }
        let t0 = Instant::now();
        self.starting = Some(cx.spawn(async move |this, cx| {
            while t0.elapsed() < Duration::from_secs(120) {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                if this.update(cx, |this, cx| this.open(cx)).is_err() {
                    return;
                }
            }
            this.update(cx, |this, cx| {
                this.starting = None;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    fn install(&self, window: &mut Window, cx: &mut App) {
        let line = detect::install_command(Os::current()).join(" ");
        if line.is_empty() {
            return cx.open_url("https://docs.docker.com/get-docker/");
        }
        let body = format!("{}\n\n{line}\n\n{}", tr!("dockerPanel.this_command_will_be_typed"), tr!("dockerPanel.docker_desktop_asks_for_administrator"));
        let asked = dialog::confirm(Confirm { title: tr!("dockerPanel.install_docker_desktop").into(), body: Some(body), confirm_label: tr!("dockerPanel.install").into(), primary: true, ..Default::default() }, window, cx);
        let me = self.me.clone();
        window
            .spawn(cx, async move |cx| {
                if asked.await == Ok(Answer::Yes) {
                    me.update_in(cx, |p, window, cx| p.terminal(line, window, cx)).ok();
                }
            })
            .detach();
    }
}

fn action_copy(a: &Action) -> Action {
    match a {
        Action::Start => Action::Start,
        Action::Stop => Action::Stop,
        Action::Restart => Action::Restart,
        Action::Remove { volumes } => Action::Remove { volumes: *volumes },
    }
}

impl Focusable for DockerPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BasePanel for DockerPanel {
    fn panel_name(&self) -> &'static str {
        "docker"
    }

    fn set_active(&mut self, active: bool, _: &mut Window, cx: &mut Context<Self>) {
        self.shown = active;
        cx.notify();
    }
}

impl Panel for DockerPanel {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        h_flex().gap_2().child(icon(IconName::Container, 14.).flex_shrink_0()).child("Docker")
    }

    fn title_bar(&self, _: &App) -> bool {
        false
    }
}

impl Render for DockerPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let muted = theme.muted_foreground;
        let restricted = self.restricted(cx);
        let running = self.running();
        let note = |text: String, color: Hsla| div().m(px(14.)).text_size(px(12.)).text_color(color).child(text);

        // The state's badge (`stateBadge`).
        let (badge_text, badge_fg, badge_border, badge_bg) = match self.view.as_ref().map(|v| &v.state) {
            Some(DockerState::Running { .. } | DockerState::CliMissing { .. }) => (tr!("dockerPanel.engine_running").to_string(), theme.primary, theme.primary.opacity(0.4), Some(t.accent_muted)),
            Some(DockerState::Stopped { .. }) => (tr!("dockerPanel.stopped").into(), muted, theme.border, None),
            Some(DockerState::NotInstalled) => (tr!("dockerPanel.not_found").into(), muted, theme.border, None),
            Some(DockerState::Error { .. }) => (tr!("dockerPanel.error").into(), theme.danger, theme.danger.opacity(0.4), None),
            None => ("…".into(), muted, theme.border, None),
        };
        let heading = h_flex()
            .h_9()
            .flex_shrink_0()
            .items_center()
            .gap_2()
            .pl(px(14.))
            .pr(px(10.))
            .text_size(px(11.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(muted)
            .child(div().flex_1().truncate().child("DOCKER"))
            .child(
                h_flex()
                    .h(px(22.))
                    .items_center()
                    .rounded_full()
                    .border_1()
                    .border_color(badge_border)
                    .when_some(badge_bg, |s, bg| s.bg(bg))
                    .px(px(10.))
                    .text_size(px(11.))
                    .text_color(badge_fg)
                    .child(badge_text),
            );

        let tabs = running.then(|| {
            let tab = |id: &'static str, label: String, which: Tab, cx: &mut Context<Self>| {
                let on = self.tab == which;
                let fg = theme.foreground;
                div()
                    .id(id)
                    .rounded(px(8.))
                    .px(px(10.))
                    .py_1()
                    .text_size(px(13.))
                    .map(|s| if on { s.bg(t.accent_muted).text_color(theme.primary) } else { s.text_color(muted).hover(move |s| s.text_color(fg)) })
                    .child(label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.tab = which;
                        cx.notify();
                    }))
            };
            h_flex()
                .flex_shrink_0()
                .gap_1()
                .px(px(10.))
                .pb_2()
                .child(tab("docker-containers", tr!("dockerPanel.containers").into(), Tab::Containers, cx))
                .child(tab("docker-images", "Images".into(), Tab::Images, cx))
                .child(tab("docker-volumes", "Volumes".into(), Tab::Volumes, cx))
                .child(tab("docker-networks", tr!("dockerPanel.networks").into(), Tab::Networks, cx))
        });

        let mut body: Vec<AnyElement> = Vec::new();
        let mut list: Vec<AnyElement> = Vec::new();
        match self.view.as_ref() {
            _ if self.failure.is_some() => body.push(note(self.failure.clone().unwrap_or_default(), theme.danger).into_any_element()),
            None => body.push(note(tr!("dockerPanel.looking_for_the_docker_engine").into(), muted).into_any_element()),
            Some(v) if !running => {
                let (text, hint) = match &v.state {
                    DockerState::Error { message } => (message.clone(), None),
                    DockerState::Stopped { app } => (tr!("dockerPanel.docker_is_not_running").to_string(), app.clone()),
                    _ => (tr!("dockerPanel.docker_is_not_installed_on").to_string(), None),
                };
                let starting = self.starting.is_some();
                let hover = theme.foreground;
                body.push(
                    v_flex()
                        .items_start()
                        .gap_3()
                        .p(px(14.))
                        .text_size(px(12.))
                        .text_color(muted)
                        .child(text)
                        .when(hint.is_some(), |s| {
                            s.child(
                                button("docker-start", if starting { tr!("dockerPanel.starting") } else { tr!("dockerPanel.start_docker_desktop") }, Variant::Primary, false, cx)
                                    .when(starting, |b| b.opacity(0.5))
                                    .when(!starting, |b| b.on_click(cx.listener(|this, _, window, cx| this.start_engine(window, cx)))),
                            )
                        })
                        .when(matches!(v.state, DockerState::NotInstalled), |s| {
                            s.child(button("docker-install", tr!("dockerPanel.install_docker_desktop_2"), Variant::Primary, false, cx).on_click(cx.listener(|this, _, window, cx| this.install(window, cx))))
                        })
                        .child(
                            h_flex()
                                .id("docker-retry")
                                .items_center()
                                .gap(px(6.))
                                .hover(move |s| s.text_color(hover))
                                .child(icon(IconName::RefreshCw, 13.))
                                .child(tr!("dockerPanel.retry"))
                                .on_click(cx.listener(|this, _, _, cx| this.open(cx))),
                        )
                        .into_any_element(),
                );
            }
            Some(v) => {
                if matches!(v.state, DockerState::CliMissing { .. }) {
                    body.push(div().mx(px(14.)).mb_2().text_size(px(11.)).text_color(t.accent_2).child(tr!("dockerPanel.the_docker_command_is_missing")).into_any_element());
                }
                let snapshot = v.snapshot.clone().unwrap_or_default();
                let hover = theme.list_hover;
                // `list`: two lines and a « Copier le nom » menu (and « Mettre à jour (pull) » for an image).
                let simple = |i: usize, key: String, title: String, sub: String, pull: bool| {
                    let (me, k) = (self.me.clone(), key.clone());
                    let cli = !matches!(v.state, DockerState::CliMissing { .. });
                    v_flex()
                        .id(SharedString::from(format!("docker-item-{i}")))
                        .mx(px(6.))
                        .h(px(40.))
                        .justify_center()
                        .rounded(px(8.))
                        .px(px(10.))
                        .hover(move |s| s.bg(hover))
                        .child(div().truncate().text_size(px(13.)).child(title))
                        .child(div().truncate().text_size(px(11.)).text_color(muted).child(sub))
                        .on_mouse_down(MouseButton::Right, move |e, window, cx| {
                            let copy = k.clone();
                            let mut items = vec![Entry::item(tr!("dockerPanel.copy_name"), move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()))).icon(IconName::Copy)];
                            if pull {
                                let (me, image) = (me.clone(), k.clone());
                                items.push(Entry::item(tr!("dockerPanel.update_pull"), move |window, cx| drop(me.update(cx, |p, cx| p.pull(&image, window, cx)))).icon(IconName::RefreshCw).disabled(k.starts_with("sha256:") || !cli));
                            }
                            menu::show(items, e.position, false, window, cx);
                            cx.stop_propagation();
                        })
                        .into_any_element()
                };
                let empty = || div().mx(px(14.)).my_2().text_size(px(12.)).text_color(muted).child(tr!("dockerPanel.nothing_here")).into_any_element();
                match self.tab {
                    Tab::Containers => {
                        let defined = self.compose.as_ref().filter(|c| c.file.is_some()).map(|c| (c.project.as_str(), c.services.iter().map(|s| s.name.clone()).collect()));
                        let groups = group_containers(&snapshot.containers, defined);
                        if groups.is_empty() {
                            list.push(div().mx(px(14.)).my_2().text_size(px(12.)).text_color(muted).child(tr!("dockerPanel.no_container")).into_any_element());
                        }
                        for (gi, g) in groups.iter().enumerate() {
                            let shut = self.collapsed.contains(&g.project);
                            let key = g.project.clone();
                            let fg = theme.foreground;
                            let compose_group = g.project.is_some();
                            let me = self.me.clone();
                            list.push(
                                h_flex()
                                    .id(SharedString::from(format!("docker-group-{gi}")))
                                    .h_8()
                                    .w_full()
                                    .items_center()
                                    .gap(px(6.))
                                    .px_3()
                                    .text_size(px(11.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(muted)
                                    .hover(move |s| s.text_color(fg))
                                    .child(icon(if shut { IconName::ChevronRight } else { IconName::ChevronDown }, 14.))
                                    .child(div().flex_1().truncate().child(g.project.as_ref().map_or_else(|| tr!("dockerPanel.others").to_uppercase(), |p| format!("COMPOSE · {}", p.to_uppercase()))))
                                    .when(compose_group, |s| s.child(format!("{}/{}", g.running, g.total)))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if !this.collapsed.remove(&key) {
                                            this.collapsed.insert(key.clone());
                                        }
                                        cx.notify();
                                    }))
                                    .when(compose_group, |s| {
                                        s.on_mouse_down(MouseButton::Right, move |e, window, cx| {
                                            let Some(items) = me.upgrade().map(|p| p.read(cx).group_menu(restricted)) else { return };
                                            menu::show(items, e.position, false, window, cx);
                                            cx.stop_propagation();
                                        })
                                    })
                                    .into_any_element(),
                            );
                            if shut {
                                continue;
                            }
                            for c in &g.containers {
                                let on = c.state == "running";
                                let cpu = self.stats.get(&c.id).filter(|_| on).map(|s| format!("{:.1} %", s.cpu_percent).replace('.', ","));
                                let sub = if on { subtitle(c) } else if c.status.is_empty() { c.state.clone() } else { c.status.clone() };
                                let title = c.compose.as_ref().map_or_else(|| c.name.clone(), |(_, s)| s.clone());
                                let (me, me_m, me_a, id, id_a, cont) = (self.me.clone(), self.me.clone(), self.me.clone(), c.id.clone(), c.id.clone(), c.clone());
                                let selected = self.selected.as_deref() == Some(c.id.as_str());
                                let action = if on { Action::Stop } else { Action::Start };
                                let label = if on { tr!("dockerPanel.stop") } else { tr!("dockerPanel.start") };
                                list.push(
                                    self.row(&c.id, &title, sub, &c.state, selected, cpu, false, label, if on { IconName::Square } else { IconName::Play }, false, cx)
                                        .on_click(move |_, _, cx| drop(me.update(cx, |p, cx| p.select(Some(id.clone()), cx))))
                                        .on_mouse_down(MouseButton::Right, move |e, window, cx| {
                                            let Some(items) = me_m.upgrade().map(|p| p.read(cx).container_menu(&cont)) else { return };
                                            menu::show(items, e.position, false, window, cx);
                                            cx.stop_propagation();
                                        })
                                        .child(self.row_action(&c.id, label, on, false, move |window, cx| drop(me_a.update(cx, |p, cx| p.act(id_a.clone(), action_copy(&action), window, cx))), cx))
                                        .into_any_element(),
                                );
                            }
                            for s in &g.missing {
                                let (me, service) = (self.me.clone(), s.clone());
                                list.push(
                                    self.row(s, s, tr!("dockerPanel.not_created_yet").into(), "created", false, None, true, tr!("dockerPanel.start"), IconName::Play, restricted, cx)
                                        .child(self.row_action(s, tr!("dockerPanel.start"), false, restricted, move |window, cx| drop(me.update(cx, |p, cx| p.compose_run("up", vec![service.clone()], window, cx))), cx))
                                        .into_any_element(),
                                );
                            }
                        }
                    }
                    Tab::Images => {
                        if snapshot.images.is_empty() {
                            list.push(empty());
                        }
                        for (i, im) in snapshot.images.iter().enumerate() {
                            let key = im.tags.first().cloned().unwrap_or_else(|| im.id.clone());
                            let title = im.tags.first().cloned().unwrap_or_else(|| im.id.get(7..19).unwrap_or(&im.id).to_string());
                            let n = im.size as f64 / 1e6;
                            let mb = tr!("dockerPanel.mb", value = if im.size > 100_000_000 { format!("{n:.0}") } else { format!("{n:.1}") });
                            let count = if im.containers < 0 { "?".to_string() } else { im.containers.to_string() };
                            list.push(simple(i, key, title, format!("{mb} · {}", tr!("rs.app.docker.n_containers", count = count)), true));
                        }
                    }
                    Tab::Volumes => {
                        if snapshot.volumes.is_empty() {
                            list.push(empty());
                        }
                        for (i, vol) in snapshot.volumes.iter().enumerate() {
                            list.push(simple(i, vol.name.clone(), vol.name.clone(), vol.driver.clone(), false));
                        }
                    }
                    Tab::Networks => {
                        if snapshot.networks.is_empty() {
                            list.push(empty());
                        }
                        for (i, n) in snapshot.networks.iter().enumerate() {
                            list.push(simple(i, n.name.clone(), n.name.clone(), format!("{} · {}", n.driver, n.scope), false));
                        }
                    }
                }
            }
        }
        let scrolled = (!list.is_empty()).then(|| {
            div()
                .relative()
                .when(self.tab == Tab::Containers, |s| s.max_h(px(10000.)).flex_shrink(1.))
                .when(self.tab != Tab::Containers, |s| s.flex_1())
                .min_h_0()
                .child(v_flex().id("docker-list").size_full().overflow_y_scroll().track_scroll(&self.scroll).py_1().gap(px(1.)).children(list))
                .child(gpui_kit::component::scroll::Scrollbar::vertical(&self.scroll))
        });

        // The selected container's log (`LogsBox`).
        let logs = (running && self.tab == Tab::Containers).then(|| {
            let name = self.selected.as_ref().map(|id| self.view.as_ref().and_then(|v| v.snapshot.as_ref()).and_then(|s| s.containers.iter().find(|c| &c.id == id)).map_or_else(|| id.clone(), |c| c.name.clone()));
            let fg = theme.foreground;
            v_flex()
                .mx(px(10.))
                .mb(px(10.))
                .min_h(px(140.))
                .flex_1()
                .overflow_hidden()
                .rounded(theme.radius_lg)
                .border_1()
                .border_color(theme.border)
                .bg(theme.title_bar)
                .child(
                    h_flex()
                        .h_9()
                        .flex_shrink_0()
                        .items_center()
                        .justify_between()
                        .border_b_1()
                        .border_color(theme.border)
                        .px_3()
                        .text_size(px(12.))
                        .text_color(muted)
                        .child(div().truncate().child(format!("{}{}", tr!("dockerPanel.logs"), name.as_ref().map(|n| format!(" · {n}")).unwrap_or_default())))
                        .child(
                            div()
                                .id("docker-follow")
                                .rounded(px(8.))
                                .px_2()
                                .py(px(2.))
                                .when(self.follow, |s| s.text_color(theme.primary))
                                .hover(move |s| s.text_color(fg))
                                .child(tr!("dockerPanel.follow"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.follow = !this.follow;
                                    if this.follow {
                                        this.log_scroll.scroll_to_bottom();
                                    }
                                    cx.notify();
                                })),
                        ),
                )
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .child(
                            v_flex()
                                .id("docker-log")
                                .size_full()
                                .overflow_y_scroll()
                                .track_scroll(&self.log_scroll)
                                .px_3()
                                .py_2()
                                .font_family("JetBrains Mono")
                                .text_size(px(11.5))
                                .line_height(px(17.8))
                                .when(self.selected.is_none(), |s| s.child(div().font_family("Sora").text_color(muted).child(tr!("dockerPanel.choose_a_container_to_follow"))))
                                .children(self.logs.iter().map(|l| {
                                    div()
                                        .text_color(if l.stream == LogStream::Err { t.accent_2 } else { theme.foreground })
                                        .child(div().child(format!("{} {}", log_time(&l.ts), strip_ansi(&l.text))))
                                })),
                        )
                        .child(gpui_kit::component::scroll::Scrollbar::vertical(&self.log_scroll)),
                )
        });

        v_flex().size_full().bg(theme.background).track_focus(&self.focus).child(heading).children(tabs).children(body).children(scrolled).children(logs)
    }
}

impl DockerPanel {
    /// `Row`: a dot of the state, the name and its second line, the CPU, the action at the right.
    #[allow(clippy::too_many_arguments)]
    fn row(&self, id: &str, title: &str, sub: String, state: &str, selected: bool, cpu: Option<String>, grey: bool, _label: &str, _icon: IconName, _disabled: bool, cx: &App) -> Stateful<Div> {
        let theme = cx.theme();
        let t = style::tokens(cx);
        let dot = match state {
            "running" => theme.primary,
            "restarting" | "paused" => t.accent_2,
            _ => theme.muted_foreground.opacity(0.6),
        };
        let hover = theme.list_hover;
        h_flex()
            .id(SharedString::from(format!("docker-row-{id}")))
            .mx(px(6.))
            .h(px(44.))
            .items_center()
            .gap(px(10.))
            .rounded(px(8.))
            .px(px(10.))
            .map(|s| if selected { s.bg(t.accent_muted) } else { s.hover(move |s| s.bg(hover)) })
            .when(grey, |s| s.opacity(0.6))
            .child(div().size_2().flex_shrink_0().rounded_full().bg(dot))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().text_size(px(13.)).font_weight(FontWeight::MEDIUM).child(title.to_string()))
                    .child(div().truncate().text_size(px(11.)).text_color(theme.muted_foreground).child(sub)),
            )
            .children(cpu.map(|c| div().flex_shrink_0().text_size(px(11.)).text_color(theme.muted_foreground).child(c)))
    }

    fn row_action(&self, id: &str, label: &str, stop: bool, disabled: bool, run: impl Fn(&mut Window, &mut App) + 'static, cx: &App) -> Stateful<Div> {
        icon_button(SharedString::from(format!("docker-act-{id}")), if stop { IconName::Square } else { IconName::Play }, 28., 14., cx)
            .tip(Side::Top, label.to_string(), None::<&str>)
            .when(disabled, |b| b.opacity(0.4))
            .when(!disabled, |b| {
                b.on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    run(window, cx)
                })
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{log_time, plain, project_name, strip_ansi, Path};

    #[test]
    fn names_with_shell_syntax_are_refused_and_logs_are_plain() {
        assert!(plain("postgres:17-alpine").is_ok() && plain("ghcr.io/a/b@sha256:abc").is_ok());
        for bad in ["", "a b", "a;b", "$(x)", "-rf", "a\"b", "a`b", "a|b"] {
            assert!(plain(bad).is_err(), "{bad:?}");
        }
        assert_eq!(project_name(Path::new("/p/My App.v2")), "myappv2");
        assert_eq!(strip_ansi("\u{1b}[32mok\u{1b}[0m done"), "ok done");
        assert_eq!(log_time("not a time"), "");
    }
}
