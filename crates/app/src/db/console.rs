//! A SQL console (`SqlConsole.tsx`, jet-01 Data, centre): the editor with completion from the schema, « Exécuter »
//! (the statement under the cursor, or the selection), the results below as a windowed grid (`ResultGrid.tsx`) with
//! paging, history and export. The core runs the statements and holds the connection; this panel only shows.
use std::cell::RefCell;
use std::collections::HashSet;
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use absinthe_db::export::Format;
use absinthe_db::profile::Engine;
use absinthe_db::result::{Cell, Column, QueryState, Row};
use absinthe_i18n::tr;
use anyhow::Result;
use gpui_kit::assets::IconName;
use gpui_kit::base::input::Rope;
use gpui_kit::component::dock::{BasePanel, Panel, PanelEvent, PanelInfo, PanelState};
use gpui_kit::component::input::{Editor, EditorState, InputEvent};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use lsp_types::{CompletionContext, CompletionItem, CompletionItemKind, CompletionResponse, CompletionTriggerKind};

use super::dialogs::HistoryDialog;
use super::model::{cell_text, column_widths, complete, copy_text, is_number, sort_order, where_in, CopyFormat, Schema, Selection};
use super::{copy, DbView};
use crate::shell::db::{statement_at, Cmd, ConfirmStmt, Run, RunControl, RunReply, Update, PAGE};
use crate::shell::Project;
use crate::style;
use crate::ui::dialog::{self, Answer, Confirm};
use crate::ui::menu::{self, Entry};
use crate::ui::{icon, keys, Side, Tipped as _};

actions!(sql_console, [RunAll, CopyCells]);

const ROW: f32 = 28.;

pub fn bind_keys(cx: &mut App) {
    // Ctrl+Entrée is the editor's own (`Enter { secondary }`): the console catches it before the editor does.
    // Ctrl+Maj+Entrée (`sqlRunAll`) comes with the shortcuts (`keymap::bind`).
    cx.bind_keys([KeyBinding::new("ctrl-c", CopyCells, Some("ResultGrid"))]);
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Statement,
    All,
    Explain,
    Analyze,
}

struct Stmt {
    sql: String,
    columns: Vec<Column>,
    rows: Vec<Row>,
    state: QueryState,
}

/// The grid's view of the active result: selection, local sort, hidden columns, measured widths.
#[derive(Default)]
struct Grid {
    sel: Option<Selection>,
    sort: Option<(usize, bool)>,
    hidden: HashSet<usize>,
    /// The widths, and whether they were measured without rows (measured again once rows come).
    widths: Option<(Vec<f32>, bool)>,
    /// The sorted order, for (sort, row count).
    order: Option<((usize, bool), usize, Rc<Vec<usize>>)>,
}

struct SqlCompletion {
    schema: Rc<RefCell<Schema>>,
}

impl gpui_kit::base::input::CompletionProvider for SqlCompletion {
    fn completions(&self, text: &Rope, offset: usize, trigger: CompletionContext, _: &mut Window, _: &mut App) -> Task<Result<CompletionResponse>> {
        let doc = text.to_string();
        let explicit = trigger.trigger_kind == CompletionTriggerKind::INVOKED;
        let items = (offset <= doc.len() && doc.is_char_boundary(offset))
            .then(|| complete(&self.schema.borrow(), &doc, offset, explicit))
            .flatten()
            .map(|(_, list)| list.into_iter().map(|s| CompletionItem { label: s.label, kind: Some(if s.table { CompletionItemKind::CLASS } else { CompletionItemKind::PROPERTY }), detail: s.detail, ..Default::default() }).collect())
            .unwrap_or_default();
        Task::ready(Ok(CompletionResponse::Array(items)))
    }

    fn is_completion_trigger(&self, _: usize, new_text: &str, _: &mut App) -> bool {
        new_text.chars().last().is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '$' | '.'))
    }
}

pub struct SqlConsole {
    pub id: String,
    db: Entity<DbView>,
    editor: Entity<EditorState>,
    connection: Option<String>,
    schema: Rc<RefCell<Schema>>,
    loaded: bool,
    results: Vec<Stmt>,
    active: usize,
    running: bool,
    control: Option<RunControl>,
    error: Option<String>,
    grid: Grid,
    grid_focus: FocusHandle,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
    saving: Task<()>,
    following: Task<()>,
    _subs: Vec<Subscription>,
}

