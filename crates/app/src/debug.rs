//! Debugging in the window (`ui/src/debug/*`, conception §9): the project's view of the core's sessions (they outlive
//! the windows), the editors' gutter (breakpoints, the line where the program stopped), « Débogage » (call stack and
//! variables) and « Console de débogage ».
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use absinthe_core::events::CoreEvent;
use absinthe_core::ids::WorkspaceId;
use absinthe_dap::SessionInfo;
use absinthe_i18n::tr;
use gpui_kit::assets::IconName;
use gpui_kit::component::dock::{BasePanel, Panel, PanelEvent};
use gpui_kit::component::input::{Input, InputEvent, InputState, LineDecoration, LineDecorationProvider};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::{json, Value};

use crate::shell::{project_path, DebugStart, LaunchState, Project};
use crate::style;
use crate::ui::dialog::{self, Answer, Confirm};
use crate::ui::{icon, Side, Tipped as _};
use crate::ui::menu::{self, Entry};

/// A DAP stack frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub id: i64,
    pub name: String,
    /// 1-based.
    pub line: u32,
    pub path: Option<PathBuf>,
    pub source_name: Option<String>,
    pub hint: Option<String>,
}

impl Frame {
    fn of(v: &Value, root: &Path) -> Self {
        Frame {
            id: v["id"].as_i64().unwrap_or_default(),
            name: v["name"].as_str().unwrap_or_default().to_string(),
            line: v["line"].as_u64().unwrap_or(1) as u32,
            path: v["source"]["path"].as_str().map(|p| project_path(root, p)),
            source_name: v["source"]["name"].as_str().map(str::to_string),
            hint: v["presentationHint"].as_str().map(str::to_string),
        }
    }

    /// One line of « Copier la pile »: `name (file:line)`.
    fn text(&self, root: &Path) -> String {
        match (&self.path, &self.source_name) {
            (Some(p), _) => format!("{} ({}:{})", self.name, relative(p, root), self.line),
            (None, Some(n)) => format!("{} ({n})", self.name),
            _ => self.name.clone(),
        }
    }
}

fn relative(path: &Path, root: &Path) -> String {
    path.strip_prefix(root).map_or_else(|_| path.display().to_string(), |r| r.to_string_lossy().replace('\\', "/"))
}

/// Windows paths are case-insensitive and adapters write them their own way (`d:\…`, `D:/…`).
pub fn same_path(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| p.to_string_lossy().replace('/', "\\").to_lowercase();
    if cfg!(windows) { norm(a) == norm(b) } else { a == b }
}

/// How the gutter draws a breakpoint: no session has it yet, the adapter took it, or not.
#[derive(Clone, Copy, PartialEq)]
pub enum Verified {
    Idle,
    Yes,
    No,
}

/// What the workbench does for the view: open a frame's file at its line (`window`: the one that started the session).
pub enum DebugEvent {
    Reveal { path: PathBuf, line: u32, window: Option<AnyWindowHandle> },
    /// A session this window started ended with an error.
    Failed { error: String, window: Option<AnyWindowHandle> },
}

/// The project's debugging as its windows show it (`session.ts`): mirrored from the core, which owns the sessions.
pub struct DebugView {
    project: Project,
    pub launch: LaunchState,
    /// The toolbar's configuration.
    pub chosen: Option<String>,
    /// The project's running sessions, oldest first (a js-debug program is the child of its launcher).
    pub sessions: Vec<SessionInfo>,
    /// The stopped session the panels show.
    pub active: Option<u64>,
    thread: Option<i64>,
    pub frames: Vec<Frame>,
    pub frame: Option<Frame>,
    /// Where the editors highlight the current line (1-based).
    pub location: Option<(PathBuf, u32)>,
    /// (category, text), the last 256 KiB.
    pub console: Vec<(String, String)>,
    /// A start under way (F5 twice starts one session).
    starting: bool,
    /// Which window started each session: it opens their files when they stop.
    started: HashMap<u64, AnyWindowHandle>,
    _events: Task<()>,
}

impl EventEmitter<DebugEvent> for DebugView {}

#[derive(Default)]
struct Views(HashMap<WorkspaceId, Entity<DebugView>>);

impl Global for Views {}

const CONSOLE_CAP: usize = 256 * 1024;

impl DebugView {
    /// The project's view, made by its first window.
    pub fn of(project: &Project, cx: &mut App) -> Entity<DebugView> {
        if let Some(v) = cx.default_global::<Views>().0.get(&project.workspace) {
            return v.clone();
        }
        let view = cx.new(|cx| DebugView::new(project.clone(), cx));
        cx.global_mut::<Views>().0.insert(project.workspace, view.clone());
        view
    }

