//! Databases in the window (conception phase 5 §3): the project's view of the saved connections and
//! their lazy tree, « Bases de données » (the explorer, left column), the SQL consoles (centre) and their dialogs.
mod connection;
mod console;
mod dialogs;
pub mod model;

use std::collections::{HashMap, HashSet};

use absinthe_core::ids::WorkspaceId;
use absinthe_db::detect::Suggestion;
use absinthe_db::driver::{Node, TableInfo};
use absinthe_db::profile::{Engine, Profile};
use absinthe_db::redis_kv::RedisValue;
use absinthe_i18n::tr;
use gpui_kit::assets::IconName;
use gpui_kit::component::dock::{BasePanel, Panel, PanelEvent};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

pub use connection::ConnectionDialog;
pub use console::{bind_keys, RunAll, SqlConsole};
use dialogs::{CreateTestDb, RedisConsole};
use model::{badges, expandable, is_table, node_key, target, TreeRow};

use crate::shell::db::DbList;
use crate::shell::Project;
use crate::style;
use crate::ui::dialog::{self, Answer, Confirm};
use crate::ui::menu::{self, Entry};
use crate::ui::{button, icon, icon_button, Side, Tipped as _, Variant};

fn copy(text: String, cx: &mut App) {
    cx.write_to_clipboard(ClipboardItem::new_string(text));
}

pub fn spinner(id: &'static str) -> impl IntoElement {
    icon(IconName::LoaderCircle, 14.).with_animation(id, Animation::new(std::time::Duration::from_secs(1)).repeat(), |i, d| i.transform(Transformation::rotate(percentage(d))))
}

/// A `<select>` of the dialogs: 36 px, 6 px radius, the raised surface, 13 px; its options in a menu.
fn select(id: impl Into<ElementId>, label: impl Into<SharedString>, items: Vec<Entry>, cx: &App) -> Div {
    let theme = cx.theme();
    let trigger = h_flex().id(id).h_9().w_full().items_center().gap_1().rounded(px(6.)).border_1().border_color(theme.border).bg(style::tokens(cx).surface_raised).px_2().text_size(px(13.)).text_color(theme.foreground).child(div().flex_1().min_w_0().truncate().child(label.into())).child(icon(IconName::ChevronDown, 14.).text_color(theme.muted_foreground));
    menu::dropdown(trigger, false, move |_, _| items.clone())
}

/// A labelled `<select>` (`flex flex-col gap-1 text-[12px] text-text-muted`).
fn labelled_select(label: impl Into<SharedString>, select: Div, cx: &App) -> Div {
    v_flex().gap_1().text_size(px(12.)).text_color(cx.theme().muted_foreground).child(label.into()).child(select)
}

/// A `TextField` with its label: 14 px medium, 6 px above the 36 px field.
fn labelled(label: impl Into<SharedString>, input: &Entity<gpui_kit::component::input::InputState>, mono: bool, window: &Window, cx: &App) -> Div {
    v_flex().gap(px(6.)).child(div().text_size(px(14.)).line_height(px(20.)).font_weight(FontWeight::MEDIUM).child(label.into())).child(dialog::field(input, window, cx).when(mono, |s| s.font_family("JetBrains Mono")))
}

/// The small caps of a connection (`caps`, `warn`): 20 px, pill, 10 px uppercase.
fn caps(text: String, warn: bool, cx: &App) -> Div {
    let theme = cx.theme();
    let w = style::tokens(cx).accent_2;
    h_flex().h(px(20.)).flex_shrink_0().items_center().rounded_full().border_1().px_2().text_size(px(10.)).font_weight(FontWeight::MEDIUM).map(|s| if warn { s.border_color(w.opacity(0.5)).text_color(w) } else { s.border_color(theme.border).text_color(theme.muted_foreground) }).child(text)
}

struct Structure {
    id: String,
    path: Vec<String>,
    info: TableInfo,
}

/// `dbStore`: the project's connections, the tree loaded so far and the structure shown. Its windows share it.
pub struct DbView {
    pub project: Project,
    pub list: DbList,
    failure: Option<String>,
    suggestions: Vec<Suggestion>,
    children: HashMap<String, Vec<Node>>,
    expanded: HashSet<String>,
    loading: HashSet<String>,
    structure: Option<Structure>,
    _changes: Task<()>,
}

#[derive(Default)]
struct Views(HashMap<WorkspaceId, Entity<DbView>>);

impl Global for Views {}

impl DbView {
    pub fn of(project: &Project, cx: &mut App) -> Entity<DbView> {
        if let Some(v) = cx.default_global::<Views>().0.get(&project.workspace) {
            return v.clone();
        }
        let view = cx.new(|cx| DbView::new(project.clone(), cx));
        cx.global_mut::<Views>().0.insert(project.workspace, view.clone());
        view
    }