impl SqlConsole {
    pub fn new(id: String, db: Entity<DbView>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let project = db.read(cx).project.clone();
        let doc = project.db_console_load(&id);
        let schema = Rc::new(RefCell::new(Schema::new()));
        // shortcut: no SQL grammar in this app's highlighter (rust, toml, typescript): the text is plain; add
        // tree-sitter-sequel to gpui-kit's languages when it is missed.
        let text = doc.as_ref().map(|d| d.text.clone()).unwrap_or_default();
        let editor = cx.new(|cx| EditorState::new(window, cx).language("text").soft_wrap(false).folding(false).indent_guides(false).active_line_only_when_focused(false).scroll_beyond_last_line(Some(0)).searchable(true).default_value(text));
        editor.update(cx, |s, _| s.lsp_mut().completion_provider = Some(Rc::new(SqlCompletion { schema: schema.clone() })));
        let subs = vec![
            cx.subscribe(&editor, |this: &mut Self, _, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    this.save_later(cx);
                }
            }),
            cx.observe(&db, |_, _, cx| cx.notify()),
        ];
        let (connection, error) = match doc {
            Ok(d) => (d.connection, None),
            Err(e) => (None, Some(e)),
        };
        let mut this = SqlConsole { id, db, editor, connection, schema, loaded: error.is_none(), results: Vec::new(), active: 0, running: false, control: None, error, grid: Grid::default(), grid_focus: cx.focus_handle(), scroll: UniformListScrollHandle::new(), focus: cx.focus_handle(), saving: Task::ready(()), following: Task::ready(()), _subs: subs };
        this.load_schema(cx);
        this
    }

    fn project(&self, cx: &App) -> Project {
        self.db.read(cx).project.clone()
    }

    pub fn connection_name(&self, cx: &App) -> Option<String> {
        self.connection.as_ref().and_then(|c| self.db.read(cx).profile(c)).map(|p| p.name.clone())
    }

    fn save_later(&mut self, cx: &mut Context<Self>) {
        self.saving = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(300)).await;
            this.update(cx, |this, cx| this.save_now(cx)).ok();
        });
    }

    fn save_now(&mut self, cx: &mut Context<Self>) {
        if !self.loaded {
            return;
        }
        let text = self.editor.read(cx).value().to_string();
        if let Err(e) = self.project(cx).db_console_save(&self.id, self.connection.clone(), text) {
            self.error = Some(e);
            cx.notify();
        }
    }

    fn load_schema(&mut self, cx: &mut Context<Self>) {
        *self.schema.borrow_mut() = Schema::new();
        let Some(conn) = self.connection.clone() else { return };
        let loading = self.project(cx).db_schema(conn);
        let schema = self.schema.clone();
        cx.spawn(async move |_, _| {
            if let Ok(s) = loading.await {
                *schema.borrow_mut() = s;
            }
        })
        .detach();
    }

    fn choose(&mut self, id: String, cx: &mut Context<Self>) {
        self.connection = Some(id);
        self.save_now(cx);
        self.load_schema(cx);
        cx.notify();
    }

    fn engine(&self, cx: &App) -> Option<Engine> {
        self.connection.as_ref().and_then(|c| self.db.read(cx).profile(c)).map(|p| p.engine)
    }

    fn run(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        let Some(conn) = self.connection.clone() else {
            self.error = Some(tr!("sqlConsole.choose_a_connection_first").into());
            return cx.notify();
        };
        self.error = None;
        let engine = self.engine(cx);
        let (full, sel, cursor) = {
            let s = self.editor.read(cx);
            (s.value().to_string(), s.selected_range(), s.cursor())
        };
        let text = if mode == Mode::All {
            full
        } else {
            let picked = if sel.is_empty() { engine.ok_or_else(|| tr!("rs.app.db.unknown_connection").to_string()).and_then(|e| statement_at(e, &full, cursor)) } else { Ok(full.get(sel).unwrap_or_default().to_string()) };
            let t = match picked {
                Ok(t) => t,
                Err(e) => {
                    self.error = Some(e);
                    return cx.notify();
                }
            };
            match mode {
                Mode::Explain | Mode::Analyze => format!("{} {t}", if engine == Some(Engine::Sqlite) { "EXPLAIN QUERY PLAN" } else if mode == Mode::Analyze { "EXPLAIN ANALYZE" } else { "EXPLAIN" }),
                _ => t,
            }
        };
        let project = self.project(cx);
        cx.spawn_in(window, async move |this, cx| {
            let mut reply = project.db_run(conn.clone(), text.clone(), false).await;
            if let Ok(RunReply::Confirm(list)) = &reply {
                let Ok(asked) = this.update_in(cx, |_, window, cx| dialog::confirm(confirm_of(list), window, cx)) else { return };
                if asked.await != Ok(Answer::Yes) {
                    return;
                }
                reply = project.db_run(conn, text, true).await;
            }
            this.update(cx, |this, cx| {
                match reply {
                    Ok(RunReply::Started(run)) => this.follow(run, cx),
                    Ok(RunReply::Confirm(_)) => {}
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn follow(&mut self, run: Run, cx: &mut Context<Self>) {
        let Run { mut updates, control } = run;
        (self.control, self.running, self.active) = (Some(control), true, 0);
        self.results.clear();
        self.grid = Grid::default();
        self.following = cx.spawn(async move |this, cx| {
            use futures::StreamExt as _;
            while let Some(u) = updates.next().await {
                if this.update(cx, |this, cx| this.apply(u, cx)).is_err() {
                    break;
                }
            }
        });
    }

    fn apply(&mut self, u: Update, cx: &mut Context<Self>) {
        match u {
            Update::Statement { index, sql } => {
                self.results.truncate(index);
                self.results.push(Stmt { sql, columns: Vec::new(), rows: Vec::new(), state: QueryState::Running });
                (self.active, self.running) = (index, true);
                self.grid = Grid::default();
            }
            Update::Columns { index, columns } => {
                if let Some(s) = self.results.get_mut(index) {
                    s.columns = columns;
                }
            }
            Update::Rows { index, from, rows } => {
                if let Some(s) = self.results.get_mut(index) {
                    s.rows.truncate(from);
                    s.rows.extend(rows);
                }
            }
            Update::State { index, state } => {
                if let Some(s) = self.results.get_mut(index) {
                    s.state = state;
                }
            }
            Update::Finished => {
                self.running = false;
                self.control = None;
            }
        }
        cx.notify();
    }

    fn send(&self, cmd: Cmd) {
        if let Some(c) = &self.control {
            c.send(cmd);
        }
    }

    fn stop(&mut self, _: &crate::workbench::StopTask, _: &mut Window, cx: &mut Context<Self>) {
        if self.running {
            self.send(Cmd::Cancel);
        } else {
            cx.propagate();
        }
    }

    fn history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(conn) = self.connection.clone() else { return };
        let name = self.connection_name(cx).unwrap_or_default();
        let editor = self.editor.clone();
        HistoryDialog::open(
            self.project(cx),
            conn,
            name,
            Rc::new(move |stmt: String, window: &mut Window, cx: &mut App| {
                editor.update(cx, |e, cx| {
                    let text = e.value().to_string();
                    let joined = format!("{text}{}{stmt};", if text.is_empty() { "" } else { "\n\n" });
                    e.set_value(joined, window, cx);
                });
            }),
            window,
            cx,
        );
    }

    fn export(&mut self, format: Format, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(conn), Some(cur)) = (self.connection.clone(), self.results.get(self.active)) else { return };
        let sql = cur.sql.clone();
        let ext = match format {
            Format::Csv => "csv",
            Format::Json => "json",
            Format::Markdown => "md",
        };
        let project = self.project(cx);
        let asked = cx.prompt_for_new_path(&project.root, Some(&format!("resultat.{ext}")));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = asked.await else { return };
            let written = project.db_export(conn, sql, format, path.clone()).await;
            this.update_in(cx, |_, window, cx| match written {
                Ok(n) => drop(dialog::confirm(Confirm { title: tr!("sqlConsole.export_finished").into(), body: Some(tr!("sqlConsole.rows_written_to", n = n, path = path.display().to_string()).into()), confirm_label: tr!("sqlConsole.close").into(), primary: true, ..Default::default() }, window, cx)),
                Err(e) => dialog::fail(e, window, cx),
            })
            .ok();
        })
        .detach();
    }

    // ---- Grid ----

    /// The row order shown (sorted locally, or as read).
    fn order(&mut self) -> Option<Rc<Vec<usize>>> {
        let (sort, s) = (self.grid.sort?, self.results.get(self.active)?);
        if let Some((k, n, o)) = &self.grid.order
            && *k == sort
            && *n == s.rows.len()
        {
            return Some(o.clone());
        }
        let o = Rc::new(sort_order(&s.rows, sort.0, sort.1));
        self.grid.order = Some((sort, s.rows.len(), o.clone()));
        Some(o)
    }

    fn view_rows(&mut self) -> Vec<Row> {
        let order = self.order();
        let Some(s) = self.results.get(self.active) else { return Vec::new() };
        match order {
            Some(o) => o.iter().map(|&i| s.rows[i].clone()).collect(),
            None => s.rows.clone(),
        }
    }

    fn copy_sel(&mut self, sel: Selection, format: CopyFormat, cx: &mut Context<Self>) {
        let rows = self.view_rows();
        let Some(s) = self.results.get(self.active) else { return };
        let refs: Vec<&Row> = rows.iter().collect();
        copy(copy_text(&s.columns, &refs, sel, format, "table"), cx);
    }

    fn pick(&mut self, r: usize, c: usize, shift: bool, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.grid_focus, cx);
        self.grid.sel = Some(match self.grid.sel {
            Some(s) if shift => Selection { r1: r, c1: c, ..s },
            _ => Selection::cell(r, c),
        });
        cx.notify();
    }

    fn cell_menu(&mut self, r: usize, c: usize, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let s = self.grid.sel.filter(|s| s.contains(r, c)).unwrap_or(Selection::cell(r, c));
        self.grid.sel = Some(s);
        let Some(st) = self.results.get(self.active) else { return };
        let ncol = st.columns.len();
        let name = st.columns.get(c).map(|c| c.name.clone()).unwrap_or_default();
        let order = self.order();
        let st = &self.results[self.active];
        let full = order.as_ref().map_or(r, |o| o[r]);
        let cell = st.rows.get(full).and_then(|row| row.get(c)).cloned().unwrap_or(Cell::Null);
        let me = cx.entity().downgrade();
        let item = |label: &'static str, sel: Selection, f: CopyFormat| {
            let me = me.clone();
            Entry::item(label, move |_, cx| drop(me.update(cx, |this, cx| this.copy_sel(sel, f, cx)))).icon(IconName::Copy)
        };
        let row = Selection::whole_row(r, ncol);
        let items = vec![
            item(tr!("resultGrid.copy_value"), s, CopyFormat::Tsv),
            item(tr!("resultGrid.copy_row_as_json"), row, CopyFormat::Json),
            item(tr!("resultGrid.copy_row_as_insert"), row, CopyFormat::Insert),
            item(tr!("resultGrid.copy_selection_as_csv"), s, CopyFormat::Csv),
            Entry::Separator,
            Entry::item(tr!("resultGrid.open_viewer"), move |window, cx| viewer(&name, &cell, window, cx)).icon(IconName::Maximize2),
        ];
        menu::show(items, at, false, window, cx);
        cx.notify();
    }

    fn head_menu(&mut self, c: usize, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(st) = self.results.get(self.active) else { return };
        let name = st.columns[c].name.clone();
        let me = cx.entity().downgrade();
        let set = move |f: Box<dyn Fn(&mut Grid)>| {
            let me = me.clone();
            move |_: &mut Window, cx: &mut App| {
                drop(me.update(cx, |this, cx| {
                    f(&mut this.grid);
                    cx.notify();
                }))
            }
        };
        let mut items = vec![
            Entry::item(tr!("resultGrid.sort_ascending"), set(Box::new(move |g| g.sort = Some((c, true))))).icon(IconName::ArrowDownAZ),
            Entry::item(tr!("resultGrid.sort_descending"), set(Box::new(move |g| g.sort = Some((c, false))))).icon(IconName::ArrowUpAZ),
        ];
        if self.grid.sort.is_some_and(|(col, _)| col == c) {
            items.push(Entry::item(tr!("resultGrid.clear_sort"), set(Box::new(|g| g.sort = None))).icon(IconName::ArrowDownAZ));
        }
        items.push(Entry::item(tr!("resultGrid.copy_name"), move |_, cx| copy(name.clone(), cx)).icon(IconName::Copy));
        items.push(Entry::item(tr!("resultGrid.hide_column"), set(Box::new(move |g| { g.hidden.insert(c); }))).icon(IconName::EyeOff));
        if !self.grid.hidden.is_empty() {
            items.push(Entry::item(tr!("resultGrid.show_all_columns"), set(Box::new(|g| g.hidden.clear()))).icon(IconName::EyeOff));
        }
        menu::show(items, at, false, window, cx);
    }

    fn grid_rows(&mut self, range: Range<usize>, shown: &[usize], widths: &[f32], cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let order = self.order();
        let sel = self.grid.sel.map(Selection::normalize);
        let Some(st) = self.results.get(self.active) else { return Vec::new() };
        range
            .filter_map(|r| {
                let row = st.rows.get(order.as_ref().map_or(r, |o| o[r]))?;
                let cells = shown.iter().map(|&c| {
                    let cell = row.get(c).cloned().unwrap_or(Cell::Null);
                    let on = sel.is_some_and(|s| s.contains(r, c));
                    let text = cell_text(&cell).map(|t| t.split('\n').next().unwrap_or_default().to_string());
                    let numeric = text.as_deref().is_some_and(is_number);
                    div()
                        .id(("cell", r * 4096 + c))
                        .w(px(widths[c]))
                        .h_full()
                        .flex_shrink_0()
                        .px_3()
                        .truncate()
                        .line_height(px(ROW - 1.))
                        .when(on, |s| s.bg(t.accent_muted))
                        .when(numeric, |s| s.text_right())
                        .map(|s| match (&cell, text) {
                            (Cell::Null, _) => s.text_color(theme.muted_foreground.opacity(0.6)).child("NULL"),
                            (Cell::Truncated { len, .. }, Some(t)) => s.child(t).child(div().id(("trunc", r * 4096 + c)).ml_1().text_color(style::tokens(cx).accent_2).child("…").tip(Side::Top, tr!("resultGrid.bytes_truncated", len = *len), None::<&str>)).flex(),
                            (_, Some(t)) => s.text_color(theme.foreground).child(t),
                            _ => s,
                        })
                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, window, cx| this.pick(r, c, e.modifiers.shift, window, cx)))
                        .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, window, cx| this.cell_menu(r, c, e.position, window, cx)))
                });
                Some(h_flex().h(px(ROW)).items_center().border_b_1().border_color(theme.border.opacity(0.4)).text_size(px(12.5)).children(cells).into_any_element())
            })
            .collect()
    }

    fn grid(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let st = &self.results[self.active];
        let (count, empty) = (st.rows.len(), st.rows.is_empty());
        if self.grid.widths.as_ref().is_none_or(|(w, was_empty)| w.len() != st.columns.len() || (*was_empty && !empty)) {
            self.grid.widths = Some((column_widths(&st.columns, &st.rows), empty));
        }
        let widths = self.grid.widths.as_ref().map(|(w, _)| w.clone()).unwrap_or_default();
        let shown: Vec<usize> = (0..st.columns.len()).filter(|c| !self.grid.hidden.contains(c)).collect();
        let total: f32 = shown.iter().map(|&c| widths[c]).sum();
        let sort = self.grid.sort;
        let head = h_flex().h_9().flex_shrink_0().items_center().border_b_1().border_color(theme.border).bg(theme.background).text_size(px(11.)).font_weight(FontWeight::MEDIUM).text_color(theme.muted_foreground).children(shown.iter().map(|&c| {
            let arrow = match sort {
                Some((col, true)) if col == c => " ↑",
                Some((col, false)) if col == c => " ↓",
                _ => "",
            };
            div()
                .id(("head", c))
                .w(px(widths[c]))
                .flex_shrink_0()
                .px_3()
                .truncate()
                .hover(|s| s.text_color(theme.foreground))
                .child(format!("{}{arrow}", st.columns[c].name.to_uppercase()))
                .on_click(cx.listener(move |this, _, window, cx| {
                    window.focus(&this.grid_focus, cx);
                    let n = this.results.get(this.active).map_or(0, |s| s.rows.len());
                    this.grid.sel = Some(Selection::whole_column(c, n));
                    cx.notify();
                }))
                .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, window, cx| this.head_menu(c, e.position, window, cx)))
        }));
        let me = cx.weak_entity();
        let (shown2, widths2) = (shown.clone(), widths.clone());
        let list = uniform_list("sql-grid", count, move |range, _, cx| me.upgrade().map(|v| v.update(cx, |this, cx| this.grid_rows(range, &shown2, &widths2, cx))).unwrap_or_default()).track_scroll(&self.scroll).flex_1();
        div()
            .id("sql-grid-x")
            .key_context("ResultGrid")
            .track_focus(&self.grid_focus)
            .on_action(cx.listener(|this, _: &CopyCells, _, cx| {
                if let Some(s) = this.grid.sel {
                    this.copy_sel(s, CopyFormat::Tsv, cx);
                }
            }))
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_x_scroll()
            .child(v_flex().h_full().w(px(total)).min_w_full().child(head).child(list))
            .child(gpui_kit::component::scroll::Scrollbar::vertical(&self.scroll))
            .into_any_element()
    }
}

