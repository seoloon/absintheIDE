//! « Nouvelle connexion » / « Modifier » (`ConnectionDialog.tsx`): the form, « Coller une URL » and « Tester ».
use absinthe_db::profile::{Engine, Profile, SslMode};
use absinthe_i18n::tr;
use gpui_kit::component::input::InputState;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::model::{engine_label, engine_port, ENGINES};
use super::{labelled, labelled_select, select, spinner, DbView};
use crate::ui::menu::Entry;
use crate::ui::{button, checkbox, modal, switch, Variant};

fn ssl_label(s: SslMode) -> &'static str {
    match s {
        SslMode::Prefer => tr!("connectionDialog.encrypt_if_possible"),
        SslMode::Require => tr!("connectionDialog.encrypt_without_verifying_the_server"),
        SslMode::VerifyFull => tr!("connectionDialog.encrypt_and_verify_the_server"),
        SslMode::Disable => tr!("connectionDialog.no_encryption"),
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Busy {
    Test,
    Save,
}

pub struct ConnectionDialog {
    view: Entity<DbView>,
    /// What the form does not show (id, container, colour…) and its choices.
    p: Profile,
    editing: bool,
    has_secret: bool,
    url: Entity<InputState>,
    name: Entity<InputState>,
    path: Entity<InputState>,
    host: Entity<InputState>,
    port: Entity<InputState>,
    database: Entity<InputState>,
    user: Entity<InputState>,
    password: Entity<InputState>,
    forget: bool,
    busy: Option<Busy>,
    message: Option<(bool, String)>,
}

impl ConnectionDialog {
    /// `initial`: the connection to edit, or a suggestion to add (its id empty); `None`: a blank form.
    pub fn open(view: Entity<DbView>, initial: Option<Profile>, has_secret: bool, window: &mut Window, cx: &mut App) {
        let editing = initial.as_ref().is_some_and(|p| !p.id.is_empty());
        let p = initial.unwrap_or_else(|| {
            let mut p = Profile::new("", "", Engine::Postgres);
            (p.host, p.port) = (Some("localhost".into()), engine_port(Engine::Postgres));
            p
        });
        let dialog = cx.new(|cx| {
            let mut field = |value: String, placeholder: Option<&str>, cx: &mut Context<Self>| {
                let input = cx.new(|cx| {
                    let i = InputState::new(window, cx).default_value(value);
                    match placeholder {
                        Some(ph) => i.placeholder(ph.to_string()),
                        None => i,
                    }
                });
                cx.observe(&input, |_, _, cx| cx.notify()).detach();
                input
            };
            let url = field(String::new(), Some(tr!("connectionDialog.postgres_user_host_5432_database")), cx);
            let name = field(p.name.clone(), None, cx);
            let path = field(p.path.as_ref().map(|x| x.display().to_string()).unwrap_or_default(), None, cx);
            let host = field(p.host.clone().unwrap_or_default(), None, cx);
            let port = field(p.port.map(|x| x.to_string()).unwrap_or_default(), None, cx);
            let db = if p.engine == Engine::Redis { p.redis_db.map(|n| n.to_string()) } else { p.database.clone() };
            let database = field(db.unwrap_or_default(), None, cx);
            let user = field(p.user.clone().unwrap_or_default(), None, cx);
            // shortcut: the password stays in memory for the app's session (no keychain in this app yet, see `shell/db.rs`);
            // the placeholder is the Tauri app's.
            let ph = if has_secret { tr!("connectionDialog.saved_in_the_keychain_leave") } else { tr!("connectionDialog.saved_in_the_system_keychain") };
            let password = cx.new(|cx| InputState::new(window, cx).masked(true).placeholder(ph));
            cx.observe(&password, |this: &mut Self, p, cx| {
                if !p.read(cx).value().is_empty() {
                    this.forget = false;
                }
                cx.notify();
            })
            .detach();
            ConnectionDialog { view, p, editing, has_secret, url, name, path, host, port, database, user, password, forget: false, busy: None, message: None }
        });
        let focus = dialog.read(cx).name.clone();
        modal::open(dialog.into(), 540. + 32., 16., window, cx);
        focus.update(cx, |i, cx| i.focus(window, cx));
    }

    fn text(input: &Entity<InputState>, cx: &App) -> String {
        input.read(cx).value().to_string()
    }

    fn digits(input: &Entity<InputState>, cx: &App) -> Option<String> {
        Some(Self::text(input, cx).chars().filter(char::is_ascii_digit).collect::<String>()).filter(|d| !d.is_empty())
    }

    /// The connection as the form shows it.
    fn profile(&self, cx: &App) -> Profile {
        let mut p = self.p.clone();
        let some = |s: String| Some(s).filter(|s| !s.is_empty());
        p.name = Self::text(&self.name, cx);
        if p.engine == Engine::Sqlite {
            p.path = some(Self::text(&self.path, cx)).map(Into::into);
            return p;
        }
        p.host = some(Self::text(&self.host, cx));
        p.port = Self::digits(&self.port, cx).and_then(|d| d.parse().ok());
        if p.engine == Engine::Redis {
            p.redis_db = Self::digits(&self.database, cx).and_then(|d| d.parse().ok());
        } else {
            p.database = some(Self::text(&self.database, cx));
        }
        p.user = some(Self::text(&self.user, cx));
        p
    }

    /// `null` keeps the saved password, `""` forgets it.
    fn secret(&self, cx: &App) -> Option<String> {
        let pw = Self::text(&self.password, cx);
        if self.forget { Some(String::new()) } else { Some(pw).filter(|p| !p.is_empty()) }
    }

    fn ready(&self, cx: &App) -> bool {
        let p = self.profile(cx);
        !p.name.trim().is_empty() && (if p.engine == Engine::Sqlite { p.path.is_some() } else { p.host.is_some() }) && self.busy.is_none()
    }

    fn set(input: &Entity<InputState>, value: String, window: &mut Window, cx: &mut App) {
        input.update(cx, |i, cx| i.set_value(value, window, cx));
    }

    fn set_engine(&mut self, engine: Engine, window: &mut Window, cx: &mut Context<Self>) {
        self.p.engine = engine;
        let port = engine_port(engine).map(|p| p.to_string()).unwrap_or_default();
        Self::set(&self.port, port, window, cx);
        cx.notify();
    }

    fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match crate::shell::db::parse_url(Self::text(&self.url, cx).trim()) {
            Ok((profile, pw)) => {
                let name = Self::text(&self.name, cx);
                let keep = (self.p.id.clone(), self.p.read_only, self.p.production);
                self.p = profile.clone();
                (self.p.id, self.p.read_only, self.p.production) = keep;
                if name.is_empty() {
                    Self::set(&self.name, profile.name.clone(), window, cx);
                }
                Self::set(&self.path, profile.path.as_ref().map(|x| x.display().to_string()).unwrap_or_default(), window, cx);
                Self::set(&self.host, profile.host.clone().unwrap_or_default(), window, cx);
                Self::set(&self.port, profile.port.map(|x| x.to_string()).unwrap_or_default(), window, cx);
                let db = if profile.engine == Engine::Redis { profile.redis_db.map(|n| n.to_string()) } else { profile.database.clone() };
                Self::set(&self.database, db.unwrap_or_default(), window, cx);
                Self::set(&self.user, profile.user.clone().unwrap_or_default(), window, cx);
                if let Some(pw) = pw {
                    Self::set(&self.password, pw, window, cx);
                }
                Self::set(&self.url, String::new(), window, cx);
                self.message = None;
            }
            Err(e) => self.message = Some((false, e)),
        }
        cx.notify();
    }

    fn test(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.ready(cx) {
            return;
        }
        (self.busy, self.message) = (Some(Busy::Test), None);
        let testing = self.view.read(cx).project.db_test(self.profile(cx), self.secret(cx));
        cx.spawn_in(window, async move |this, cx| {
            let r = testing.await;
            this.update(cx, |this, cx| {
                this.message = Some(match r {
                    Ok(t) => (true, t),
                    Err(e) => (false, e),
                });
                this.busy = None;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.ready(cx) {
            return;
        }
        self.busy = Some(Busy::Save);
        let saving = self.view.read(cx).project.db_save(self.profile(cx), self.secret(cx));
        cx.spawn_in(window, async move |this, cx| {
            let r = saving.await;
            this.update_in(cx, |this, window, cx| match r {
                Ok(_) => {
                    modal::close(window, cx);
                    this.view.update(cx, |v, cx| v.reload(cx));
                }
                Err(e) => {
                    (this.message, this.busy) = (Some((false, e)), None);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn engine_items(&self, cx: &mut Context<Self>) -> Vec<Entry> {
        let me = cx.entity().downgrade();
        ENGINES
            .iter()
            .map(|&e| {
                let me = me.clone();
                Entry::item(engine_label(e), move |window, cx| drop(me.update(cx, |this, cx| this.set_engine(e, window, cx))))
            })
            .collect()
    }
}

impl Render for ConnectionDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let p = self.p.clone();
        let file = p.engine == Engine::Sqlite;
        let ready = self.ready(cx);
        let me = cx.entity().downgrade();
        let pick = |f: fn(&mut Self, &mut Context<Self>)| {
            let me = me.clone();
            move |_: &mut Window, cx: &mut App| drop(me.update(cx, |this, cx| {
                f(this, cx);
                cx.notify();
            }))
        };
        let mut form = v_flex()
            .id("db-conn")
            .max_h(window.viewport_size().height * 0.85)
            .overflow_y_scroll()
            .p_6()
            .gap_3()
            .child(div().text_size(px(16.)).line_height(px(24.)).font_weight(FontWeight::SEMIBOLD).child(if self.editing { tr!("connectionDialog.edit_connection") } else { tr!("connectionDialog.new_connection") }));
        if !self.editing {
            let can = !Self::text(&self.url, cx).trim().is_empty();
            form = form.child(
                h_flex()
                    .items_end()
                    .gap_2()
                    .child(labelled(tr!("connectionDialog.paste_a_url"), &self.url, true, window, cx).flex_1())
                    .child(button("db-conn-fill", tr!("connectionDialog.fill_in"), Variant::Secondary, false, cx).when(!can, |b| b.opacity(0.5)).when(can, |b| b.on_click(cx.listener(|this, _, window, cx| this.paste(window, cx))))),
            );
        }
        form = form.child(
            h_flex()
                .gap_3()
                .items_end()
                .child(labelled(tr!("connectionDialog.name"), &self.name, false, window, cx).flex_1())
                .child(labelled_select(tr!("connectionDialog.engine"), select("db-conn-engine", engine_label(p.engine), self.engine_items(cx), cx), cx).w(px(140.))),
        );
        if file {
            form = form.child(labelled(tr!("connectionDialog.file"), &self.path, true, window, cx));
        } else {
            form = form
                .child(h_flex().gap_3().child(labelled(tr!("connectionDialog.host"), &self.host, true, window, cx).flex_1()).child(labelled("Port", &self.port, true, window, cx).w_24()))
                .child(
                    h_flex()
                        .gap_3()
                        .child(labelled(if p.engine == Engine::Redis { tr!("connectionDialog.database_number") } else { tr!("connectionDialog.database") }, &self.database, true, window, cx).flex_1())
                        .child(labelled(tr!("connectionDialog.user"), &self.user, true, window, cx).flex_1()),
                )
                .child(labelled(tr!("connectionDialog.password"), &self.password, false, window, cx));
            if self.has_secret {
                form = form.child(checkbox("db-conn-forget", self.forget, tr!("connectionDialog.forget_the_saved_password"), cx).on_click(cx.listener(|this, _, window, cx| {
                    this.forget = !this.forget;
                    if this.forget {
                        Self::set(&this.password, String::new(), window, cx);
                        this.forget = true;
                    }
                    cx.notify();
                })));
            }
            // The connection's host first, then those of `~/.ssh/config`.
            let mut ssh = vec![Entry::item(tr!("connectionDialog.no_direct_connection"), pick(|this, _| this.p.ssh = None))];
            let mut hosts: Vec<String> = p.ssh.clone().into_iter().collect();
            hosts.extend(self.view.read(cx).project.shell().ssh_hosts().into_iter().filter(|h| Some(h) != p.ssh.as_ref()));
            for h in hosts {
                let me = me.clone();
                ssh.push(Entry::item(h.clone(), move |_, cx| {
                    drop(me.update(cx, |this, cx| {
                        this.p.ssh = Some(h.clone());
                        cx.notify();
                    }))
                }));
            }
            let ssh_label = p.ssh.clone().unwrap_or_else(|| tr!("connectionDialog.no_direct_connection").into());
            let mut ssh_box = labelled_select(tr!("connectionDialog.go_through_an_ssh_host"), select("db-conn-ssh", ssh_label, ssh, cx), cx);
            if let Some(h) = &p.ssh {
                ssh_box = ssh_box.child(format!("{} {h} {}", tr!("connectionDialog.the_host_and_port_above"), tr!("connectionDialog.often_localhost_connect_the_host")));
            }
            let ssl = [SslMode::Prefer, SslMode::Require, SslMode::VerifyFull, SslMode::Disable]
                .into_iter()
                .map(|m| {
                    let me = me.clone();
                    Entry::item(ssl_label(m), move |_, cx| {
                        drop(me.update(cx, |this, cx| {
                            this.p.ssl = m;
                            cx.notify();
                        }))
                    })
                })
                .collect();
            form = form.child(ssh_box).child(labelled_select(tr!("connectionDialog.encryption"), select("db-conn-ssl", ssl_label(p.ssl), ssl, cx), cx));
        }
        let toggle_row = |id: &'static str, on: bool, label: &'static str, note: &'static str, f: fn(&mut Self)| {
            h_flex()
                .id(id)
                .items_center()
                .gap_2()
                .child(switch(SharedString::from(format!("{id}-switch")), on, cx))
                .child(div().flex_1().child(format!("{label} ")).child(div().text_color(theme.muted_foreground).child(note)).flex().flex_wrap().gap_1())
                .on_click(cx.listener(move |this, _, _, cx| {
                    f(this);
                    cx.notify();
                }))
        };
        form = form.child(
            v_flex()
                .gap_2()
                .text_size(px(12.5))
                .child(toggle_row("db-conn-ro", p.read_only, tr!("connectionDialog.read_only"), tr!("connectionDialog.the_server_also_refuses_any"), |this| this.p.read_only = !this.p.read_only))
                .child(toggle_row("db-conn-prod", p.production, tr!("connectionDialog.production"), tr!("connectionDialog.every_write_asks_for_confirmation"), |this| this.p.production = !this.p.production)),
        );
        if let Some((ok, text)) = &self.message {
            form = form.child(div().text_size(px(12.)).text_color(if *ok { theme.primary } else { theme.danger }).child(text.clone()));
        }
        let busy = self.busy;
        form.child(
            h_flex()
                .justify_end()
                .gap_2()
                .pt_1()
                .child(button("db-conn-test", tr!("connectionDialog.test"), Variant::Secondary, false, cx).when(busy == Some(Busy::Test), |b| b.child(spinner("db-test-spin")).flex_row_reverse()).when(!ready, |b| b.opacity(0.5)).on_click(cx.listener(|this, _, window, cx| this.test(window, cx))))
                .child(button("db-conn-cancel", tr!("connectionDialog.cancel"), Variant::Secondary, false, cx).when(busy.is_some(), |b| b.opacity(0.5)).on_click(cx.listener(|this, _, window, cx| {
                    if this.busy.is_none() {
                        modal::close(window, cx);
                    }
                })))
                .child(button("db-conn-save", tr!("connectionDialog.save"), Variant::Primary, false, cx).when(busy == Some(Busy::Save), |b| b.child(spinner("db-save-spin")).flex_row_reverse()).when(!ready, |b| b.opacity(0.5)).on_click(cx.listener(|this, _, window, cx| this.save(window, cx)))),
        )
    }
}