    fn new(project: Project, cx: &mut Context<Self>) -> Self {
        let mut events = project.debug_events();
        let following = cx.spawn(async move |this, cx| {
            use futures::StreamExt as _;
            while let Some(ev) = events.next().await {
                if this.update(cx, |v, cx| v.on_event(ev, cx)).is_err() {
                    break;
                }
            }
        });
        let sessions = project.debug_sessions();
        let console = sessions.iter().filter(|s| !s.output.is_empty()).map(|s| ("stdout".to_string(), s.output.clone())).collect();
        let mut this = Self { project, launch: LaunchState::default(), chosen: None, sessions, active: None, thread: None, frames: Vec::new(), frame: None, location: None, console, starting: false, started: HashMap::new(), _events: following };
        // A session stopped before this window opened: shown where it is, without opening files.
        if let Some(s) = this.sessions.iter().rev().find(|s| s.stopped.is_some()).cloned() {
            this.active = Some(s.id);
            this.load_stack(s.id, s.stopped.clone(), false, cx);
        }
        this.refresh(cx);
        this
    }

    /// Reads `.absinthe/launch.toml` again; the chosen configuration stays if it is still there.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let reading = self.project.launch_state();
        cx.spawn(async move |this, cx| {
            let state = reading.await;
            this.update(cx, |v, cx| {
                if !v.chosen.as_ref().is_some_and(|c| state.configurations.iter().any(|x| &x.name == c)) {
                    v.chosen = state.configurations.first().map(|c| c.name.clone());
                }
                v.launch = state;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn on_event(&mut self, ev: CoreEvent, cx: &mut Context<Self>) {
        let ws = self.project.workspace;
        match ev {
            CoreEvent::DebugStarted { workspace, session, parent, name } if workspace == ws => {
                // A child (js-debug's program) belongs to the window of its launcher.
                if let Some(w) = parent.and_then(|p| self.started.get(&p).copied()) {
                    self.started.insert(session, w);
                }
                self.sessions.push(SessionInfo { id: session, parent, workspace, name, stopped: None, output: String::new(), breakpoints: Default::default() });
            }
            CoreEvent::DebugStopped { workspace, session, body } if workspace == ws => {
                if let Some(s) = self.sessions.iter_mut().find(|s| s.id == session) {
                    s.stopped = Some(body.clone());
                }
                self.active = Some(session);
                self.frames.clear();
                self.frame = None;
                self.load_stack(session, Some(body), true, cx);
            }
            CoreEvent::DebugContinued { workspace, session, .. } if workspace == ws => {
                if let Some(s) = self.sessions.iter_mut().find(|s| s.id == session) {
                    s.stopped = None;
                }
                if self.active == Some(session) {
                    self.clear_stop();
                }
            }
            CoreEvent::DebugOutput { workspace, items, .. } if workspace == ws => {
                self.push_console(items.iter().map(|o| (o["category"].as_str().unwrap_or("stdout").to_string(), o["output"].as_str().unwrap_or_default().to_string())));
            }
            CoreEvent::DebugVerified { workspace, session, path, breakpoints } if workspace == ws => {
                if let Some(s) = self.sessions.iter_mut().find(|s| s.id == session) {
                    s.breakpoints.insert(PathBuf::from(path), breakpoints.as_array().cloned().unwrap_or_default());
                }
            }
            CoreEvent::DebugBreakpoints { workspace, .. } if workspace == ws => {}
            CoreEvent::DebugTerminated { workspace, session, error } if workspace == ws => {
                self.sessions.retain(|s| s.id != session);
                if self.active == Some(session) {
                    self.clear_stop();
                }
                if let Some(error) = error {
                    self.push_console([("stderr".to_string(), format!("{error}\n"))]);
                    cx.emit(DebugEvent::Failed { error, window: self.started.get(&session).copied() });
                }
                self.started.remove(&session);
            }
            _ => return,
        }
        cx.notify();
    }

    fn clear_stop(&mut self) {
        self.active = None;
        self.thread = None;
        self.frames.clear();
        self.frame = None;
        self.location = None;
    }

    fn push_console(&mut self, items: impl IntoIterator<Item = (String, String)>) {
        self.console.extend(items);
        let mut size: usize = self.console.iter().map(|(_, o)| o.len()).sum();
        while size > CONSOLE_CAP && self.console.len() > 1 {
            size -= self.console.remove(0).1.len();
        }
    }

    /// The stopped thread's frames; the first one with a file is shown (Node's internals sit above the user's code).
    fn load_stack(&mut self, session: u64, body: Option<Value>, reveal: bool, cx: &mut Context<Self>) {
        let (project, root) = (self.project.clone(), self.project.root.clone());
        let thread = body.as_ref().and_then(|b| b["threadId"].as_i64());
        cx.spawn(async move |this, cx| {
            let thread = match thread {
                Some(t) => Some(t),
                None => project.debug_request(session, "threads", json!({})).await.ok().and_then(|r| r["threads"][0]["id"].as_i64()),
            };
            let Some(thread) = thread else { return };
            let frames = project.debug_request(session, "stackTrace", json!({ "threadId": thread, "startFrame": 0, "levels": 100 })).await;
            this.update(cx, |v, cx| {
                if v.active != Some(session) {
                    return;
                }
                match frames {
                    Ok(r) => {
                        v.thread = Some(thread);
                        v.frames = r["stackFrames"].as_array().into_iter().flatten().map(|f| Frame::of(f, &root)).collect();
                        let top = v.frames.iter().find(|f| f.path.is_some() && f.hint.as_deref() != Some("label")).or(v.frames.first()).cloned();
                        if let Some(top) = top {
                            v.select_frame(top, reveal, cx);
                        }
                    }
                    Err(e) => v.push_console([("stderr".to_string(), format!("{e}\n"))]),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Shows `frame`: the editors highlight its line, its variables are read. `reveal`: its file opens.
    pub fn select_frame(&mut self, frame: Frame, reveal: bool, cx: &mut Context<Self>) {
        self.location = frame.path.clone().map(|p| (p, frame.line));
        if reveal && let Some(path) = frame.path.clone() {
            let window = self.active.map(|s| self.root_of(s)).and_then(|r| self.started.get(&r).copied());
            cx.emit(DebugEvent::Reveal { path, line: frame.line, window });
        }
        self.frame = Some(frame);
        cx.notify();
    }

    /// A session's root (what « Arrêter » stops: its children go with it).
    fn root_of(&self, id: u64) -> u64 {
        let mut id = id;
        while let Some(parent) = self.sessions.iter().find(|s| s.id == id).and_then(|s| s.parent).filter(|p| self.sessions.iter().any(|s| s.id == *p)) {
            id = parent;
        }
        id
    }

    /// The session the toolbar drives: the stopped one, else the newest.
    pub fn current(&self) -> Option<&SessionInfo> {
        self.sessions.iter().find(|s| Some(s.id) == self.active).or(self.sessions.last())
    }

    pub fn stopped(&self) -> bool {
        self.active.is_some()
    }

    /// How the gutter shows the breakpoint at `line` of `path`, and the adapter's message about it.
    pub fn verification(&self, path: &Path, line: u32) -> (Verified, Option<String>) {
        let lists: Vec<&Vec<Value>> = self.sessions.iter().flat_map(|s| s.breakpoints.iter().filter(|(p, _)| same_path(p, path)).map(|(_, l)| l)).collect();
        if lists.is_empty() {
            return (Verified::Idle, None);
        }
        // The core tags each answer with the line it was asked for (the adapter may move it, or omit `line`).
        let mine: Vec<&Value> = lists.into_iter().flatten().filter(|b| b["requested"].as_u64().or(b["line"].as_u64()) == Some(line as u64)).collect();
        if let Some(taken) = mine.iter().find(|b| b["verified"] == true) {
            let moved = taken["line"].as_u64().filter(|l| *l != line as u64).map(|l| tr!("session.moved_to_line", line = l).to_string());
            return (Verified::Yes, moved);
        }
        (Verified::No, mine.iter().find_map(|b| b["message"].as_str().map(str::to_string)))
    }

    /// Starts configuration `name` (`no_debug`: « Lancer »); the console starts afresh. A configuration not allowed yet
    /// in this project shows what it runs first (`start` of DebugToolbar.tsx).
    pub fn start(this: &Entity<Self>, name: String, no_debug: bool, window: &mut Window, cx: &mut App) {
        if this.read(cx).starting {
            return;
        }
        let project = this.read(cx).project.clone();
        this.update(cx, |v, _| {
            v.starting = true;
            v.chosen = Some(name.clone());
        });
        let (view, handle) = (this.downgrade(), window.window_handle());
        window
            .spawn(cx, async move |cx| {
                let mut started = project.debug_start(name.clone(), no_debug).await;
                if let Ok(DebugStart::Approve { hash, command }) = &started {
                    let asked = cx.update(|window, cx| {
                        let c = Confirm {
                            title: tr!("debugToolbar.allow_to_run", name = name.as_str()).into(),
                            body: Some(tr!("debugToolbar.this_configuration_of_absinthe_launch").into()),
                            code: Some(command.clone()),
                            note: Some(tr!("debugToolbar.it_will_be_asked_again").into()),
                            confirm_label: if no_debug { tr!("debugToolbar.allow_and_run") } else { tr!("debugToolbar.allow_and_debug") }.into(),
                            primary: true,
                            ..Default::default()
                        };
                        dialog::confirm(c, window, cx)
                    });
                    let hash = hash.clone();
                    let yes = match asked {
                        Ok(asked) => asked.await == Ok(Answer::Yes),
                        Err(_) => false,
                    };
                    started = match yes {
                        true => match project.debug_approve(&hash) {
                            Ok(()) => project.debug_start(name.clone(), no_debug).await,
                            Err(e) => Err(e),
                        },
                        false => Err(String::new()),
                    };
                }
                cx.update(|window, cx| {
                    view.update(cx, |v, cx| {
                        v.starting = false;
                        match started {
                            Ok(DebugStart::Started(session)) => {
                                v.console.clear();
                                v.started.insert(session, handle);
                            }
                            Ok(DebugStart::Approve { .. }) => {}
                            Err(e) if e.is_empty() => {}
                            Err(e) => dialog::fail(e, window, cx),
                        }
                        cx.notify();
                    })
                    .ok();
                })
                .ok();
            })
            .detach();
    }

    /// « Pause » (`F6`): the running program stops where it is (the first thread for adapters that want one).
    pub fn pause(&self) {
        let Some(s) = self.current().map(|s| s.id).filter(|_| self.active.is_none()) else { return };
        let project = self.project.clone();
        let asking = async move {
            let threads = project.debug_request(s, "threads", json!({})).await?;
            project.debug_request(s, "pause", json!({ "threadId": threads["threads"][0]["id"].as_i64().unwrap_or(0) })).await
        };
        // Runs on the runtime at once; the answer is not awaited.
        drop(self.project.shell().spawn(asking));
    }

    /// « Continuer », « Pas à pas »…: the stopped session's thread.
    pub fn step(&self, command: &str) {
        let (Some(s), Some(thread)) = (self.active, self.thread) else { return };
        drop(self.project.shell().spawn(self.project.debug_request(s, command, json!({ "threadId": thread }))));
    }

    /// « Arrêter »: the current session and the sessions around it (js-debug's launcher and program).
    pub fn stop_current(&self) {
        if let Some(s) = self.current() {
            self.project.debug_stop(self.root_of(s.id));
        }
    }

    /// The console's line: evaluated in the chosen frame (or globally while running).
    pub fn evaluate(&mut self, expression: String, cx: &mut Context<Self>) {
        let Some(s) = self.active.or(self.current().map(|s| s.id)) else { return };
        self.push_console([("input".to_string(), format!("› {expression}\n"))]);
        let mut args = json!({ "expression": expression, "context": "repl" });
        if let Some(f) = &self.frame {
            args["frameId"] = f.id.into();
        }
        let asking = self.project.debug_request(s, "evaluate", args);
        cx.spawn(async move |this, cx| {
            let answer = asking.await;
            this.update(cx, |v, cx| {
                v.push_console([match answer {
                    Ok(r) => ("result".to_string(), format!("{}\n", r["result"].as_str().unwrap_or_default())),
                    Err(e) => ("stderr".to_string(), format!("{e}\n")),
                }]);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }
}

/// The editor's gutter (`Breakpoints.ts`): the file's breakpoints (filled, hollow when no session took it, a diamond
/// with a condition) and the arrow of the line where the program stopped, over a tinted row.
pub struct Marks {
    pub view: WeakEntity<DebugView>,
    pub path: PathBuf,
}

impl LineDecorationProvider for Marks {
    fn line_decorations(&self, rows: std::ops::Range<usize>, cx: &App) -> Vec<LineDecoration> {
        let Some(view) = self.view.upgrade() else { return Vec::new() };
        let v = view.read(cx);
        let (theme, t) = (cx.theme(), style::tokens(cx));
        let mut out: Vec<LineDecoration> = v
            .project
            .breakpoints_of(&self.path)
            .into_iter()
            .filter(|b| b.line >= 1 && rows.contains(&(b.line as usize - 1)))
            .map(|b| {
                let (state, _) = v.verification(&self.path, b.line);
                let (svg, color) = match (state, b.condition.is_some()) {
                    (Verified::No, _) => ("brand/breakpoint-unverified.svg", theme.muted_foreground),
                    (_, true) => ("brand/breakpoint-condition.svg", theme.danger),
                    _ => ("brand/breakpoint.svg", theme.danger),
                };
                LineDecoration::new(b.line as usize - 1).with_gutter_icon(svg, color)
            })
            .collect();
        if let Some((path, line)) = &v.location
            && same_path(path, &self.path)
            && *line >= 1
            && rows.contains(&(*line as usize - 1))
        {
            out.push(LineDecoration::new(*line as usize - 1).with_background(t.accent_2.opacity(0.14)).with_gutter_icon("brand/debug-here.svg", t.accent_2));
        }
        out
    }

    fn has_gutter_icons(&self) -> bool {
        true
    }
}

const HEADING_H: f32 = 36.;

/// The 36 px uppercase heading of « Débogage » (`heading` of DebugConsole.tsx).
fn heading(cx: &App) -> Div {
    h_flex().h(px(HEADING_H)).flex_shrink_0().items_center().px(px(14.)).text_size(px(11.)).font_weight(FontWeight::MEDIUM).text_color(cx.theme().muted_foreground)
}

fn copy(text: String, cx: &mut App) {
    cx.write_to_clipboard(ClipboardItem::new_string(text));
}

/// A DAP `Variable` (a scope is one too, without a value), and its children once opened.
#[derive(Clone)]
struct Var {
    name: String,
    value: String,
    kind: Option<String>,
    reference: i64,
    expression: Option<String>,
    scope: bool,
    open: bool,
    /// `None` while they are read.
    children: Option<Vec<Var>>,
}

impl Var {
    fn of(v: &Value, scope: bool) -> Self {
        Var {
            name: v["name"].as_str().unwrap_or_default().to_string(),
            value: v["value"].as_str().unwrap_or_default().to_string(),
            kind: v["type"].as_str().map(str::to_string),
            reference: v["variablesReference"].as_i64().unwrap_or(0),
            expression: v["evaluateName"].as_str().map(str::to_string),
            scope,
            open: false,
            children: None,
        }
    }
}

/// « Débogage » (side panel, next to the explorer): the call stack above the variables, as the stopped session shows them.
pub struct DebugPanel {
    view: Entity<DebugView>,
    /// The chosen frame's scopes (Locals open), for (session, frame).
    scopes: Vec<Var>,
    read_for: Option<(u64, i64)>,
    focus: FocusHandle,
    pub shown: bool,
    _view: Subscription,
}

impl DebugPanel {
    pub fn new(view: Entity<DebugView>, cx: &mut Context<Self>) -> Self {
        let watching = cx.observe(&view, |this, _, cx| {
            this.read_scopes(cx);
            cx.notify();
        });
        let mut this = Self { view, scopes: Vec::new(), read_for: None, focus: cx.focus_handle(), shown: false, _view: watching };
        this.read_scopes(cx);
        this
    }

    fn read_scopes(&mut self, cx: &mut Context<Self>) {
        let v = self.view.read(cx);
        let now = v.active.zip(v.frame.as_ref().map(|f| f.id));
        if now == self.read_for {
            return;
        }
        self.read_for = now;
        self.scopes.clear();
        let Some((session, frame)) = now else { return };
        let asking = v.project.debug_request(session, "scopes", json!({ "frameId": frame }));
        cx.spawn(async move |this, cx| {
            let scopes = asking.await.ok().and_then(|r| r["scopes"].as_array().cloned()).unwrap_or_default();
            this.update(cx, |p, cx| {
                if p.read_for != Some((session, frame)) {
                    return;
                }
                p.scopes = scopes.iter().map(|s| Var::of(s, true)).collect();
                if let Some(first) = p.scopes.first_mut().filter(|_| scopes.first().is_some_and(|s| s["expensive"] != true)) {
                    first.open = true;
                    p.read_children(vec![0], cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn var_mut<'a>(vars: &'a mut [Var], at: &[usize]) -> Option<&'a mut Var> {
        let (first, rest) = at.split_first()?;
        let v = vars.get_mut(*first)?;
        if rest.is_empty() { Some(v) } else { Self::var_mut(v.children.as_mut()?, rest) }
    }

    /// The children of the variable at `at` (indexes down the tree), from the adapter.
    fn read_children(&mut self, at: Vec<usize>, cx: &mut Context<Self>) {
        let Some(session) = self.read_for.map(|(s, _)| s) else { return };
        let Some(reference) = Self::var_mut(&mut self.scopes, &at).map(|v| v.reference) else { return };
        let asking = self.view.read(cx).project.debug_request(session, "variables", json!({ "variablesReference": reference }));
        let frame = self.read_for;
        cx.spawn(async move |this, cx| {
            let children = match asking.await {
                Ok(r) => r["variables"].as_array().into_iter().flatten().map(|v| Var::of(v, false)).collect(),
                Err(e) => vec![Var { name: String::new(), value: e, kind: None, reference: 0, expression: None, scope: false, open: false, children: None }],
            };
            this.update(cx, |p, cx| {
                if p.read_for == frame && let Some(v) = Self::var_mut(&mut p.scopes, &at) {
                    v.children = Some(children);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn toggle(&mut self, at: Vec<usize>, cx: &mut Context<Self>) {
        let Some(v) = Self::var_mut(&mut self.scopes, &at) else { return };
        if v.reference == 0 {
            return;
        }
        v.open = !v.open;
        if v.open && v.children.is_none() {
            self.read_children(at, cx);
        }
        cx.notify();
    }

    fn rows(&self, vars: &[Var], at: Vec<usize>, depth: usize, out: &mut Vec<AnyElement>, cx: &mut Context<Self>) {
        let (theme, t) = (cx.theme().clone(), style::tokens(cx));
        for (i, v) in vars.iter().enumerate() {
            let mut here = at.clone();
            here.push(i);
            let toggling = here.clone();
            let (value, expression) = (v.value.clone(), v.expression.clone().unwrap_or_else(|| v.name.clone()));
            let row = h_flex()
                .id(SharedString::from(format!("var-{here:?}")))
                .h(px(28.))
                .w_full()
                .gap_1()
                .pl(px(8. + depth as f32 * 14.))
                .pr_2()
                .rounded(px(6.))
                .text_size(px(12.5))
                .whitespace_nowrap()
                .hover(|s| s.bg(theme.list_hover))
                .when_some(v.kind.clone().filter(|_| !v.scope), |s, k| s.tip(Side::Bottom, format!("{} : {k}", v.name), None::<&str>))
                .on_click(cx.listener(move |this, _, _, cx| this.toggle(toggling.clone(), cx)))
                .when(!v.scope, |s| {
                    s.on_mouse_down(MouseButton::Right, move |e, window, cx| {
                        let (value, expression) = (value.clone(), expression.clone());
                        let items = vec![
                            Entry::item(tr!("variablesPanel.copy_value"), move |_, cx| copy(value.clone(), cx)).icon(IconName::Copy),
                            Entry::item(tr!("variablesPanel.copy_expression"), move |_, cx| copy(expression.clone(), cx)).icon(IconName::Copy),
                        ];
                        menu::show(items, e.position, false, window, cx);
                    })
                })
                .child(icon(if v.open { IconName::ChevronDown } else { IconName::ChevronRight }, 14.).flex_shrink_0().text_color(theme.muted_foreground).when(v.reference == 0, |s| s.invisible()))
                .map(|s| {
                    if v.scope {
                        s.child(div().font_weight(FontWeight::MEDIUM).child(v.name.clone()))
                    } else {
                        s.child(div().flex_shrink_0().font_family("JetBrains Mono").text_size(px(12.)).text_color(t.syntax_keyword).child(v.name.clone()))
                            .when(!v.name.is_empty(), |s| s.child(div().flex_shrink_0().text_color(theme.muted_foreground).child(":")))
                            .child(div().min_w_0().truncate().font_family("JetBrains Mono").text_size(px(12.)).child(v.value.clone()))
                    }
                });
            out.push(row.into_any_element());
            if v.open {
                match &v.children {
                    Some(children) => self.rows(children, here, depth + 1, out, cx),
                    None => out.push(div().h(px(28.)).pl(px(30. + depth as f32 * 14.)).text_size(px(12.5)).line_height(px(28.)).text_color(theme.muted_foreground).child(tr!("variablesPanel.loading")).into_any_element()),
                }
            }
        }
    }
}

impl EventEmitter<PanelEvent> for DebugPanel {}

impl Focusable for DebugPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BasePanel for DebugPanel {
    fn panel_name(&self) -> &'static str {
        "debug"
    }

    fn set_active(&mut self, active: bool, _: &mut Window, cx: &mut Context<Self>) {
        self.shown = active;
        cx.notify();
    }
}

impl Panel for DebugPanel {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        h_flex().gap_2().child(icon(IconName::Play, 14.).flex_shrink_0()).child(tr!("rs.app.windows.debug"))
    }

    fn title_bar(&self, _: &App) -> bool {
        false
    }
}

impl Render for DebugPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let v = self.view.read(cx);
        let root = v.project.root.clone();
        let (stopped, has_session, chosen) = (v.stopped(), v.current().is_some(), v.frame.as_ref().map(|f| f.id));
        let frames = v.frames.clone();
        let sessions = !v.sessions.is_empty();
        let stack: String = frames.iter().map(|f| f.text(&root)).collect::<Vec<_>>().join("\n");
        let stack_menu = {
            let stack = stack.clone();
            move |e: &MouseDownEvent, window: &mut Window, cx: &mut App| {
                let stack = stack.clone();
                let empty = stack.is_empty();
                menu::show(vec![Entry::item(tr!("callStackPanel.copy_stack"), move |_, cx| copy(stack.clone(), cx)).icon(IconName::Copy).disabled(empty)], e.position, false, window, cx);
            }
        };
        let muted = |text: String| div().px_2().py_1().text_size(px(12.5)).text_color(theme.muted_foreground).child(text);
        let frame_rows = frames.iter().map(|f| {
            let is_chosen = chosen == Some(f.id);
            let file = f.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).or(f.source_name.clone());
            let (frame, line_text, stack) = (f.clone(), f.text(&root), stack.clone());
            let view = self.view.clone();
            h_flex()
                .id(SharedString::from(format!("frame-{}", f.id)))
                .h(px(28.))
                .w_full()
                .flex_shrink_0()
                .gap_2()
                .px_2()
                .rounded(px(6.))
                .text_size(px(12.5))
                .whitespace_nowrap()
                .map(|s| if is_chosen { s.bg(t.accent_muted) } else { s.hover(|s| s.bg(theme.list_hover)) })
                .when(f.hint.as_deref() == Some("subtle") || f.path.is_none(), |s| s.text_color(theme.muted_foreground))
                .when_some(f.path.as_ref(), |s, p| s.tip(Side::Right, format!("{}:{}", relative(p, &root), f.line), None::<&str>))
                .on_click(move |_, _, cx| view.update(cx, |v, cx| v.select_frame(frame.clone(), true, cx)))
                .on_mouse_down(MouseButton::Right, move |e, window, cx| {
                    let (line_text, stack) = (line_text.clone(), stack.clone());
                    let items = vec![
                        Entry::item(tr!("callStackPanel.copy_this_line"), move |_, cx| copy(line_text.clone(), cx)).icon(IconName::Copy),
                        Entry::item(tr!("callStackPanel.copy_stack"), move |_, cx| copy(stack.clone(), cx)).icon(IconName::Copy),
                    ];
                    menu::show(items, e.position, false, window, cx);
                })
                .child(div().min_w_0().truncate().font_family("JetBrains Mono").text_size(px(12.)).child(f.name.clone()))
                .children(file.map(|n| div().ml_auto().flex_shrink_0().text_size(px(11.5)).text_color(theme.muted_foreground).child(format!("{n}:{}", f.line))))
        });
        let mut vars = Vec::new();
        let scopes = self.scopes.clone();
        self.rows(&scopes, Vec::new(), 0, &mut vars, cx);
        v_flex()
            .size_full()
            .bg(theme.background)
            .track_focus(&self.focus)
            .child(
                heading(cx)
                    .child(div().flex_1().truncate().child(tr!("debugConsole.call_stack").to_uppercase()))
                    .when(has_session, |s| s.child(div().child(if stopped { tr!("debugConsole.stopped") } else { tr!("debugConsole.running") }))),
            )
            .child(
                v_flex()
                    .id("call-stack")
                    .max_h(relative_len(0.4))
                    .min_h(px(96.))
                    .overflow_y_scroll()
                    .px_2()
                    .pb_2()
                    .on_mouse_down(MouseButton::Right, stack_menu)
                    .when(frames.is_empty(), |s| s.child(muted(if sessions { tr!("callStackPanel.the_program_is_running").into() } else { tr!("callStackPanel.no_debug_session").into() })))
                    .children(frame_rows),
            )
            .child(heading(cx).border_t_1().border_color(theme.border).child("VARIABLES"))
            .child(
                v_flex()
                    .id("variables")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px_2()
                    .pb_2()
                    .when(self.read_for.is_none(), |s| s.child(muted(tr!("variablesPanel.variables_show_when_the_program").into())))
                    .children(vars),
            )
    }
}

fn relative_len(f: f32) -> DefiniteLength {
    gpui_kit::relative(f)
}

/// « Console de débogage » (bottom panel): what the program and the adapter print, and an expression line evaluated in
/// the chosen frame.
pub struct DebugConsole {
    view: Entity<DebugView>,
    line: Entity<InputState>,
    scroll: ScrollHandle,
    placeholder: String,
    focus: FocusHandle,
    _subs: Vec<Subscription>,
}

impl DebugConsole {
    pub fn new(view: Entity<DebugView>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let line = cx.new(|cx| InputState::new(window, cx));
        let scroll = ScrollHandle::new();
        let following = scroll.clone();
        let subs = vec![
            cx.observe(&view, move |_, _, cx| {
                // Follows the end, as long as it was there.
                let (offset, max) = (following.offset().y, following.max_offset().y);
                if -offset >= max - px(4.) {
                    following.scroll_to_bottom();
                }
                cx.notify();
            }),
            cx.subscribe_in(&line, window, |this, line, ev: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = ev {
                    let text = line.read(cx).value().trim().to_string();
                    if text.is_empty() {
                        return;
                    }
                    this.view.update(cx, |v, cx| v.evaluate(text, cx));
                    line.update(cx, |l, cx| l.set_value("", window, cx));
                }
            }),
        ];
        Self { view, line, scroll, placeholder: String::new(), focus: cx.focus_handle(), _subs: subs }
    }
}

impl EventEmitter<PanelEvent> for DebugConsole {}

impl Focusable for DebugConsole {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BasePanel for DebugConsole {
    fn panel_name(&self) -> &'static str {
        "debugConsole"
    }
}

impl Panel for DebugConsole {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        h_flex().gap_2().child(icon(IconName::SquareTerminal, 14.).flex_shrink_0()).child(tr!("rs.app.windows.debug_console"))
    }
}

impl Render for DebugConsole {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let (session, placeholder) = {
            let v = self.view.read(cx);
            let session = v.current().is_some();
            (session, if !session {
            tr!("debugConsole.no_debug_session").to_string()
        } else if let Some(f) = &v.frame {
            tr!("debugConsole.evaluate_in", name = f.name.as_str()).to_string()
        } else {
            tr!("debugConsole.evaluate_an_expression").to_string()
        })
        };
        if self.placeholder != placeholder {
            self.placeholder = placeholder.clone();
            self.line.update(cx, |l, cx| l.set_placeholder(placeholder, window, cx));
        }
        let v = self.view.read(cx);
        let color = |c: &str| match c {
            "stderr" => theme.danger,
            "console" | "input" => theme.muted_foreground,
            "result" => t.syntax_string,
            "important" => t.accent_2,
            _ => theme.foreground,
        };
        let text: String = v.console.iter().map(|(_, o)| o.as_str()).collect();
        let lines: Vec<AnyElement> = v
            .console
            .iter()
            .flat_map(|(c, o)| {
                let color = color(c);
                o.split_inclusive('\n').map(move |l| div().text_color(color).child(l.trim_end_matches(['\n', '\r']).to_string()).into_any_element())
            })
            .collect();
        let view = self.view.clone();
        v_flex()
            .size_full()
            .bg(theme.background)
            .track_focus(&self.focus)
            .child(
                div()
                    .id("debug-console")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .px_4()
                    .py(px(10.))
                    .font_family("JetBrains Mono")
                    .text_size(px(12.))
                    .line_height(px(19.))
                    .text_color(theme.foreground)
                    .on_mouse_down(MouseButton::Right, move |e, window, cx| {
                        let (all, empty) = (text.clone(), text.is_empty());
                        let view = view.clone();
                        // shortcut: the console's text is not selectable yet (`selectable` in Tauri): « Copier la sélection » shows, disabled.
                        let items = vec![
                            Entry::item(tr!("debugConsole.copy_selection"), |_, _| {}).icon(IconName::Copy).disabled(true),
                            Entry::item(tr!("debugConsole.copy_the_whole_console"), move |_, cx| copy(all.clone(), cx)).icon(IconName::Copy).disabled(empty),
                            Entry::item(tr!("debugConsole.clear_console"), move |_, cx| view.update(cx, |v, cx| {
                                v.console.clear();
                                cx.notify();
                            }))
                            .icon(IconName::Eraser)
                            .disabled(empty),
                        ];
                        menu::show(items, e.position, false, window, cx);
                    })
                    .when(lines.is_empty(), |s| s.child(div().text_color(theme.muted_foreground).child(tr!("debugConsole.nothing_yet_the_debugged_program"))))
                    .children(lines),
            )
            .child(
                h_flex()
                    .h(px(36.))
                    .flex_shrink_0()
                    .items_center()
                    .gap_2()
                    .border_t_1()
                    .border_color(theme.border)
                    .px_4()
                    .child(div().font_family("JetBrains Mono").text_size(px(12.)).text_color(theme.muted_foreground).child("›"))
                    .child(div().flex_1().min_w_0().when(!session, |s| s.opacity(0.6)).child(Input::new(&self.line).appearance(false).disabled(!session).font_family("JetBrains Mono").text_size(px(12.)))),
            )
    }
}

/// `F9` / a click in the gutter of `path`'s editor: its breakpoint at `line` (1-based) added or removed.
pub fn toggle(project: &Project, path: &Path, line: u32) {
    project.toggle_breakpoint(path, line);
}

/// The editors' gutter needs the view of their project: its marks for `path`.
pub fn marks(project: &Project, path: &Path, cx: &mut App) -> (Entity<DebugView>, Rc<Marks>) {
    let view = DebugView::of(project, cx);
    let marks = Rc::new(Marks { view: view.downgrade(), path: path.to_path_buf() });
    (view, marks)
}