/// `confirmBody`: each statement in a fixed font, why it needs a confirmation, the connection and the « production » mark.
// shortcut: the reasons are one muted note under the statements (the Tauri box puts each one, red, under its statement).
fn confirm_of(list: &[ConfirmStmt]) -> Confirm {
    let mut body = tr!("confirmStatement.connection_named", name = list.first().map_or("", |s| s.connection.as_str())).to_string();
    if list.iter().any(|s| s.production) {
        body.push_str("  · PRODUCTION");
    }
    Confirm {
        title: tr!("sqlConsole.run_this_statement").into(),
        body: Some(body),
        code: Some(list.iter().map(|s| s.text.as_str()).collect::<Vec<_>>().join("\n\n")),
        note: Some(list.iter().map(|s| s.reason.as_str()).collect::<Vec<_>>().join("\n")),
        confirm_label: tr!("sqlConsole.run").into(),
        ..Default::default()
    }
}

/// « Ouvrir la visionneuse »: the whole value (a JSON document indented).
fn viewer(name: &str, cell: &Cell, window: &mut Window, cx: &mut App) {
    let raw = cell_text(cell);
    let mut shown = raw.unwrap_or("NULL").to_string();
    if let Some(r) = raw.filter(|r| r.trim_start().starts_with(['[', '{']))
        && let Ok(v) = serde_json::from_str::<serde_json::Value>(r)
    {
        shown = serde_json::to_string_pretty(&v).unwrap_or(shown);
    }
    if let Cell::Truncated { len, .. } = cell {
        shown.push_str(&tr!("resultGrid.bytes_truncated_2", len = *len));
    }
    drop(dialog::confirm(Confirm { title: name.to_string(), code: Some(shown), confirm_label: tr!("resultGrid.close").into(), primary: true, ..Default::default() }, window, cx));
}

