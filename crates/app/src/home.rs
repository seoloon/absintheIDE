//! The window without a project (design jet 03): one field that finds a project or takes a URL, a path or a host; the
//! highlighted project on top; below, a column per folder. A click opens. The grid and the top panel are views of their
//! own, cached: the light and the cursor redraw neither.
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt as _;
use serde::{Deserialize, Serialize};

use absinthe_agents::session::SessionState;
use absinthe_core::persist::RecentProject;
use absinthe_i18n::{tr, trn};
use absinthe_project::detect::ProjectProfile;
use gpui_kit::assets::IconName;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;

use crate::shell::{GitInfo, Shell};
use crate::ui::dialog::{self, Prompt};
use crate::ui::menu::{self, Entry};
use crate::windows;
use crate::workbench::{Benches, OpenWindows, Workbench};

use backdrop::Dots;
use model::Typed;

mod backdrop;
mod model;
mod view;

actions!(home, [OpenFolder, Settings, NewWindow]);

/// What an opened window is asked to do at once.
#[derive(Clone)]
enum Then {
    Nothing,
    Terminal,
    Run(String),
}

/// What waits in a project's agent sessions.
#[derive(Default, Clone)]
struct Agents {
    permission: Option<String>,
    review: usize,
    /// The name of the agent whose files wait.
    reviewer: String,
}

/// `home.json`: the folders closed, and the last Git state read, drawn at once the next time.
#[derive(Serialize, Deserialize, Default)]
struct Saved {
    closed: Vec<String>,
    git: HashMap<String, GitInfo>,
}

/// `initials`: the first letters of the first two words, else the name's first two.
fn initials(name: &str) -> String {
    let words: Vec<&str> = name.split(|c: char| c.is_whitespace() || "._-".contains(c)).filter(|w| !w.is_empty()).collect();
    let s: String = if words.len() > 1 { words[0].chars().take(1).chain(words[1].chars().take(1)).collect() } else { name.chars().take(2).collect() };
    s.to_uppercase()
}

/// The picture a project shows itself with, from the usual places; the first found. Reads the disk.
fn project_icon(root: &Path) -> Option<PathBuf> {
    const DIRS: [&str; 10] = ["", ".idea", "public", "static", "assets", "resources", "src-tauri/icons", "crates/app/icons", "app", "src/app"];
    const NAMES: [&str; 8] = ["icon.svg", "icon.png", "128x128.png", "logo.svg", "logo.png", "favicon.svg", "favicon.png", "favicon.ico"];
    // shortcut: a fixed list, not a walk of the tree (a monorepo's apps are missed); read a manifest's icon when asked.
    DIRS.iter().flat_map(|d| NAMES.iter().map(move |n| root.join(d).join(n))).find(|p| std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.len() <= 2 << 20))
}

/// Whole days from `secs` (Unix) to today, in the local time.
fn days_ago(secs: i64) -> Option<(i64, i8)> {
    use jiff::{tz::TimeZone, Timestamp};
    let tz = TimeZone::system();
    let then = Timestamp::from_second(secs).ok()?.to_zoned(tz.clone());
    Some(((Timestamp::now().to_zoned(tz).date() - then.date()).get_days() as i64, then.hour()))
}

/// `when`: « ce matin », « aujourd'hui », « hier », the weekday within a week, else the day and month. 0: never opened.
fn when(secs: u64) -> String {
    use jiff::{tz::TimeZone, Timestamp};
    let Some((days, hour)) = days_ago(secs as i64).filter(|_| secs > 0) else { return String::new() };
    if days <= 0 {
        return if hour < 12 { tr!("home.this_morning").into() } else { tr!("home.today").into() };
    }
    if days == 1 {
        return tr!("history.yesterday").into();
    }
    let Ok(then) = Timestamp::from_second(secs as i64) else { return String::new() };
    let then = then.to_zoned(TimeZone::system());
    if days < 7 {
        let names: Vec<&str> = tr!("rs.app.home.weekdays").split(',').collect();
        return names.get(then.weekday().to_sunday_zero_offset() as usize).copied().unwrap_or_default().to_string();
    }
    let months: Vec<&str> = tr!("rs.app.home.months").split(',').collect();
    tr!("rs.app.home.day_month", day = then.day(), month = months.get(then.month() as usize - 1).copied().unwrap_or_default())
}