    fn new(project: Project, cx: &mut Context<Self>) -> Self {
        let mut changes = project.db_changes();
        let following = cx.spawn(async move |this, cx| {
            use futures::StreamExt as _;
            while changes.next().await.is_some() {
                if this.update(cx, |v, cx| v.reload(cx)).is_err() {
                    break;
                }
            }
        });
        let mut v = DbView { project, list: DbList::default(), failure: None, suggestions: Vec::new(), children: HashMap::new(), expanded: HashSet::new(), loading: HashSet::new(), structure: None, _changes: following };
        v.reload(cx);
        v
    }

    pub fn profile(&self, id: &str) -> Option<&Profile> {
        self.list.profiles.iter().find(|p| p.id == id)
    }

    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let (listing, detecting) = (self.project.db_list(), self.project.db_detect());
        cx.spawn(async move |this, cx| {
            let list = listing.await;
            let found = detecting.await.unwrap_or_default();
            this.update(cx, |v, cx| {
                match list {
                    Ok(list) => {
                        // A connection closed (idle, or by the user) starts again from the top on its next opening.
                        let id_of = |k: &String| k.split('\u{1}').next().unwrap_or_default().to_string();
                        v.children.retain(|k, _| list.connected.contains(&id_of(k)));
                        v.expanded.retain(|k| list.connected.contains(&id_of(k)) || list.profiles.iter().any(|p| p.engine == Engine::Redis && *k == node_key(&p.id, &[])));
                        v.suggestions = found.into_iter().filter(|s| !list.profiles.iter().any(|p| p.engine == s.profile.engine && p.host == s.profile.host && p.port == s.profile.port && p.database == s.profile.database && p.path == s.profile.path)).collect();
                        v.list = list;
                        v.failure = None;
                    }
                    Err(e) => v.failure = Some(e),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Opens or closes a node (a connection: path `[]`), asking for its children the first time. A Redis connection
    /// has no tree: its keys show under it.
    pub fn toggle(&mut self, id: &str, path: Vec<String>, cx: &mut Context<Self>) {
        let key = node_key(id, &path);
        if self.expanded.remove(&key) {
            return cx.notify();
        }
        self.expanded.insert(key.clone());
        if self.children.contains_key(&key) || self.profile(id).is_some_and(|p| p.engine == Engine::Redis) {
            return cx.notify();
        }
        self.loading.insert(key.clone());
        cx.notify();
        let loading = self.project.db_children(id.to_string(), path);
        cx.spawn(async move |this, cx| {
            let r = loading.await;
            this.update(cx, |v, cx| {
                v.loading.remove(&key);
                match r {
                    Ok(c) => {
                        v.children.insert(key, c);
                        v.failure = None;
                    }
                    Err(e) => {
                        v.expanded.remove(&key);
                        v.failure = Some(e);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn show_structure(&mut self, id: String, path: Vec<String>, cx: &mut Context<Self>) {
        let loading = self.project.db_table(id.clone(), path.clone());
        cx.spawn(async move |this, cx| {
            let r = loading.await;
            this.update(cx, |v, cx| {
                match r {
                    Ok(info) => {
                        v.structure = Some(Structure { id, path, info });
                        v.failure = None;
                    }
                    Err(e) => v.failure = Some(e),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn fail(&mut self, e: String, cx: &mut Context<Self>) {
        self.failure = Some(e);
        cx.notify();
    }
}

/// A new console (`db_console_open`) with this connection and text, in the window's centre.
pub fn open_console(project: &Project, connection: Option<String>, text: Option<String>, window: &mut Window, cx: &mut App) {
    match project.db_console_new(connection, text.unwrap_or_default()) {
        Ok(id) => {
            let bench = crate::workbench::of_window(window, cx);
            window.defer(cx, move |window, cx| {
                bench.update(cx, |w, cx| w.open_sql_console(id, window, cx)).ok();
            });
        }
        Err(e) => dialog::fail(e, window, cx),
    }
}

/// A Redis connection's keys (`RedisBrowser`): `SCAN` pages, never `KEYS`.
#[derive(Default)]
struct RedisKeys {
    keys: Vec<String>,
    /// The next `SCAN` cursor; `None`: every key was read.
    cursor: Option<u64>,
    open: HashSet<String>,
    value: Option<RedisValue>,
}

/// Keys grouped by « : » into a tree (`user:1:name` → user › 1 › user:1:name).
#[derive(Default)]
struct Folder {
    name: String,
    path: String,
    folders: std::collections::BTreeMap<String, Folder>,
    keys: Vec<String>,
}

fn group_keys(keys: &[String]) -> Folder {
    let mut root = Folder::default();
    let mut sorted = keys.to_vec();
    sorted.sort();
    for key in sorted {
        let parts: Vec<&str> = key.split(':').collect();
        let mut at = &mut root;
        for p in &parts[..parts.len() - 1] {
            let path = format!("{}{p}:", at.path);
            at = at.folders.entry(p.to_string()).or_insert_with(|| Folder { name: p.to_string(), path, ..Default::default() });
        }
        at.keys.push(key);
    }
    root
}

/// « Bases de données » (jet-01 Data, left column): the saved connections, opened lazily level by level; the project's
/// suggestions; a table's structure. Nothing connects before a connection is opened.
pub struct DbExplorer {
    pub view: Entity<DbView>,
    selected: Option<String>,
    redis: HashMap<String, RedisKeys>,
    focus: FocusHandle,
    pub shown: bool,
    _sub: Subscription,
}

impl DbExplorer {
    pub fn new(view: Entity<DbView>, cx: &mut Context<Self>) -> Self {
        let sub = cx.observe(&view, |_, _, cx| cx.notify());
        view.update(cx, |v, cx| v.reload(cx));
        DbExplorer { view, selected: None, redis: HashMap::new(), focus: cx.focus_handle(), shown: false, _sub: sub }
    }

    fn project(&self, cx: &App) -> Project {
        self.view.read(cx).project.clone()
    }

    fn edit(&mut self, profile: Option<Profile>, window: &mut Window, cx: &mut Context<Self>) {
        let has_secret = profile.as_ref().is_some_and(|p| self.view.read(cx).list.with_secret.contains(&p.id));
        ConnectionDialog::open(self.view.clone(), profile, has_secret, window, cx);
    }

    fn new_console(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let first = self.view.read(cx).list.profiles.iter().find(|p| p.engine != Engine::Redis).map(|p| p.id.clone());
        open_console(&self.project(cx), first, None, window, cx);
    }

    fn remove(&mut self, p: Profile, window: &mut Window, cx: &mut Context<Self>) {
        let asked = dialog::confirm(Confirm { title: tr!("dbExplorer.delete_connection", name = p.name.as_str()), body: Some(tr!("dbExplorer.the_connection_and_its_saved").into()), confirm_label: tr!("dbExplorer.delete").into(), ..Default::default() }, window, cx);
        let (view, deleting) = (self.view.clone(), self.project(cx));
        cx.spawn(async move |_, cx| {
            if asked.await != Ok(Answer::Yes) {
                return;
            }
            if let Err(e) = deleting.db_delete(p.id).await {
                view.update(cx, |v, cx| v.fail(e, cx));
            }
        })
        .detach();
    }

    fn connection_menu(&self, p: &Profile, cx: &mut Context<Self>) -> Vec<Entry> {
        let (view, open) = (self.view.clone(), self.view.read(cx).list.connected.contains(&p.id));
        let this = cx.entity().downgrade();
        let mut items = Vec::new();
        let (id, pr) = (p.id.clone(), p.clone());
        items.push(if open {
            let view = view.clone();
            Entry::item(tr!("dbExplorer.disconnect"), move |_, cx| {
                let closing = view.read(cx).project.db_close(id.clone());
                let view = view.clone();
                cx.spawn(async move |cx| {
                    if let Err(e) = closing.await {
                        view.update(cx, |v, cx| v.fail(e, cx));
                    }
                })
                .detach();
            })
            .icon(IconName::PlugZap)
        } else {
            let view = view.clone();
            Entry::item(tr!("dbExplorer.connect"), move |_, cx| view.update(cx, |v, cx| v.toggle(&id, Vec::new(), cx))).icon(IconName::Plug)
        });
        let (project, id) = (view.read(cx).project.clone(), p.id.clone());
        if p.engine == Engine::Redis {
            let (id, name) = (p.id.clone(), p.name.clone());
            items.push(Entry::item(tr!("dbExplorer.redis_console"), move |window, cx| RedisConsole::open(project.clone(), id.clone(), name.clone(), window, cx)).icon(IconName::SquareTerminal));
        } else {
            items.push(Entry::item(tr!("dbExplorer.open_a_sql_console"), move |window, cx| open_console(&project, Some(id.clone()), None, window, cx)).icon(IconName::SquareTerminal));
        }
        let (edited, name) = (pr.clone(), p.name.clone());
        let t = this.clone();
        items.push(Entry::item(tr!("dbExplorer.edit"), move |window, cx| drop(t.update(cx, |e, cx| e.edit(Some(edited.clone()), window, cx)))).icon(IconName::Pencil));
        items.push(Entry::item(tr!("dbExplorer.copy_name"), move |_, cx| copy(name.clone(), cx)).icon(IconName::Copy));
        items.push(Entry::Separator);
        items.push(Entry::item(tr!("dbExplorer.delete_2"), move |window, cx| drop(this.update(cx, |e, cx| e.remove(pr.clone(), window, cx)))).svg("brand/trash-2.svg").danger());
        items
    }

    fn node_menu(&self, id: &str, n: &Node, cx: &App) -> Vec<Entry> {
        let mut items = Vec::new();
        let view = self.view.clone();
        if is_table(n) {
            let (v, i, path) = (view.clone(), id.to_string(), n.path.clone());
            items.push(Entry::item(tr!("dbExplorer.view_structure"), move |_, cx| v.update(cx, |v, cx| v.show_structure(i.clone(), path.clone(), cx))).icon(IconName::Eye));
            let mysql = view.read(cx).profile(id).is_some_and(|p| matches!(p.engine, Engine::Mysql | Engine::Mariadb));
            // Written in a console, never run behind the user's back.
            let text = if mysql { format!("SELECT *\nFROM `{}`\nLIMIT 100;", n.label) } else { format!("SELECT *\nFROM \"{}\"\nLIMIT 100;", n.label) };
            let (project, i) = (view.read(cx).project.clone(), id.to_string());
            items.push(Entry::item(tr!("dbExplorer.write_select_in_a_console"), move |window, cx| open_console(&project, Some(i.clone()), Some(text.clone()), window, cx)).icon(IconName::SquareTerminal));
        }
        let label = n.label.clone();
        items.push(Entry::item(tr!("dbExplorer.copy_name"), move |_, cx| copy(label.clone(), cx)).icon(IconName::Copy));
        let full = n.path.iter().filter(|p| !["Tables", "Views", "Functions", "Sequences"].contains(&p.as_str())).cloned().collect::<Vec<_>>().join(".");
        items.push(Entry::item(tr!("dbExplorer.copy_full_name"), move |_, cx| copy(full.clone(), cx)).icon(IconName::Copy));
        items
    }

    fn scan(&mut self, id: String, from: u64, reset: bool, cx: &mut Context<Self>) {
        let scanning = self.project(cx).redis_scan(id.clone(), "*".into(), from, 200);
        cx.spawn(async move |this, cx| {
            let r = scanning.await;
            this.update(cx, |this, cx| {
                match r {
                    Ok((next, found)) => {
                        let k = this.redis.entry(id).or_default();
                        if reset {
                            k.keys = found;
                        } else {
                            for f in found {
                                if !k.keys.contains(&f) {
                                    k.keys.push(f);
                                }
                            }
                        }
                        k.cursor = (next != 0).then_some(next);
                    }
                    Err(e) => this.view.update(cx, |v, cx| v.fail(e, cx)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn pick_key(&mut self, id: String, key: String, cx: &mut Context<Self>) {
        let reading = self.project(cx).redis_value(id.clone(), key);
        cx.spawn(async move |this, cx| {
            let r = reading.await;
            this.update(cx, |this, cx| {
                match r {
                    Ok(v) => this.redis.entry(id).or_default().value = Some(v),
                    Err(e) => this.view.update(cx, |v, cx| v.fail(e, cx)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn redis_browser(&mut self, id: &str, cx: &mut Context<Self>) -> Div {
        if !self.redis.contains_key(id) {
            self.redis.insert(id.to_string(), RedisKeys { cursor: Some(0), ..Default::default() });
            self.scan(id.to_string(), 0, true, cx);
        }
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let k = &self.redis[id];
        let mut out = v_flex().pb_1();
        let reload = {
            let id = id.to_string();
            icon_button(SharedString::from(format!("redis-reload-{id}")), IconName::RefreshCw, 24., 13., cx).tip(Side::Top, tr!("redisBrowser.reload_keys"), None::<&str>).on_click(cx.listener(move |this, _, _, cx| {
                if let Some(k) = this.redis.get_mut(&id) {
                    k.value = None;
                }
                this.scan(id.clone(), 0, true, cx);
            }))
        };
        out = out.child(h_flex().px_3().justify_between().items_center().text_size(px(11.)).text_color(theme.muted_foreground).child(format!("{} {}{}", k.keys.len(), tr!("redisBrowser.keys"), if k.cursor.is_some() { tr!("redisBrowser.scanning") } else { "" })).child(reload));
        let tree = group_keys(&k.keys);
        let mut rows = Vec::new();
        self.folder_rows(id, &tree, 0, &mut rows, cx);
        out = out.children(rows);
        let k = &self.redis[id];
        if let Some(cursor) = k.cursor.filter(|_| !k.keys.is_empty()) {
            let id = id.to_string();
            out = out.child(div().id(SharedString::from(format!("redis-more-{id}"))).px_3().py_1().text_size(px(12.)).text_color(theme.primary).hover(|s| s.underline()).child(tr!("redisBrowser.load_more")).on_click(cx.listener(move |this, _, _, cx| this.scan(id.clone(), cursor, false, cx))));
        }
        if let Some(v) = &k.value {
            let mut data = serde_json::to_value(&v.data).unwrap_or_default();
            if let Some(o) = data.as_object_mut() {
                o.remove("type");
            }
            let ty = serde_json::to_value(&v.data).ok().and_then(|d| d.get("type").and_then(|t| t.as_str()).map(String::from)).unwrap_or_default();
            let mut pretty = Vec::new();
            let mut ser = serde_json::Serializer::with_formatter(&mut pretty, serde_json::ser::PrettyFormatter::with_indent(b" "));
            serde::Serialize::serialize(&data, &mut ser).ok();
            let meta = format!("{ty} · {}{}{}", v.size, if v.truncated { " (1 000 premiers)" } else { "" }, v.ttl_ms.map(|ms| format!(" · TTL {} s", (ms as f64 / 1000.).round())).unwrap_or_default());
            out = out.child(
                v_flex()
                    .mx(px(10.))
                    .mb_2()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.background)
                    .p_2()
                    .text_size(px(12.))
                    .child(h_flex().mb_1().gap_2().justify_between().text_color(theme.muted_foreground).child(div().min_w_0().truncate().font_family("JetBrains Mono").child(v.key.clone())).child(div().flex_shrink_0().child(meta)))
                    .child(div().id(SharedString::from(format!("redis-value-{id}"))).max_h(px(240.)).overflow_y_scroll().font_family("JetBrains Mono").text_size(px(11.5)).text_color(theme.foreground).child(String::from_utf8_lossy(&pretty).into_owned())),
            );
        }
        let _ = t;
        out
    }

    fn folder_rows(&self, id: &str, f: &Folder, depth: usize, out: &mut Vec<AnyElement>, cx: &mut Context<Self>) {
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let k = &self.redis[id];
        for c in f.folders.values() {
            let open = k.open.contains(&c.path);
            let (id2, path) = (id.to_string(), c.path.clone());
            out.push(
                h_flex()
                    .id(SharedString::from(format!("redis-f-{id}-{}", c.path)))
                    .h(px(26.))
                    .w_full()
                    .gap(px(6.))
                    .pl(px(8. + depth as f32 * 14.))
                    .pr_2()
                    .text_size(px(12.5))
                    .hover(|s| s.bg(theme.list_hover))
                    .child(icon(if open { IconName::ChevronDown } else { IconName::ChevronRight }, 13.))
                    .child(c.name.clone())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let k = this.redis.entry(id2.clone()).or_default();
                        if !k.open.remove(&path) {
                            k.open.insert(path.clone());
                        }
                        cx.notify();
                    }))
                    .into_any_element(),
            );
            if open {
                self.folder_rows(id, c, depth + 1, out, cx);
            }
        }
        let chosen = k.value.as_ref().map(|v| v.key.clone());
        for key in &f.keys {
            let (id2, key2) = (id.to_string(), key.clone());
            let on = chosen.as_deref() == Some(key.as_str());
            out.push(
                h_flex()
                    .id(SharedString::from(format!("redis-k-{id}-{key}")))
                    .h(px(26.))
                    .w_full()
                    .gap(px(6.))
                    .pl(px(22. + depth as f32 * 14.))
                    .pr_2()
                    .font_family("JetBrains Mono")
                    .text_size(px(12.))
                    .map(|s| if on { s.bg(t.accent_muted) } else { s.hover(|s| s.bg(theme.list_hover)) })
                    .child(icon(IconName::KeyRound, 12.).flex_shrink_0().text_color(theme.muted_foreground))
                    .child(div().min_w_0().truncate().child(key.rsplit(':').next().unwrap_or_default().to_string()))
                    .on_click(cx.listener(move |this, _, _, cx| this.pick_key(id2.clone(), key2.clone(), cx)))
                    .into_any_element(),
            );
        }
    }

    fn structure(&self, s: &Structure, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let name = s.path.last().cloned().unwrap_or_default();
        let schema = if s.path.len() > 2 { format!("{}.", s.path[0]) } else { String::new() };
        // `<table>`'s auto layout, roughly: a column is never narrower than its heading.
        let heads = [tr!("dbExplorer.column").to_string(), "Type".to_string(), tr!("dbExplorer.default").to_string()];
        let min = heads.clone().map(|h| px(h.chars().count() as f32 * 8.5 + 16.));
        let th = |i: usize| div().flex_1().min_w(min[i]).px_2().py_1().whitespace_nowrap().text_size(px(10.5)).font_weight(FontWeight::MEDIUM).text_color(theme.muted_foreground).child(heads[i].to_uppercase());
        let mono = |i: usize, text: String, color: Hsla| div().flex_1().min_w(min[i]).px_2().py_1().font_family("JetBrains Mono").text_color(color).child(text);
        let mut body = v_flex().id("db-structure-body").flex_1().min_h_0().overflow_y_scroll().p_2().text_size(px(12.));
        body = body.child(h_flex().child(th(0)).child(th(1)).child(th(2)));
        for c in &s.info.columns {
            body = body.child(
                h_flex()
                    .items_start()
                    .border_t_1()
                    .border_color(theme.border.opacity(0.5))
                    .child(h_flex().flex_1().min_w(min[0]).px_2().py_1().gap_1().font_family("JetBrains Mono").when(c.pk, |s| s.child(icon(IconName::KeyRound, 11.).flex_shrink_0().text_color(theme.primary))).child(div().min_w_0().child(c.name.clone())))
                    .child(mono(1, format!("{}{}", c.ty, if c.nullable { "" } else { " · NOT NULL" }), theme.muted_foreground))
                    .child(mono(2, c.default.clone().unwrap_or_default(), theme.muted_foreground)),
            );
        }
        let h3 = |text: String| div().mt_2().px_2().py_1().text_size(px(10.5)).font_weight(FontWeight::MEDIUM).text_color(theme.muted_foreground).child(text.to_uppercase());
        if !s.info.indexes.is_empty() {
            body = body.child(h3("Index".into()));
            for i in &s.info.indexes {
                body = body.child(h_flex().flex_wrap().px_2().py(px(2.)).font_family("JetBrains Mono").text_color(theme.muted_foreground).child(div().text_color(theme.foreground).child(i.name.clone())).child(format!(" ({}){}", i.columns.join(", "), if i.unique { " · unique" } else { "" })));
            }
        }
        if !s.info.foreign_keys.is_empty() {
            body = body.child(h3(tr!("dbExplorer.foreign_keys").into()));
            for (n, f) in s.info.foreign_keys.iter().enumerate() {
                let parts: Vec<String> = f.target.split('.').map(String::from).collect();
                let to = if parts.len() > 1 { vec![parts[0].clone(), "Tables".into(), parts[1].clone()] } else { s.path[..s.path.len() - 1].iter().cloned().chain(std::iter::once(parts[0].clone())).collect() };
                let (view, id) = (self.view.clone(), s.id.clone());
                body = body.child(
                    h_flex()
                        .flex_wrap()
                        .px_2()
                        .py(px(2.))
                        .font_family("JetBrains Mono")
                        .text_color(theme.muted_foreground)
                        .child(format!("({}) → ", f.columns.join(", ")))
                        .child(div().id(("db-fk", n)).text_color(theme.primary).hover(|s| s.underline()).child(f.target.clone()).on_click(move |_, _, cx| view.update(cx, |v, cx| v.show_structure(id.clone(), to.clone(), cx))))
                        .child(format!(" ({})", f.target_columns.join(", "))),
                );
            }
        }
        if !s.info.ddl.is_empty() {
            let ddl = s.info.ddl.clone();
            body = body
                .child(h_flex().mt_2().justify_between().items_center().child(h3("DDL".into()).mt_0()).child(icon_button("db-copy-ddl", IconName::Copy, 24., 13., cx).tip(Side::Top, tr!("dbExplorer.copy_ddl"), None::<&str>).on_click(move |_, _, cx| copy(ddl.clone(), cx))))
                .child(div().rounded(px(6.)).bg(t.surface_raised).px_2().py(px(6.)).font_family("JetBrains Mono").text_size(px(11.5)).text_color(theme.foreground).child(s.info.ddl.clone()));
        }
        let view = self.view.clone();
        v_flex()
            .mx(px(10.))
            .mb(px(10.))
            .min_h(px(160.))
            .flex_1()
            .overflow_hidden()
            .rounded(px(8.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.background)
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
                    .text_color(theme.muted_foreground)
                    .child(div().min_w_0().truncate().child(format!("{} {schema}{name}", tr!("dbExplorer.structure"))))
                    .child(icon_button("db-structure-close", IconName::X, 24., 14., cx).tip(Side::Top, tr!("dbExplorer.close_structure"), None::<&str>).on_click(move |_, _, cx| {
                        view.update(cx, |v, cx| {
                            v.structure = None;
                            cx.notify();
                        })
                    })),
            )
            .child(body)
    }
}

impl EventEmitter<PanelEvent> for DbExplorer {}

impl Focusable for DbExplorer {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BasePanel for DbExplorer {
    fn panel_name(&self) -> &'static str {
        "dbExplorer"
    }

    fn set_active(&mut self, active: bool, _: &mut Window, cx: &mut Context<Self>) {
        self.shown = active;
        cx.notify();
    }
}

impl Panel for DbExplorer {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        h_flex().gap_2().child(icon(IconName::Database, 14.).flex_shrink_0()).child(tr!("rs.app.windows.databases"))
    }

    fn title_bar(&self, _: &App) -> bool {
        false
    }
}

impl Render for DbExplorer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let heading = h_flex()
            .id("db-heading")
            .h_9()
            .flex_shrink_0()
            .items_center()
            .gap_2()
            .pl(px(14.))
            .pr(px(10.))
            .text_size(px(11.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme.muted_foreground)
            .child(div().flex_1().truncate().child(tr!("dbExplorer.databases").to_uppercase()))
            .child(icon_button("db-new-console", IconName::SquareTerminal, 24., 15., cx).tip(Side::Top, tr!("dbExplorer.new_sql_console"), None::<&str>).on_click(cx.listener(|this, _, window, cx| this.new_console(window, cx))))
            .child(icon_button("db-new-connection", IconName::Plus, 24., 15., cx).tip(Side::Top, tr!("dbExplorer.new_connection"), None::<&str>).on_click(cx.listener(|this, _, window, cx| this.edit(None, window, cx))));

        let v = self.view.read(cx);
        let (failure, profiles, connected, suggestions) = (v.failure.clone(), v.list.profiles.clone(), v.list.connected.clone(), v.suggestions.clone());
        let (children, expanded, loading) = (v.children.clone(), v.expanded.clone(), v.loading.clone());
        let mut tree = v_flex().id("db-tree").flex_1().min_h_0().overflow_y_scroll().py_1();
        if let Some(e) = failure {
            tree = tree.child(div().mx(px(14.)).my_2().text_size(px(12.)).text_color(theme.danger).child(e));
        }
        if profiles.is_empty() && suggestions.is_empty() {
            tree = tree.child(v_flex().items_start().gap_3().p(px(14.)).text_size(px(12.)).text_color(theme.muted_foreground).child(tr!("dbExplorer.no_connection_add_a_postgresql")).child(button("db-empty-new", tr!("dbExplorer.new_connection"), Variant::Primary, false, cx).on_click(cx.listener(|this, _, window, cx| this.edit(None, window, cx)))));
        }
        let rows = model::rows(&profiles, &children, &expanded);
        let mut out: Vec<AnyElement> = Vec::new();
        let mut redis_open = Vec::new();
        for (i, r) in rows.iter().enumerate() {
            match r {
                TreeRow::Connection { key, profile: p } => {
                    let open = expanded.contains(key);
                    let on = connected.contains(&p.id);
                    let (id, pr) = (p.id.clone(), (*p).clone());
                    let row = h_flex()
                        .id(SharedString::from(format!("db-c-{}", p.id)))
                        .mx(px(6.))
                        .h(px(34.))
                        .gap(px(6.))
                        .items_center()
                        .rounded(px(8.))
                        .px_2()
                        .hover(|s| s.bg(theme.list_hover))
                        .tip(Side::Right, target(p), None::<&str>)
                        .child(icon(if open { IconName::ChevronDown } else { IconName::ChevronRight }, 14.).flex_shrink_0().text_color(theme.muted_foreground))
                        .child(div().size_2().flex_shrink_0().rounded_full().bg(if on { theme.primary } else { theme.muted_foreground.opacity(0.6) }))
                        .child(div().min_w_0().flex_1().truncate().text_size(px(13.)).font_weight(FontWeight::MEDIUM).child(p.name.clone()))
                        .children(badges(p).into_iter().map(|(b, w)| caps(b, w, cx)))
                        .on_click(cx.listener(move |this, _, _, cx| this.view.update(cx, |v, cx| v.toggle(&id, Vec::new(), cx))))
                        .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                            let items = this.connection_menu(&pr, cx);
                            menu::show(items, e.position, false, window, cx);
                        }));
                    out.push(row.into_any_element());
                    if p.engine == Engine::Redis && open {
                        redis_open.push((out.len(), p.id.clone()));
                    }
                }
                TreeRow::Node { key, depth, id, node } => {
                    let open = expanded.contains(key);
                    let can = expandable(node);
                    let selected = self.selected.as_deref() == Some(key.as_str());
                    let (id, n, k) = (id.to_string(), (*node).clone(), key.clone());
                    let (id2, n2) = (id.clone(), n.clone());
                    let row = h_flex()
                        .id(("db-n", i))
                        .mx(px(6.))
                        .h(px(30.))
                        .gap(px(6.))
                        .items_center()
                        .rounded(px(8.))
                        .pl(px(8. + *depth as f32 * 14.))
                        .pr_2()
                        .map(|s| if selected { s.bg(t.accent_muted) } else { s.hover(|s| s.bg(theme.list_hover)) })
                        .map(|s| if can { s.child(icon(if open { IconName::ChevronDown } else { IconName::ChevronRight }, 14.).flex_shrink_0().text_color(theme.muted_foreground)) } else { s.child(div().w(px(14.)).flex_shrink_0()) })
                        .when(is_table(node), |s| s.child(icon(IconName::Table2, 14.).flex_shrink_0().text_color(theme.muted_foreground)))
                        .when(matches!(node.kind, absinthe_db::driver::NodeKind::Column), |s| s.child(icon(IconName::Columns3, 13.).flex_shrink_0().text_color(theme.muted_foreground)))
                        .child(h_flex().min_w_0().flex_1().gap(px(6.)).text_size(px(13.)).child(div().min_w_0().truncate().child(node.label.clone())).children(node.count.map(|c| div().flex_shrink_0().text_color(theme.muted_foreground).child(c.to_string()))))
                        .children(node.detail.clone().map(|d| div().max_w(relative(0.4)).flex_shrink_0().truncate().font_family("JetBrains Mono").text_size(px(11.)).text_color(theme.muted_foreground).child(d)))
                        .when(loading.contains(key), |s| s.child(div().text_size(px(11.)).text_color(theme.muted_foreground).child("…")))
                        .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                            this.selected = Some(k.clone());
                            let (id, path) = (id.clone(), n.path.clone());
                            if is_table(&n) {
                                if e.click_count() >= 2 {
                                    this.view.update(cx, |v, cx| v.toggle(&id, path, cx));
                                } else {
                                    this.view.update(cx, |v, cx| v.show_structure(id, path, cx));
                                }
                            } else if expandable(&n) {
                                this.view.update(cx, |v, cx| v.toggle(&id, path, cx));
                            }
                            cx.notify();
                        }))
                        .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                            let items = this.node_menu(&id2, &n2, cx);
                            menu::show(items, e.position, false, window, cx);
                        }));
                    out.push(row.into_any_element());
                }
            }
        }
        // The keys of an open Redis connection, under it.
        for (at, id) in redis_open.into_iter().rev() {
            let browser = self.redis_browser(&id, cx).into_any_element();
            out.insert(at, browser);
        }
        tree = tree.children(out);
        if profiles.iter().any(|p| loading.contains(&node_key(&p.id, &[]))) {
            tree = tree.child(div().mx(px(14.)).my_1().text_size(px(11.)).text_color(theme.muted_foreground).child(tr!("dbExplorer.connecting")));
        }
        if !suggestions.is_empty() {
            let mut section = v_flex().mt_2().child(h_flex().h_8().items_center().px_3().text_size(px(11.)).font_weight(FontWeight::MEDIUM).text_color(theme.muted_foreground).child(tr!("dbExplorer.project_suggestions").to_uppercase()));
            for (i, s) in suggestions.into_iter().enumerate() {
                let mut p = s.profile.clone();
                p.id.clear();
                section = section.child(
                    h_flex()
                        .mx(px(6.))
                        .min_h(px(40.))
                        .items_center()
                        .gap_2()
                        .rounded(px(8.))
                        .px(px(10.))
                        .py_1()
                        .hover(|s| s.bg(theme.list_hover))
                        .child(icon(IconName::Database, 14.).flex_shrink_0().text_color(theme.muted_foreground))
                        .child(v_flex().min_w_0().flex_1().child(div().truncate().text_size(px(13.)).child(s.profile.name.clone())).child(div().truncate().text_size(px(11.)).text_color(theme.muted_foreground).child(s.source.clone())))
                        .child(button(("db-suggest", i), tr!("dbExplorer.add"), Variant::Secondary, true, cx).on_click(cx.listener(move |this, _, window, cx| this.edit(Some(p.clone()), window, cx)))),
                );
            }
            tree = tree.child(section);
        }
        let structure = self.view.read(cx).structure.as_ref().map(|s| Structure { id: s.id.clone(), path: s.path.clone(), info: s.info.clone() });
        let footer = v_flex()
            .flex_shrink_0()
            .border_t_1()
            .border_color(theme.border)
            .p(px(14.))
            .child(
                button("db-test-db", tr!("dbExplorer.create_a_test_database"), Variant::Secondary, false, cx)
                    .w_full()
                    .child(icon(IconName::Box, 14.))
                    .flex_row_reverse()
                    .on_click(cx.listener(|this, _, window, cx| CreateTestDb::open(this.view.clone(), window, cx))),
            )
            .child(div().mt(px(10.)).text_size(px(12.)).line_height(px(16.)).text_color(theme.muted_foreground).child(tr!("dbExplorer.a_temporary_docker_container_with")));
        v_flex()
            .size_full()
            .bg(theme.background)
            .track_focus(&self.focus)
            .child(gpui_kit::component::dock::header_drag(heading, cx.entity_id(), cx))
            .child(tree)
            .when_some(structure, |s, st| s.child(self.structure(&st, cx)))
            .child(footer)
    }
}