fn summary(s: &Stmt) -> String {
    match &s.state {
        QueryState::Done { rows, affected, duration_ms } => match affected {
            Some(a) if s.columns.is_empty() => tr!("sqlConsole.rows_changed_ms", affected = a, durationMs = duration_ms).to_string(),
            _ => tr!("sqlConsole.rows_ms", rows = rows, ms = duration_ms).to_string(),
        },
        QueryState::Paused { rows } => tr!("sqlConsole.rows_loaded_paused", rows = rows).to_string(),
        QueryState::Cancelled => tr!("sqlConsole.cancelled_rows_read", length = s.rows.len()).to_string(),
        QueryState::Failed { .. } => tr!("sqlConsole.error").to_string(),
        QueryState::Running => tr!("sqlConsole.running").to_string(),
    }
}

/// `flex-[n]` (`flex: n 1 0%`).
fn grow(mut d: Div, n: f32) -> Div {
    let s = d.style();
    (s.flex_grow, s.flex_shrink, s.flex_basis) = (Some(n), Some(1.), Some(relative(0.).into()));
    d
}

impl EventEmitter<PanelEvent> for SqlConsole {}

impl Focusable for SqlConsole {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BasePanel for SqlConsole {
    fn panel_name(&self) -> &'static str {
        "sqlConsole"
    }