fn remote(path: &str) -> bool {
    crate::shell::ssh_alias(path).is_some()
}

/// The window of the project at `root`, if one shows it.
fn window_of(root: &Path, cx: &App) -> Option<AnyWindowHandle> {
    cx.try_global::<Benches>()?.0.iter().find(|(_, w)| w.upgrade().is_some_and(|w| w.read(cx).project.root == root)).map(|(h, _)| *h)
}

fn run_then(window: AnyWindowHandle, root: &Path, then: Then, cx: &mut App) {
    window
        .update(cx, |_, window, cx| {
            window.activate_window();
            let Some(bench) = cx.try_global::<Benches>().and_then(|b| b.0.get(&window.window_handle())?.upgrade()) else { return };
            bench.update(cx, |w: &mut Workbench, cx| match then {
                Then::Nothing => {}
                Then::Terminal => w.terminal_in(root, window, cx),
                Then::Run(id) => w.run_task_when_read(id, window, cx),
            });
        })
        .ok();
}

/// Opens `path` (and then closes `closing`), or shows the window that already has it, and does `then` there.
fn open_and(shell: Arc<Shell>, path: PathBuf, closing: Option<AnyWindowHandle>, then: Then, cx: &mut App) {
    let existing = window_of(&path, cx);
    let opening = existing.is_none().then(|| windows::open_project(&shell, path.clone(), cx));
    cx.spawn(async move |cx| {
        let window = match (existing, opening) {
            (Some(w), _) => w,
            (None, Some(opening)) => match opening.await {
                Ok(w) => w,
                Err(e) => return tracing::error!("fenêtre du projet : {e}"),
            },
            (None, None) => return,
        };
        cx.update(|cx| {
            run_then(window, &path, then, cx);
            if let Some(old) = closing {
                old.update(cx, |_, window, _| window.remove_window()).ok();
            }
        });
    })
    .detach();
}

/// A view that draws a part of the home: cached, redrawn when the home changes, not when something else does.
struct Part {
    home: WeakEntity<Home>,
    draw: fn(&mut Home, &mut Window, &mut Context<Home>) -> AnyElement,
}

impl Render for Part {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let draw = self.draw;
        self.home.update(cx, |home, cx| draw(home, window, cx)).unwrap_or_else(|_| Empty.into_any_element())
    }
}

pub struct Home {
    shell: Arc<Shell>,
    recent: Vec<RecentProject>,
    field: Entity<InputState>,
    /// The highlighted project: what the top panel describes.
    selected: Option<String>,
    /// The one highlighted when the window opened (« Next up » leaves it out).
    first: Option<String>,
    profiles: HashMap<String, ProjectProfile>,
    /// Each local project's own icon, when it has one.
    icons: HashMap<String, PathBuf>,
    git: HashMap<String, GitInfo>,
    /// Commits per day over four weeks, read for a highlighted project.
    activity: HashMap<String, [u32; model::DAYS]>,
    agents: HashMap<PathBuf, Agents>,
    /// Folders closed by a click on their header, kept in `home.json`.
    closed: Vec<String>,
    /// The projects picked for a grouped action.
    picked: BTreeSet<String>,
    /// The pointer resting on a row, before the highlight follows.
    resting: Option<(String, Task<()>)>,
    dots: Entity<Dots>,
    top: Entity<Part>,
    board: Entity<Part>,
    _subs: Vec<Subscription>,
}

