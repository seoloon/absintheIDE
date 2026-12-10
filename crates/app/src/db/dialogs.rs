//! The databases' dialogs: « Historique » (`HistoryDialog.tsx`), the Redis command line (`RedisConsole.tsx`), « Créer une
//! base de test » (`CreateTestDbDialog.tsx`) and the `.env` preview that follows it (`EnvPreview.tsx`).
use std::rc::Rc;

use absinthe_db::history::Entry as HistoryEntry;
use absinthe_db::profile::Profile;
use absinthe_db::redis_kv::Resp;
use absinthe_docker::provision::DbEngine;
use absinthe_i18n::tr;
use futures::StreamExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::model::engine_label;
use super::{copy, labelled, labelled_select, select, spinner, DbView};
use crate::shell::db::{provision_plan, EnvDiff, ProvisionIn, RedisReply};
use crate::shell::Project;
use crate::style;
use crate::ui::dialog::{self, Answer, Confirm};
use crate::ui::menu::Entry;
use crate::ui::{button, icon_button, modal, Side, Tipped as _, Variant};

fn title(text: String) -> Div {
    div().text_size(px(16.)).line_height(px(24.)).font_weight(FontWeight::SEMIBOLD).child(text)
}

fn field(window: &mut Window, cx: &mut App, value: &str) -> Entity<InputState> {
    let value = value.to_string();
    cx.new(|cx| InputState::new(window, cx).default_value(value))
}

pub type Insert = Rc<dyn Fn(String, &mut Window, &mut App)>;

/// « Historique »: what ran on this connection, newest first, searchable; a line goes back into the console or to the
/// clipboard.
pub struct HistoryDialog {
    project: Project,
    connection: String,
    name: String,
    search: Entity<InputState>,
    list: Option<Vec<HistoryEntry>>,
    insert: Insert,
    _sub: Subscription,
}