    fn dump(&self, _: &App) -> PanelState {
        PanelState { panel_name: "sqlConsole".into(), children: Vec::new(), info: PanelInfo::Panel(serde_json::json!({ "console": self.id })) }
    }
}

impl Panel for SqlConsole {
    fn title(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = match self.connection_name(cx) {
            Some(name) => tr!("rs.app.db.console_of", name = name.as_str()).to_string(),
            None => tr!("rs.app.db.sql_console").to_string(),
        };
        h_flex().gap_2().child(icon(IconName::Database, 14.).flex_shrink_0()).child(title)
    }
}

impl Render for SqlConsole {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let db = self.db.read(cx);
        let profile = self.connection.as_ref().and_then(|c| db.profile(c)).cloned();
        let on = self.connection.as_ref().is_some_and(|c| db.list.connected.contains(c));
        let me = cx.entity().downgrade();
        let conn_items: Vec<Entry> = db
            .list
            .profiles
            .iter()
            .filter(|p| p.engine != Engine::Redis)
            .map(|p| {
                let (me, id) = (me.clone(), p.id.clone());
                Entry::item(p.name.clone(), move |_, cx| drop(me.update(cx, |this, cx| this.choose(id.clone(), cx))))
            })
            .collect();
        let conn_items = if conn_items.is_empty() { vec![Entry::item(tr!("sqlConsole.no_sql_connection"), |_, _| {}).disabled(true)] } else { conn_items };
        let pill = h_flex()
            .id("sql-conn")
            .h_7()
            .items_center()
            .gap(px(6.))
            .rounded_full()
            .border_1()
            .border_color(theme.border)
            .px_3()
            .text_size(px(12.))
            .hover(|s| s.bg(theme.list_hover))
            .child(div().size_2().rounded_full().bg(if on { theme.primary } else { theme.muted_foreground.opacity(0.6) }))
            .child(profile.as_ref().map_or_else(|| tr!("sqlConsole.choose_a_connection").to_string(), |p| p.name.clone()))
            .child(icon(IconName::ChevronDown, 13.));
        let more = {
            let me = me.clone();
            let item = move |label: &'static str, mode: Mode| {
                let me = me.clone();
                Entry::item(label, move |window, cx| drop(me.update(cx, |this, cx| this.run(mode, window, cx))))
            };
            let items = vec![item(tr!("sqlConsole.run_the_whole_script"), Mode::All), item(tr!("sqlConsole.explain"), Mode::Explain), item(tr!("sqlConsole.explain_and_analyze_runs_the"), Mode::Analyze)];
            let (hover, fg) = (theme.list_hover, theme.foreground);
            let trigger = h_flex().id("sql-more").h_8().w_7().items_center().justify_center().rounded(px(6.)).text_color(theme.muted_foreground).hover(move |s| s.bg(hover).text_color(fg)).tip(Side::Bottom, tr!("sqlConsole.more_run_actions"), None::<&str>).child(icon(IconName::ChevronDown, 14.));
            menu::dropdown(trigger, true, move |_, _| items.clone())
        };
        let has_conn = self.connection.is_some();
        let run = h_flex()
            .id("sql-run")
            .h_9()
            .px_4()
            .gap_2()
            .items_center()
            .rounded(px(8.))
            .bg(theme.primary)
            .text_color(theme.title_bar)
            .text_size(px(14.))
            .font_weight(FontWeight::MEDIUM)
            .hover(|s| s.bg(theme.primary_hover))
            .when(!has_conn, |s| s.opacity(0.5))
            .tip(Side::Bottom, tr!("sqlConsole.run_statement"), None::<&str>)
            .child(icon(IconName::Play, 13.))
            .child(tr!("sqlConsole.run"))
            .child(keys(&crate::keymap::label("sqlRun"), cx))
            .on_click(cx.listener(|this, _, window, cx| this.run(Mode::Statement, window, cx)));
        let toolbar = h_flex()
            .h_11()
            .flex_shrink_0()
            .items_center()
            .gap_2()
            .border_b_1()
            .border_color(theme.border)
            .px_3()
            .child(menu::dropdown(pill, false, move |_, _| conn_items.clone()))
            .child(div().flex_1())
            .when(self.running, |s| {
                s.child(
                    crate::ui::button("sql-stop", tr!("sqlConsole.stop"), crate::ui::Variant::Secondary, false, cx)
                        .child(icon(IconName::Square, 13.))
                        .flex_row_reverse()
                        .tip(Side::Bottom, tr!("sqlConsole.stop_query"), Some(crate::keymap::label("stopTask")))
                        .on_click(cx.listener(|this, _, _, _| this.send(Cmd::Cancel))),
                )
            })
            .child(more)
            .child(run);
        let editor = div().min_h(px(120.)).overflow_hidden().child(Editor::new(&self.editor).appearance(false).size_full().text_size(px(12.5)).line_height(px(21.)));

        let current = self.results.get(self.active);
        let paused = current.is_some_and(|s| matches!(s.state, QueryState::Paused { .. }));
        let can_export = current.is_some_and(|s| !s.columns.is_empty());
        let link = |id: &'static str, label: String| {
            let (fg, muted) = (theme.foreground, theme.muted_foreground);
            h_flex().id(id).gap_1().items_center().text_color(muted).hover(move |s| s.text_color(fg)).child(label)
        };
        let export = {
            let me = me.clone();
            let item = move |label: &'static str, f: Format| {
                let me = me.clone();
                Entry::item(label, move |window, cx| drop(me.update(cx, |this, cx| this.export(f, window, cx))))
            };
            let items = vec![item("CSV", Format::Csv), item("JSON", Format::Json), item("Markdown", Format::Markdown)];
            let trigger = link("sql-export", tr!("sqlConsole.export").into()).child(icon(IconName::Download, 13.)).flex_row_reverse().when(!can_export, |s| s.opacity(0.5));
            if can_export { menu::dropdown(trigger, true, move |_, _| items.clone()) } else { div().child(trigger) }
        };
        let header = h_flex()
            .h_10()
            .flex_shrink_0()
            .items_center()
            .gap_3()
            .px_3()
            .text_size(px(12.))
            .text_color(theme.muted_foreground)
            .child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(theme.foreground).child(tr!("sqlConsole.results")))
            .children(current.map(summary))
            .child(div().flex_1())
            .when(paused, |s| {
                s.child(link("sql-more-rows", tr!("sqlConsole.load_more").into()).on_click(cx.listener(|this, _, _, _| this.send(Cmd::More(PAGE))))).child(link("sql-all-rows", tr!("sqlConsole.load_all").into()).on_click(cx.listener(|this, _, _, _| this.send(Cmd::All))))
            })
            .child(link("sql-history", tr!("sqlConsole.history").into()).child(svg().path("brand/history.svg").size(px(13.)).text_color(theme.muted_foreground)).flex_row_reverse().when(!has_conn, |s| s.opacity(0.5)).on_click(cx.listener(|this, _, window, cx| this.history(window, cx))))
            .child(export);
        let mut results = grow(v_flex().min_h(px(120.)).border_t_1().border_color(theme.border), 3.).child(header);
        if self.results.len() > 1 {
            results = results.child(h_flex().flex_shrink_0().gap_1().px(px(10.)).pb(px(6.)).children(self.results.iter().enumerate().map(|(i, s)| {
                let on = i == self.active;
                div()
                    .id(("sql-tab", i))
                    .max_w(px(200.))
                    .truncate()
                    .rounded(px(6.))
                    .px(px(10.))
                    .py_1()
                    .font_family("JetBrains Mono")
                    .text_size(px(11.5))
                    .map(|d| if on { d.bg(t.accent_muted).text_color(theme.primary) } else { d.text_color(theme.muted_foreground).hover(|s| s.text_color(theme.foreground)) })
                    .child(format!("{} · {}", i + 1, s.sql.split_whitespace().collect::<Vec<_>>().join(" ")))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.active = i;
                        this.grid = Grid::default();
                        cx.notify();
                    }))
            })));
        }
        let muted = |text: String| div().m_3().text_size(px(12.5)).text_color(theme.muted_foreground).child(text);
        match self.results.get(self.active) {
            None => results = results.child(muted(tr!("sqlConsole.run_a_statement_to_see").into())),
            Some(s) => match &s.state {
                QueryState::Failed { message, position } => results = results.child(div().m_3().text_size(px(12.5)).text_color(theme.danger).child(format!("{message}{}", where_in(&s.sql, *position)))),
                QueryState::Done { affected, .. } if s.columns.is_empty() => {
                    let changed = affected.map(|a| tr!("sqlConsole.rows_changed", affected = a).to_string()).unwrap_or_default();
                    results = results.child(muted(format!("{}{changed}.", tr!("sqlConsole.statement_executed"))));
                }
                _ if !s.columns.is_empty() => results = results.child(self.grid(cx)),
                _ => {}
            },
        }
        v_flex()
            .size_full()
            .min_h_0()
            .bg(theme.background)
            .key_context("SqlConsole")
            .track_focus(&self.focus)
            .capture_action(cx.listener(|this, a: &gpui_kit::component::input::Enter, window, cx| {
                if a.secondary {
                    this.run(Mode::Statement, window, cx);
                    cx.stop_propagation();
                }
            }))
            .on_action(cx.listener(|this, _: &RunAll, window, cx| this.run(Mode::All, window, cx)))
            .on_action(cx.listener(Self::stop))
            .child(toolbar)
            .child(grow(editor, 2.))
            .when_some(self.error.clone(), |s, e| s.child(div().flex_shrink_0().border_t_1().border_color(theme.border).px_3().py_2().text_size(px(12.)).text_color(theme.danger).child(e)))
            .child(results)
    }
}