impl Home {
    pub fn new(shell: Arc<Shell>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let recent = shell.store.load_recent();
        let field = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("rs.app.home.field")));
        let subs = vec![
            cx.subscribe(&field, |this: &mut Self, _, e: &InputEvent, cx| {
                if matches!(e, InputEvent::Change) {
                    this.searched(cx);
                }
            }),
            cx.observe_global::<OpenWindows>(|_, cx| cx.notify()),
        ];
        // Typing searches at once.
        field.update(cx, |f, cx| f.focus(window, cx));
        let saved: Saved = std::fs::read(shell.store.data_dir().join("home.json"))
            .ok()
            // Before jet 03 the file was the list of closed folders alone.
            .and_then(|b| serde_json::from_slice(&b).ok().or_else(|| serde_json::from_slice(&b).ok().map(|closed| Saved { closed, ..Default::default() })))
            .unwrap_or_default();
        let home = cx.entity().downgrade();
        let part = |draw: fn(&mut Home, &mut Window, &mut Context<Home>) -> AnyElement, cx: &mut Context<Self>| {
            let (home, this) = (home.clone(), cx.entity());
            cx.new(|cx| {
                cx.observe(&this, |_, _, cx| cx.notify()).detach();
                Part { home, draw }
            })
        };
        let (top, board) = (part(Home::top, cx), part(Home::board, cx));
        let first = recent.first().map(|r| r.path.clone());
        let mut this = Self {
            selected: None,
            first: first.clone(),
            shell,
            recent,
            field,
            profiles: HashMap::new(),
            icons: HashMap::new(),
            git: saved.git,
            activity: HashMap::new(),
            agents: HashMap::new(),
            closed: saved.closed,
            picked: BTreeSet::new(),
            resting: None,
            dots: cx.new(|_| Dots::new()),
            top,
            board,
            _subs: subs,
        };
        this.select(first, cx);
        this.read_projects(cx);
        this.read_git(cx);
        this.read_agents(cx);
        this
    }

    /// Each local project's stack, scripts and icon. Only reads files.
    fn read_projects(&mut self, cx: &mut Context<Self>) {
        let (tx, mut rx) = futures::channel::mpsc::unbounded();
        let shell = self.shell.clone();
        let paths: Vec<String> = self.recent.iter().map(|r| r.path.clone()).filter(|p| !remote(p)).collect();
        drop(self.shell.spawn(async move {
            for path in paths {
                let root = PathBuf::from(&path);
                if root.is_dir() {
                    let icon = project_icon(&root);
                    let _ = tx.unbounded_send((path, icon, shell.detect_profile(root).await));
                }
            }
        }));
        cx.spawn(async move |this, cx| {
            while let Some((path, icon, profile)) = rx.next().await {
                let gone = this.update(cx, |this, cx| {
                    if let Some(icon) = icon {
                        this.icons.insert(path.clone(), icon);
                    }
                    this.profiles.insert(path, profile);
                    cx.notify();
                });
                if gone.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// Each local repository's branch and state, a few at a time, shown as they come, then kept.
    fn read_git(&mut self, cx: &mut Context<Self>) {
        let (tx, mut rx) = futures::channel::mpsc::unbounded();
        let shell = self.shell.clone();
        let paths: Vec<String> = self.recent.iter().map(|r| r.path.clone()).filter(|p| !remote(p)).collect();
        drop(self.shell.spawn(async move {
            futures::stream::iter(paths)
                .for_each_concurrent(6, |path| {
                    let (shell, tx) = (shell.clone(), tx.clone());
                    async move {
                        let info = shell.git_overview(PathBuf::from(&path)).await;
                        let _ = tx.unbounded_send((path, info));
                    }
                })
                .await;
        }));
        cx.spawn(async move |this, cx| {
            while let Some((path, info)) = rx.next().await {
                let gone = this.update(cx, |this, cx| {
                    match info {
                        Some(info) => this.git.insert(path, info),
                        None => this.git.remove(&path),
                    };
                    cx.notify();
                });
                if gone.is_err() {
                    return;
                }
            }
            this.update(cx, |this, _| this.save()).ok();
        })
        .detach();
    }

    fn read_agents(&mut self, cx: &mut Context<Self>) {
        let shell = self.shell.clone();
        let reading = cx.background_spawn(async move {
            let data = shell.store.data_dir();
            let specs = crate::shell::agent_specs_of(data);
            let mut out: HashMap<PathBuf, Agents> = HashMap::new();
            for s in absinthe_agents::journal::load_sessions(data).into_iter().filter(|s| !matches!(s.state, SessionState::Finished)) {
                let name = specs.iter().find(|a| a.id == s.agent).map_or_else(|| s.agent.clone(), |a| a.name.clone());
                let a = out.entry(s.project).or_default();
                if !s.pending_permissions.is_empty() {
                    a.permission = Some(name.clone());
                }
                if s.files_to_review > 0 {
                    a.review += s.files_to_review;
                    a.reviewer = name;
                }
            }
            out
        });
        cx.spawn(async move |this, cx| {
            let agents = reading.await;
            this.update(cx, |this, cx| {
                this.agents = agents;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn read_activity(&mut self, path: String, cx: &mut Context<Self>) {
        if remote(&path) || self.activity.contains_key(&path) {
            return;
        }
        let reading = self.shell.spawn({
            let shell = self.shell.clone();
            let root = PathBuf::from(&path);
            async move { shell.git_commit_times(root).await }
        });
        cx.spawn(async move |this, cx| {
            if let Some(times) = reading.await.flatten() {
                this.update(cx, |this, cx| {
                    this.activity.insert(path, model::per_day(times.into_iter().filter_map(|t| days_ago(t).map(|d| d.0))));
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    fn save(&self) {
        let saved = Saved { closed: self.closed.clone(), git: self.git.clone() };
        if let Ok(json) = serde_json::to_vec(&saved)
            && let Err(e) = absinthe_core::persist::write_atomic_sync(&self.shell.store.data_dir().join("home.json"), &json)
        {
            tracing::warn!("home.json : {e}");
        }
    }

    fn select(&mut self, path: Option<String>, cx: &mut Context<Self>) {
        self.resting = None;
        if self.selected != path {
            self.selected = path.clone();
            if let Some(path) = path {
                self.read_activity(path, cx);
            }
            cx.notify();
        }
    }

    /// The highlight follows the pointer only once it rests: crossing rows on the way up changes nothing.
    fn hover(&mut self, path: String, over: bool, cx: &mut Context<Self>) {
        if !over {
            // Going down, the next row says « entered » before this one says « left »: only its own wait is dropped.
            if self.resting.as_ref().is_some_and(|r| r.0 == path) {
                self.resting = None;
            }
            return;
        }
        let row = path.clone();
        self.resting = Some((row, cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(180)).await;
            this.update(cx, |this, cx| {
                this.select(Some(path), cx)
            })
            .ok();
        })));
    }

    fn words(&self, cx: &App) -> String {
        match model::typed(&self.field.read(cx).value()) {
            Typed::Words(w) => w,
            _ => String::new(),
        }
    }

    fn score(&self, r: &RecentProject, words: &str) -> u8 {
        let branch = self.git.get(&r.path).map_or("", |g| g.branch.as_str());
        let stack: Vec<&str> = self.profiles.get(&r.path).map(|p| p.technologies.iter().map(|t| t.label.as_str()).collect()).unwrap_or_default();
        let others: Vec<&str> = [branch, r.folder.as_deref().unwrap_or("")].into_iter().chain(stack).collect();
        model::score(&r.name, &others, words)
    }

    /// The first of the closest matches of a search.
    fn best(&self, cx: &App) -> Option<String> {
        let words = self.words(cx);
        if words.is_empty() {
            return None;
        }
        let mut best: Option<(u8, String)> = None;
        for r in model::groups(&self.recent).into_iter().flat_map(|g| g.1) {
            let s = self.score(&r, &words);
            if s > best.as_ref().map_or(0, |b| b.0) {
                best = Some((s, r.path));
            }
        }
        best.map(|b| b.1)
    }

    /// The field changed: the best match is the one Enter opens.
    fn searched(&mut self, cx: &mut Context<Self>) {
        let best = self.best(cx);
        self.select(best.or_else(|| self.first.clone()), cx);
        cx.notify();
    }

    fn clear_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // `set_value` sends no `Change`.
        self.field.update(cx, |f, cx| f.set_value("", window, cx));
        self.searched(cx);
    }

    /// The groups of each column of the grid, and whether each one is open (a search opens them all).
    fn layout(&self, width: f32, cx: &App) -> Vec<Vec<(model::Group, bool)>> {
        let n = (((width - 24. + 8.) / 258.) as usize).clamp(2, 4);
        let groups = model::groups(&self.recent);
        let open: Vec<bool> = groups.iter().map(|g| !self.words(cx).is_empty() || g.0.as_ref().is_none_or(|f| !self.closed.contains(f))).collect();
        let heights: Vec<usize> = groups.iter().zip(&open).map(|(g, open)| if *open { g.1.len() } else { 0 }).collect();
        model::columns(&heights, n).into_iter().map(|c| c.into_iter().map(|i| (groups[i].clone(), open[i])).collect()).collect()
    }

    /// Where the light goes: under the column of the highlighted project.
    fn light(&self, width: f32, cx: &App) -> (f32, f32) {
        if self.recent.is_empty() {
            return (0.5, 0.3);
        }
        let columns = self.layout(width, cx);
        let at = columns.iter().position(|c| c.iter().any(|(g, _)| g.1.iter().any(|r| Some(&r.path) == self.selected.as_ref()))).unwrap_or(0);
        ((at as f32 + 0.5) / columns.len() as f32, 0.82)
    }

    fn step(&mut self, dx: isize, dy: isize, width: f32, cx: &mut Context<Self>) {
        let columns = self.layout(width, cx);
        let shown: Vec<Vec<String>> = columns.iter().map(|c| c.iter().filter(|g| g.1).flat_map(|g| g.0.1.iter().map(|r| r.path.clone())).collect()).collect();
        let words = self.words(cx);
        let found: Option<Vec<String>> = (!words.is_empty()).then(|| {
            model::groups(&self.recent).into_iter().flat_map(|g| g.1).filter(|r| self.score(r, &words) > 0).map(|r| r.path).collect()
        });
        let next = model::step(&shown, self.selected.as_deref(), dx, dy, found.as_deref());
        if next.is_some() {
            self.select(next, cx);
        }
    }

    /// Off the list right away; written back if the store refuses.
    fn forget(&mut self, path: &str, cx: &mut Context<Self>) {
        if self.shell.store.forget_recent(path).is_err() {
            return;
        }
        self.recent.retain(|r| r.path != path);
        self.picked.remove(path);
        if self.first.as_deref() == Some(path) {
            self.first = self.recent.first().map(|r| r.path.clone());
        }
        if self.selected.as_deref() == Some(path) {
            self.select(self.first.clone(), cx);
        }
        cx.notify();
    }

    fn file(&mut self, paths: Vec<String>, folder: Option<String>, cx: &mut Context<Self>) {
        let folder = folder.map(|f| f.trim().to_string()).filter(|f| !f.is_empty());
        if self.shell.store.set_recent_folder(&paths, folder.clone()).is_ok() {
            for r in self.recent.iter_mut().filter(|r| paths.contains(&r.path)) {
                r.folder = folder.clone();
            }
            cx.notify();
        }
    }

    /// A row dropped on a column: the whole selection follows one of its rows.
    fn drop_on(&mut self, dragged: &str, folder: Option<String>, cx: &mut Context<Self>) {
        let paths = if self.picked.contains(dragged) { std::mem::take(&mut self.picked).into_iter().collect() } else { vec![dragged.to_string()] };
        self.file(paths, folder, cx);
    }

    fn toggle_pick(&mut self, path: &str, cx: &mut Context<Self>) {
        if !self.picked.remove(path) {
            self.picked.insert(path.to_string());
        }
        cx.notify();
    }

    fn toggle_folder(&mut self, folder: String, cx: &mut Context<Self>) {
        if let Some(i) = self.closed.iter().position(|c| *c == folder) {
            self.closed.remove(i);
        } else {
            self.closed.push(folder);
        }
        self.save();
        cx.notify();
    }

    /// A click on a row: opens; Ctrl picks, Shift opens in a new window. While projects are picked, a click picks and
    /// Shift picks a range.
    fn click(&mut self, path: &str, e: &ClickEvent, width: f32, window: &mut Window, cx: &mut Context<Self>) {
        let keys = e.modifiers();
        if keys.secondary(cx) {
            self.select(Some(path.to_string()), cx);
            return self.toggle_pick(path, cx);
        }
        if !self.picked.is_empty() {
            if keys.shift {
                let all: Vec<String> = self.layout(width, cx).into_iter().flatten().filter(|g| g.1).flat_map(|g| g.0.1).map(|r| r.path).collect();
                let at = |p: &str| all.iter().position(|x| x == p);
                if let (Some(a), Some(b)) = (self.selected.as_deref().and_then(at), at(path)) {
                    self.picked.extend(all[a.min(b)..=a.max(b)].iter().cloned());
                    return cx.notify();
                }
            }
            return self.toggle_pick(path, cx);
        }
        self.select(Some(path.to_string()), cx);
        self.open(PathBuf::from(path), keys.shift, Then::Nothing, window, cx);
    }

    /// Takes the picked projects off the list, once confirmed (their folders on disk stay).
    fn forget_picked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths: Vec<String> = self.picked.iter().cloned().collect();
        if let [one] = paths.as_slice() {
            return self.forget(&one.clone(), cx);
        }
        let title = tr!("rs.app.home.remove_many_title", count = paths.len()).to_string();
        let asked = dialog::confirm(dialog::Confirm { title, body: Some(tr!("rs.app.home.remove_many_body").into()), confirm_label: tr!("home.remove_from_recent_projects").into(), ..Default::default() }, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            if asked.await == Ok(dialog::Answer::Yes) {
                this.update(cx, |this, cx| {
                    for p in &paths {
                        this.forget(p, cx);
                    }
                })
                .ok();
            }
        })
        .detach();
    }

    fn folders(&self) -> Vec<String> {
        model::groups(&self.recent).into_iter().filter_map(|g| g.0).collect()
    }

    /// Opens `path` in this window, or a new one with `fresh`.
    fn open(&mut self, path: PathBuf, fresh: bool, then: Then, window: &mut Window, cx: &mut Context<Self>) {
        let closing = (!fresh).then(|| window.window_handle());
        // A remote project: its host is connected first (its questions come as cards).
        if remote(&path.display().to_string()) {
            return crate::home_dialogs::connect_remote(self.shell.clone(), path.display().to_string(), closing, window, cx);
        }
        if !path.is_dir() {
            drop(dialog::confirm(
                dialog::Confirm {
                    title: tr!("home.cannot_open_the_project").into(),
                    body: Some(tr!("rs.app.projects.the_folder_no_longer_exists").into()),
                    confirm_label: tr!("home.close").into(),
                    primary: true,
                    ..Default::default()
                },
                window,
                cx,
            ));
            return;
        }
        open_and(self.shell.clone(), path, closing, then, cx);
    }

    fn open_folder(&mut self, fresh: bool, window: &mut Window, cx: &mut Context<Self>) {
        windows::pick_and_open(self.shell.clone(), (!fresh).then(|| window.window_handle()), cx);
    }

    fn clone_repository(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        let home = cx.entity().downgrade();
        crate::home_dialogs::CloneDialog::open(self.shell.clone(), url, move |path, window, cx| drop(home.update(cx, |h, cx| h.open(path, false, Then::Nothing, window, cx))), window, cx)
    }

    fn connect_ssh(&mut self, host: &str, window: &mut Window, cx: &mut Context<Self>) {
        let home = cx.entity().downgrade();
        crate::home_dialogs::SshDialog::open(self.shell.clone(), host, move |uri, window, cx| drop(home.update(cx, |h, cx| h.open(PathBuf::from(uri), false, Then::Nothing, window, cx))), window, cx)
    }

    fn settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        drop(crate::settings::SettingsDialog::open(self.shell.clone(), crate::settings::Tab::General, None, window, cx));
    }

    /// « Add all my repositories »: every Git repository directly under a parent folder.
    fn add_repositories(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: None });
        let shell = self.shell.clone();
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(parent) = paths.into_iter().next() else { return };
            let added = cx
                .background_spawn(async move {
                    let found: Vec<RecentProject> = std::fs::read_dir(parent)
                        .into_iter()
                        .flatten()
                        .flatten()
                        .map(|e| e.path())
                        .filter(|p| p.join(".git").exists())
                        .map(|p| RecentProject { name: p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), path: p.display().to_string(), opened_at: 0, folder: None })
                        .collect();
                    shell.store.add_recent(found).map(|()| shell.store.load_recent())
                })
                .await;
            this.update(cx, |this, cx| match added {
                Ok(recent) => {
                    this.recent = recent;
                    this.first = this.recent.first().map(|r| r.path.clone());
                    this.select(this.first.clone(), cx);
                    this.read_projects(cx);
                    this.read_git(cx);
                    cx.notify();
                }
                Err(e) => tracing::warn!("recent.json : {e}"),
            })
            .ok();
        })
        .detach();
    }

    /// What Enter does, or Ctrl+Enter with `fresh`: what the top panel's buttons say.
    fn enter(&mut self, fresh: bool, window: &mut Window, cx: &mut Context<Self>) {
        match model::typed(&self.field.read(cx).value()) {
            Typed::Clone { url, .. } => self.clone_repository(&url, window, cx),
            Typed::Ssh(host) => self.connect_ssh(&host, window, cx),
            Typed::Path(path) => self.open(expand(&path), fresh, Then::Nothing, window, cx),
            Typed::Words(words) => match self.selected.clone().filter(|p| self.recent.iter().any(|r| &r.path == p && self.score(r, &words) > 0)) {
                Some(path) => self.open(PathBuf::from(path), fresh, Then::Nothing, window, cx),
                None if !words.is_empty() => self.open_folder(fresh, window, cx),
                None => {}
            },
        }
    }

    /// Before the field takes them. `true`: the key was the home's.
    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if crate::ui::modal::top(window, cx).is_some() || menu::is_open(window, cx) {
            return false;
        }
        let width = f32::from(window.viewport_size().width);
        let empty = self.field.read(cx).value().is_empty();
        let keys = e.keystroke.modifiers;
        match e.keystroke.key.as_str() {
            "up" if !keys.modified() => self.step(0, -1, width, cx),
            "down" if !keys.modified() => self.step(0, 1, width, cx),
            "left" if empty && !keys.modified() => self.step(-1, 0, width, cx),
            "right" if empty && !keys.modified() => self.step(1, 0, width, cx),
            "enter" => self.enter(keys.secondary(cx) || keys.shift, window, cx),
            "escape" if !self.picked.is_empty() => {
                self.picked.clear();
                cx.notify();
            }
            "escape" if !empty => self.clear_field(window, cx),
            "delete" if empty && !self.picked.is_empty() => self.forget_picked(window, cx),
            "delete" if empty => {
                if let Some(p) = self.selected.clone() {
                    self.forget(&p, cx);
                }
            }
            _ => return false,
        }
        true
    }

    /// Asks a folder's name, then files `paths` in it.
    fn ask_folder(&self, prompt: Prompt, paths: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let answer = dialog::prompt(prompt, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Some(name)) = answer.await {
                this.update(cx, |this, cx| {
                    this.picked.clear();
                    this.file(paths, Some(name), cx)
                })
                .ok();
            }
        })
        .detach();
    }

    fn ask_new_folder(&self, paths: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let prompt = Prompt { title: tr!("home.new_folder_title").into(), label: Some(tr!("home.folder_name").into()), confirm_label: tr!("home.create").into(), ..Default::default() };
        self.ask_folder(prompt, paths, window, cx);
    }

    fn project_menu(&self, r: &RecentProject, cx: &mut Context<Self>) -> Vec<Entry> {
        let this = cx.weak_entity();
        let path = r.path.clone();
        // One entry running `run` on the home.
        macro_rules! item {
            ($label:expr, $icon:expr, |$h:ident, $path:ident, $window:ident, $cx:ident| $run:expr) => {{
                let (this, path) = (this.clone(), path.clone());
                Entry::item($label, move |$window, $cx| {
                    this.update($cx, |$h, $cx| {
                        let $path = path.clone();
                        $run
                    })
                    .ok();
                })
                .icon($icon)
            }};
        }
        let mut items = vec![item!(tr!("rs.app.home.open_new_window"), IconName::ExternalLink, |h, path, window, cx| h.open(PathBuf::from(path), true, Then::Nothing, window, cx))];
        if !remote(&path) {
            items.push(item!(tr!("rs.app.home.terminal_here"), IconName::SquareTerminal, |h, path, window, cx| h.open(PathBuf::from(path), false, Then::Terminal, window, cx)));
            items.push(item!(tr!("rs.app.home.show_in_explorer"), IconName::FolderOpen, |_h, path, _window, cx| cx.reveal_path(Path::new(&path))));
        }
        items.push(item!(tr!("rs.app.home.select"), IconName::Check, |h, path, _window, cx| h.toggle_pick(&path, cx)));
        let mut into: Vec<Entry> = self
            .folders()
            .into_iter()
            .filter(|f| Some(f) != r.folder.as_ref())
            .map(|f| {
                let folder = f.clone();
                item!(f, IconName::Folder, |h, path, _window, cx| h.file(vec![path], Some(folder.clone()), cx))
            })
            .collect();
        into.push(item!(tr!("home.new_folder"), IconName::FolderPlus, |h, path, window, cx| h.ask_new_folder(vec![path], window, cx)));
        items.push(Entry::submenu(tr!("home.move_to_folder"), Some(IconName::FolderInput), into));
        if r.folder.is_some() {
            items.push(item!(tr!("home.remove_from_folder"), IconName::FolderMinus, |h, path, _window, cx| h.file(vec![path], None, cx)));
        }
        items.push(item!(tr!("home.remove_from_recent_projects"), IconName::X, |h, path, _window, cx| h.forget(&path, cx)).shortcut(tr!("keys.delete")).danger());
        items
    }

    fn folder_menu(&self, folder: &str, cx: &mut Context<Self>) -> Vec<Entry> {
        let paths: Vec<String> = self.recent.iter().filter(|r| r.folder.as_deref() == Some(folder)).map(|r| r.path.clone()).collect();
        let this = cx.weak_entity();
        let (t, p, f) = (this.clone(), paths.clone(), folder.to_string());
        vec![
            Entry::item(tr!("home.rename_folder"), move |window, cx| {
                let prompt = Prompt { title: tr!("home.rename_folder").into(), label: Some(tr!("home.folder_name").into()), initial: f.clone(), confirm_label: tr!("home.rename").into(), ..Default::default() };
                t.update(cx, |h, cx| h.ask_folder(prompt, p.clone(), window, cx)).ok();
            })
            .icon(IconName::Pencil),
            Entry::item(tr!("home.ungroup"), move |_, cx| {
                this.update(cx, |h, cx| h.file(paths.clone(), None, cx)).ok();
            })
            .icon(IconName::FolderMinus),
        ]
    }
}

/// `~` as the home folder.
fn expand(path: &str) -> PathBuf {
    match path.strip_prefix('~').zip(std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })) {
        Some((rest, home)) => PathBuf::from(home).join(rest.trim_start_matches(['/', '\\'])),
        None => PathBuf::from(path),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn initials_take_two_words_or_two_letters() {
        assert_eq!(super::initials("AbsintheIDE"), "AB");
        assert_eq!(super::initials("my-app"), "MA");
    }
}