impl HistoryDialog {
    pub fn open(project: Project, connection: String, name: String, insert: Insert, window: &mut Window, cx: &mut App) {
        let view = cx.new(|cx| {
            let search = cx.new(|cx| InputState::new(window, cx));
            let sub = cx.subscribe(&search, |this: &mut Self, _, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    this.load(cx);
                }
            });
            let mut d = HistoryDialog { project, connection, name, search, list: None, insert, _sub: sub };
            d.load(cx);
            d
        });
        let search = view.read(cx).search.clone();
        modal::open(view.into(), 680. + 32., 16., window, cx);
        search.update(cx, |i, cx| i.focus(window, cx));
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let reading = self.project.db_history(self.connection.clone(), self.search.read(cx).value().to_string());
        cx.spawn(async move |this, cx| {
            let r = reading.await;
            this.update(cx, |this, cx| {
                this.list = Some(r.unwrap_or_default());
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Render for HistoryDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let mut list = v_flex().id("db-history-list").flex_1().min_h_0().overflow_y_scroll().rounded(px(6.)).border_1().border_color(theme.border);
        match &self.list {
            Some(l) if l.is_empty() => list = list.child(div().p_3().text_size(px(12.)).text_color(theme.muted_foreground).child(tr!("historyDialog.no_statement"))),
            Some(l) => {
                for (i, h) in l.iter().enumerate() {
                    // `toLocaleString(language)`: the local time, as each language writes it.
                    let format = if absinthe_i18n::language() == "fr" { "%d/%m/%Y %H:%M:%S" } else { "%-m/%-d/%Y, %-I:%M:%S %p" };
                    let when = jiff::Timestamp::from_second(h.at).map(|t| t.to_zoned(jiff::tz::TimeZone::system()).strftime(format).to_string()).unwrap_or_default();
                    let rows = h.rows.map(|r| tr!("historyDialog.rows", rows = r).to_string()).unwrap_or_default();
                    let (back, copied) = (h.stmt.clone(), h.stmt.clone());
                    let insert = self.insert.clone();
                    list = list.child(
                        h_flex()
                            .items_start()
                            .gap_2()
                            .border_b_1()
                            .border_color(theme.border.opacity(0.5))
                            .px_3()
                            .py_2()
                            .child(
                                v_flex()
                                    .min_w_0()
                                    .flex_1()
                                    .child(div().max_h(px(96.)).overflow_hidden().font_family("JetBrains Mono").text_size(px(12.)).child(h.stmt.clone()))
                                    .child(div().text_size(px(11.)).text_color(theme.muted_foreground).child(format!("{when} · {}{rows} · {} ms", h.status, h.duration_ms))),
                            )
                            .child(icon_button(("db-h-back", i), IconName::CornerDownLeft, 32., 14., cx).tip(Side::Top, tr!("historyDialog.put_back_in_the_console"), None::<&str>).on_click(move |_, window, cx| {
                                insert(back.clone(), window, cx);
                                modal::close(window, cx);
                            }))
                            .child(icon_button(("db-h-copy", i), IconName::Copy, 32., 14., cx).tip(Side::Top, tr!("historyDialog.copy"), None::<&str>).on_click(move |_, _, cx| copy(copied.clone(), cx))),
                    );
                }
            }
            None => {}
        }
        v_flex()
            .h(window.viewport_size().height * 0.7)
            .p_6()
            .gap_3()
            .child(title(format!("{} {}", tr!("historyDialog.history"), self.name)))
            .child(labelled(tr!("historyDialog.search"), &self.search, false, window, cx))
            .child(list)
    }
}

fn resp_text(r: &Resp) -> String {
    match r {
        Resp::Nil => "(nil)".into(),
        Resp::Int { value } => value.to_string(),
        Resp::Text { text } => text.clone(),
        Resp::Error { message } => message.clone(),
        Resp::Array { items } => items.iter().map(resp_text).collect::<Vec<_>>().join("\n"),
    }
}

/// A Redis command line: what is typed is sent as it is (`KEYS` is refused, `FLUSHALL` and the like ask first).
pub struct RedisConsole {
    project: Project,
    id: String,
    name: String,
    line: Entity<InputState>,
    log: Vec<(String, String, bool)>,
    _sub: Subscription,
}

impl RedisConsole {
    pub fn open(project: Project, id: String, name: String, window: &mut Window, cx: &mut App) {
        let view = cx.new(|cx| {
            let line = cx.new(|cx| InputState::new(window, cx));
            let sub = cx.subscribe_in(&line, window, |this: &mut Self, _, ev: &InputEvent, window, cx| {
                if matches!(ev, InputEvent::PressEnter { .. }) {
                    this.run(window, cx);
                }
            });
            RedisConsole { project, id, name, line, log: Vec::new(), _sub: sub }
        });
        let line = view.read(cx).line.clone();
        modal::open(view.into(), 640. + 32., 16., window, cx);
        line.update(cx, |i, cx| i.focus(window, cx));
    }

    fn run(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let cmd = self.line.read(cx).value().trim().to_string();
        if cmd.is_empty() {
            return;
        }
        self.line.update(cx, |l, cx| l.set_value("", window, cx));
        let (project, id) = (self.project.clone(), self.id.clone());
        cx.spawn_in(window, async move |this, cx| {
            let mut reply = project.redis_command(id.clone(), cmd.clone(), false).await;
            if let Ok(RedisReply::Confirm { reason }) = &reply {
                let ask = Confirm { title: tr!("redisConsole.run_this_command").into(), code: Some(cmd.clone()), note: Some(reason.clone()), confirm_label: tr!("redisConsole.run").into(), ..Default::default() };
                let Ok(asked) = this.update_in(cx, |_, window, cx| dialog::confirm(ask, window, cx)) else { return };
                if asked.await != Ok(Answer::Yes) {
                    reply = Err(tr!("redisConsole.cancelled").into());
                } else {
                    reply = project.redis_command(id, cmd.clone(), true).await;
                }
            }
            let entry = match reply {
                Ok(RedisReply::Result(r)) => (cmd, resp_text(&r), !matches!(r, Resp::Error { .. })),
                Ok(RedisReply::Confirm { .. }) => return,
                Err(e) => (cmd, e, false),
            };
            this.update(cx, |this, cx| {
                this.log.push(entry);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Render for RedisConsole {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let mut log = v_flex().id("redis-log").flex_1().min_h_0().overflow_y_scroll().rounded(px(6.)).border_1().border_color(theme.border).bg(theme.background).p_2().font_family("JetBrains Mono").text_size(px(12.));
        if self.log.is_empty() {
            log = log.child(div().text_color(theme.muted_foreground).child(tr!("redisConsole.type_a_command_for_example")));
        }
        for (cmd, out, ok) in &self.log {
            log = log.child(div().text_color(theme.primary).child(format!("> {cmd}"))).child(div().text_color(if *ok { theme.foreground } else { theme.danger }).child(out.clone()));
        }
        v_flex()
            .h(window.viewport_size().height * 0.6)
            .p_6()
            .gap_3()
            .child(title(format!("{} {}", tr!("redisConsole.redis_console"), self.name)))
            .child(log)
            .child(h_flex().items_end().gap_2().child(labelled(tr!("redisConsole.command"), &self.line, true, window, cx).flex_1()).child(button("redis-send", tr!("redisConsole.send"), Variant::Primary, false, cx).on_click(cx.listener(|this, _, window, cx| this.run(window, cx)))))
    }
}

const TEST_ENGINES: [(DbEngine, absinthe_db::profile::Engine, &str); 4] = [
    (DbEngine::Postgres, absinthe_db::profile::Engine::Postgres, "17-alpine"),
    (DbEngine::MySql, absinthe_db::profile::Engine::Mysql, "8.4"),
    (DbEngine::MariaDb, absinthe_db::profile::Engine::Mariadb, "11"),
    (DbEngine::Redis, absinthe_db::profile::Engine::Redis, "7-alpine"),
];

/// « Créer une base de test »: a Docker container for this project, added as a connection; then the variable it can
/// write to the project's `.env`, shown as a diff first.
pub struct CreateTestDb {
    view: Entity<DbView>,
    engine: usize,
    persistent: bool,
    version: Entity<InputState>,
    name: Entity<InputState>,
    variable: Entity<InputState>,
    plan: Result<String, String>,
    steps: Vec<String>,
    busy: bool,
    error: Option<String>,
}

impl CreateTestDb {
    pub fn open(view: Entity<DbView>, window: &mut Window, cx: &mut App) {
        let dialog = cx.new(|cx| {
            let (version, name, variable) = (field(window, cx, TEST_ENGINES[0].2), field(window, cx, "test"), field(window, cx, "DATABASE_URL"));
            for i in [&version, &name, &variable] {
                cx.observe(i, |this: &mut Self, _, cx| this.replan(cx)).detach();
            }
            let mut d = CreateTestDb { view, engine: 0, persistent: false, version, name, variable, plan: Err(String::new()), steps: Vec::new(), busy: false, error: None };
            d.replan(cx);
            d
        });
        let name = dialog.read(cx).name.clone();
        modal::open(dialog.into(), 520. + 32., 16., window, cx);
        name.update(cx, |i, cx| i.focus(window, cx));
    }

    fn spec(&self, cx: &App) -> ProvisionIn {
        ProvisionIn { engine: TEST_ENGINES[self.engine].0, version: self.version.read(cx).value().to_string(), name: self.name.read(cx).value().to_string(), persistent: self.persistent }
    }

    fn replan(&mut self, cx: &mut Context<Self>) {
        self.plan = provision_plan(&self.spec(cx));
        if !self.busy {
            self.error = self.plan.as_ref().err().filter(|e| !e.is_empty()).cloned();
        }
        cx.notify();
    }

    fn set_engine(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.engine = i;
        self.version.update(cx, |v, cx| v.set_value(TEST_ENGINES[i].2, window, cx));
        self.replan(cx);
    }

    fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let spec = self.spec(cx);
        if self.busy || self.plan.is_err() || spec.name.trim().is_empty() {
            return;
        }
        (self.busy, self.error) = (true, None);
        let (tx, mut rx) = futures::channel::mpsc::unbounded();
        let creating = self.view.read(cx).project.db_provision(spec.clone(), tx);
        let variable = if TEST_ENGINES[self.engine].0 == DbEngine::Redis { "REDIS_URL".to_string() } else { self.variable.read(cx).value().to_string() };
        cx.spawn_in(window, async move |this, cx| {
            while let Some(step) = rx.next().await {
                let alive = this.update(cx, |this, cx| {
                    this.steps.push(step);
                    let n = this.steps.len();
                    this.steps.drain(..n.saturating_sub(5));
                    cx.notify();
                });
                if alive.is_err() {
                    return;
                }
            }
            let r = creating.await;
            this.update_in(cx, |this, window, cx| match r {
                Ok(p) => {
                    modal::close(window, cx);
                    this.view.update(cx, |v, cx| v.reload(cx));
                    EnvPreview::open(this.view.read(cx).project.clone(), p, variable.clone(), window, cx);
                }
                Err(e) => {
                    (this.error, this.busy) = (Some(e), false);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }
}

/// A radio button (cscl-ui's look: 16 px ring, the accent dot when chosen).
fn radio(id: &'static str, on: bool, label: String, note: String, cx: &App) -> Stateful<Div> {
    let theme = cx.theme();
    h_flex()
        .id(id)
        .items_center()
        .gap_2()
        .child(div().size_4().flex_shrink_0().flex().items_center().justify_center().rounded_full().border(px(1.5)).border_color(if on { theme.primary } else { theme.muted_foreground }).when(on, |s| s.child(div().size_2().rounded_full().bg(theme.primary))))
        .child(h_flex().flex_wrap().gap_1().child(label).child(div().text_color(theme.muted_foreground).child(note)))
}

impl Render for CreateTestDb {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let me = cx.entity().downgrade();
        let engines = (0..TEST_ENGINES.len())
            .map(|i| {
                let me = me.clone();
                Entry::item(engine_label(TEST_ENGINES[i].1), move |window, cx| drop(me.update(cx, |this, cx| this.set_engine(i, window, cx))))
            })
            .collect();
        let ready = !self.busy && self.plan.is_ok() && !self.name.read(cx).value().trim().is_empty();
        v_flex()
            .p_6()
            .gap_3()
            .child(title(tr!("createTestDbDialog.create_a_test_database").into()))
            .child(h_flex().gap_3().items_end().child(labelled_select(tr!("createTestDbDialog.engine"), select("db-test-engine", engine_label(TEST_ENGINES[self.engine].1), engines, cx), cx).w(px(140.))).child(labelled(tr!("createTestDbDialog.image_version"), &self.version, true, window, cx).flex_1()))
            .child(labelled(tr!("createTestDbDialog.name"), &self.name, false, window, cx))
            .child(
                v_flex()
                    .gap(px(6.))
                    .text_size(px(13.))
                    .child(radio("db-test-temp", !self.persistent, tr!("createTestDbDialog.temporary").into(), tr!("createTestDbDialog.deleted_when_the_project_closes").into(), cx).on_click(cx.listener(|this, _, _, cx| {
                        this.persistent = false;
                        this.replan(cx);
                    })))
                    .child(radio("db-test-keep", self.persistent, tr!("createTestDbDialog.persistent").into(), tr!("createTestDbDialog.keeps_its_data_in_a").into(), cx).on_click(cx.listener(|this, _, _, cx| {
                        this.persistent = true;
                        this.replan(cx);
                    }))),
            )
            .child(labelled(tr!("createTestDbDialog.variable_to_write_in_env"), &self.variable, true, window, cx))
            .when_some(self.plan.as_ref().ok(), |s, plan| s.child(div().rounded(px(6.)).bg(t.surface_raised).px_3().py_2().text_size(px(12.)).text_color(theme.muted_foreground).child(plan.clone())))
            .when(!self.steps.is_empty(), |s| s.child(div().max_h(px(96.)).overflow_hidden().font_family("JetBrains Mono").text_size(px(11.)).text_color(theme.muted_foreground).child(self.steps.join("\n"))))
            .when_some(self.error.clone(), |s, e| s.child(div().text_size(px(12.)).text_color(theme.danger).child(e)))
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .pt_1()
                    .child(button("db-test-cancel", tr!("createTestDbDialog.cancel"), Variant::Secondary, false, cx).when(self.busy, |b| b.opacity(0.5)).on_click(cx.listener(|this, _, window, cx| {
                        if !this.busy {
                            modal::close(window, cx);
                        }
                    })))
                    .child(button("db-test-create", tr!("createTestDbDialog.create"), Variant::Primary, false, cx).when(self.busy, |b| b.child(spinner("db-test-spin")).flex_row_reverse()).when(!ready, |b| b.opacity(0.5)).on_click(cx.listener(|this, _, window, cx| this.create(window, cx)))),
            )
    }
}

/// `://user:secret@` → `://user:••••@`, for the preview.
fn mask(line: &str) -> String {
    let Some(at) = line.find("://") else { return line.to_string() };
    let rest = &line[at + 3..];
    let Some(colon) = rest.find(|c: char| c == ':' || c == '/' || c == '@' || c.is_whitespace()).filter(|&i| rest[i..].starts_with(':')) else { return line.to_string() };
    let after = &rest[colon + 1..];
    match after.find(|c: char| c == '@' || c.is_whitespace()).filter(|&i| after[i..].starts_with('@')) {
        Some(end) => format!("{}{}••••{}", &line[..at + 3], &rest[..=colon], &after[end..]),
        None => line.to_string(),
    }
}

/// What writing the new connection's address to the project's `.env` would change, shown before anything is written.
pub struct EnvPreview {
    project: Project,
    profile: Profile,
    file: Entity<InputState>,
    variable: Entity<InputState>,
    url: Option<String>,
    diff: Option<EnvDiff>,
}

impl EnvPreview {
    pub fn open(project: Project, profile: Profile, variable: String, window: &mut Window, cx: &mut App) {
        let view = cx.new(|cx| {
            let (file, variable) = (field(window, cx, ".env"), field(window, cx, &variable));
            for i in [&file, &variable] {
                cx.observe(i, |this: &mut Self, _, cx| this.preview(cx)).detach();
            }
            let reading = project.db_connection_url(profile.id.clone());
            cx.spawn(async move |this, cx| {
                let url = reading.await;
                this.update(cx, |this, cx| {
                    this.url = url.ok();
                    this.preview(cx);
                })
                .ok();
            })
            .detach();
            EnvPreview { project, profile, file, variable, url: None, diff: None }
        });
        modal::open(view.into(), 560. + 32., 16., window, cx);
    }

    fn preview(&mut self, cx: &mut Context<Self>) {
        let Some(url) = self.url.clone() else { return };
        let previewing = self.project.env_preview(self.file.read(cx).value().to_string(), self.variable.read(cx).value().to_string(), url);
        cx.spawn(async move |this, cx| {
            let r = previewing.await;
            this.update(cx, |this, cx| {
                this.diff = r.ok();
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(url), true) = (self.url.clone(), self.diff.is_some()) else { return };
        let writing = self.project.env_apply(self.file.read(cx).value().to_string(), self.variable.read(cx).value().to_string(), url);
        cx.spawn_in(window, async move |this, cx| {
            let r = writing.await;
            this.update_in(cx, |_, window, cx| match r {
                Ok(()) => modal::close(window, cx),
                Err(e) => dialog::fail(e, window, cx),
            })
            .ok();
        })
        .detach();
    }
}

impl Render for EnvPreview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let file = self.file.read(cx).value().to_string();
        let mut lines = v_flex().id("env-diff").max_h(px(192.)).overflow_y_scroll().rounded(px(6.)).border_1().border_color(theme.border).bg(t.surface_raised).px_3().py_2().font_family("JetBrains Mono").text_size(px(12.));
        if let Some(d) = &self.diff {
            let old: std::collections::HashSet<&str> = d.before.as_deref().unwrap_or_default().split('\n').collect();
            for l in d.after.split('\n') {
                let same = old.contains(l);
                lines = lines.child(div().text_color(if same { theme.muted_foreground } else { theme.primary }).child(format!("{}{}", if same { "  " } else { "+ " }, mask(l))));
            }
        }
        let not_ignored = self.diff.as_ref().is_some_and(|d| d.ignored == Some(false));
        let replaced = self.diff.as_ref().is_some_and(|d| d.replaced);
        v_flex()
            .p_6()
            .gap_3()
            .child(title(tr!("envPreview.connection_ready", name = self.profile.name.as_str()).to_string()))
            .child(div().text_size(px(12.5)).text_color(theme.muted_foreground).child(tr!("envPreview.the_connection_is_added_write")))
            .child(h_flex().gap_3().child(labelled(tr!("envPreview.file"), &self.file, true, window, cx).w_40()).child(labelled("Variable", &self.variable, true, window, cx).flex_1()))
            .when(not_ignored, |s| {
                s.child(
                    h_flex()
                        .flex_wrap()
                        .gap_1()
                        .rounded(px(6.))
                        .border_1()
                        .border_color(t.accent_2.opacity(0.5))
                        .px_3()
                        .py_2()
                        .text_size(px(12.))
                        .text_color(t.accent_2)
                        .child(tr!("envPreview.this_file_is_not_ignored"))
                        .when(file == ".env", |s| {
                            s.child(div().id("env-local").underline().child(tr!("envPreview.use_env_local")).on_click(cx.listener(|this, _, window, cx| this.file.update(cx, |f, cx| f.set_value(".env.local", window, cx)))))
                        }),
                )
            })
            .child(lines)
            .when(replaced, |s| s.child(div().text_size(px(12.)).text_color(theme.muted_foreground).child(tr!("envPreview.the_variable_already_exists_its"))))
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .child(button("env-skip", tr!("envPreview.do_not_write"), Variant::Secondary, false, cx).on_click(|_, window, cx| modal::close(window, cx)))
                    .child(button("env-write", format!("{} {file}", tr!("envPreview.write_to")), Variant::Primary, false, cx).when(self.diff.is_none(), |b| b.opacity(0.5)).on_click(cx.listener(|this, _, window, cx| this.apply(window, cx)))),
            )
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: it brings GPUI's own `test` attribute.
    use super::mask;

    #[test]
    fn the_password_of_an_address_is_masked() {
        assert_eq!(mask("DATABASE_URL=postgresql://test:abc123@127.0.0.1:5432/test"), "DATABASE_URL=postgresql://test:••••@127.0.0.1:5432/test");
        assert_eq!(mask("REDIS_URL=redis://127.0.0.1:6379"), "REDIS_URL=redis://127.0.0.1:6379");
        assert_eq!(mask("A=b"), "A=b");
    }
}
