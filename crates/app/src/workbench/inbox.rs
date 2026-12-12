//! « Notifications »: what needs attention (a push that failed, a server that stopped, a file that cannot be opened) is
//! shown once as a toast and kept in a short list behind the status bar's bell, with the count not read yet.
use std::collections::HashSet;
use std::time::{Duration, Instant};

use absinthe_i18n::tr;
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, WindowExt as _};
use gpui_kit::*;

use super::Workbench;
use crate::style;
use crate::ui::{badge_dot, icon, icon_button, rule_h, Side, Tipped as _};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Level {
    Error,
    Warning,
}

struct Note {
    id: u64,
    level: Level,
    title: SharedString,
    body: SharedString,
    at: Instant,
    read: bool,
}

#[derive(Default)]
pub(crate) struct Inbox {
    items: Vec<Note>,
    open: bool,
    next: u64,
    /// The servers seen failed: told once each time one fails, not on every status change.
    failed: HashSet<String>,
}

/// The list keeps its last notes only.
const KEPT: usize = 50;
/// The same note again within this is one note.
const SAME: Duration = Duration::from_secs(5);

/// « 3 min », « 2 h »: how long ago, in the interface's language.
fn ago(at: Instant) -> String {
    let s = at.elapsed().as_secs();
    match s {
        0..=59 => tr!("rs.app.inbox.now").to_string(),
        60..=3599 => tr!("rs.app.inbox.min", n = s / 60).to_string(),
        3600..=86399 => tr!("rs.app.inbox.hour", n = s / 3600).to_string(),
        _ => tr!("rs.app.inbox.day", n = s / 86400).to_string(),
    }
}

impl Workbench {
    /// Tells the user: a toast now, and a line in the bell's list.
    pub(crate) fn notify(&mut self, level: Level, title: impl Into<SharedString>, body: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>) {
        let (title, body) = (title.into(), body.into());
        let inbox = &mut self.inbox;
        if inbox.items.last().is_some_and(|n| n.title == title && n.body == body && n.at.elapsed() < SAME) {
            return;
        }
        inbox.next += 1;
        inbox.items.push(Note { id: inbox.next, level, title: title.clone(), body: body.clone(), at: Instant::now(), read: inbox.open });
        if inbox.items.len() > KEPT {
            inbox.items.remove(0);
        }
        let toast = match level {
            Level::Error => Notification::error(body),
            Level::Warning => Notification::warning(body),
        };
        window.push_notification(toast.title(title), cx);
        cx.notify();
    }

    /// A language server that failed is told once (`Inbox::failed`), and again if it fails after running again.
    pub(super) fn watch_servers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use absinthe_core::events::LspState;
        for (key, state) in self.project.servers() {
            match state {
                LspState::Failed { message, .. } => {
                    if self.inbox.failed.insert(key.clone()) {
                        let id = key.split_once('@').map_or(key.as_str(), |(id, _)| id).to_string();
                        let body = message.lines().next().unwrap_or_default().to_string();
                        self.notify(Level::Error, tr!("rs.app.inbox.server_failed", server = id), body, window, cx);
                    }
                }
                _ => _ = self.inbox.failed.remove(&key),
            }
        }
    }

    fn unread(&self) -> usize {
        self.inbox.items.iter().filter(|n| !n.read).count()
    }

    /// The bell in the status bar: the count not read yet; a click opens or closes the list.
    pub(super) fn inbox_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme().clone();
        let unread = self.unread();
        let label = if unread > 0 { format!("{} ({unread})", tr!("rs.app.inbox.title")) } else { tr!("rs.app.inbox.title").to_string() };
        icon_button("status-inbox", IconName::Bell, 24., 14., cx)
            .relative()
            .tip(Side::Top, label, None::<&str>)
            .when(unread > 0, |b| b.text_color(theme.foreground).child(badge_dot(unread, style::tokens(cx).accent_2, cx)))
            .on_click(cx.listener(|this, _, _, cx| {
                this.inbox.open = !this.inbox.open;
                if this.inbox.open {
                    this.inbox.items.iter_mut().for_each(|n| n.read = true);
                }
                cx.notify();
            }))
    }

    /// The list, above the status bar, at the right; a click outside closes it.
    pub(super) fn inbox_overlay(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        if !self.inbox.open {
            return None;
        }
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let rows = self.inbox.items.iter().rev().map(|n| {
            let (glyph, color) = match n.level {
                Level::Error => (IconName::CircleX, theme.danger),
                Level::Warning => (IconName::TriangleAlert, t.accent_2),
            };
            let id = n.id;
            h_flex()
                .id(("inbox-note", n.id))
                .items_start()
                .gap_2()
                .px_2()
                .py_2()
                .rounded(px(6.))
                .hover(|s| s.bg(theme.list_hover))
                .child(div().pt(px(2.)).flex_shrink_0().child(icon(glyph, 15.).text_color(color)))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(n.title.clone()))
                        .child(div().text_size(px(12.)).text_color(theme.muted_foreground).line_clamp(4).child(n.body.clone())),
                )
                .child(div().flex_shrink_0().text_size(px(11.)).text_color(theme.muted_foreground).child(ago(n.at)))
                .child(
                    icon_button(("inbox-dismiss", n.id), IconName::X, 20., 12., cx)
                        .tip(Side::Top, tr!("rs.app.inbox.dismiss"), None::<&str>)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.inbox.items.retain(|n| n.id != id);
                            cx.notify();
                        })),
                )
        });
        let empty = self.inbox.items.is_empty();
        let panel = v_flex()
            .id("inbox")
            .occlude()
            .absolute()
            .right(px(12.))
            .bottom(px(40.))
            .w(px(380.))
            .max_h(px(440.))
            .rounded(theme.radius_lg)
            .border_1()
            .border_color(theme.border)
            .bg(theme.background)
            .shadow(t.shadow_float())
            .text_color(theme.foreground)
            .child(
                h_flex()
                    .h_9()
                    .flex_shrink_0()
                    .items_center()
                    .px_3()
                    .child(div().flex_1().text_size(px(11.)).font_weight(FontWeight::MEDIUM).text_color(theme.muted_foreground).child(tr!("rs.app.inbox.title").to_uppercase()))
                    .when(!empty, |s| {
                        s.child(
                            div()
                                .id("inbox-clear")
                                .px_2()
                                .py_1()
                                .rounded(px(6.))
                                .text_size(px(12.))
                                .text_color(theme.muted_foreground)
                                .hover(|s| s.bg(theme.list_hover).text_color(theme.foreground))
                                .child(tr!("rs.app.inbox.clear"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.inbox.items.clear();
                                    cx.notify();
                                })),
                        )
                    }),
            )
            .child(rule_h(0., cx).w_full().h(px(1.)))
            .child(if empty {
                div().px_3().py_4().text_size(px(12.5)).text_color(theme.muted_foreground).child(tr!("rs.app.inbox.empty")).into_any_element()
            } else {
                v_flex().id("inbox-list").flex_1().min_h_0().overflow_y_scroll().p_1().children(rows).into_any_element()
            });
        Some(
            div()
                .id("inbox-backdrop")
                .absolute()
                .size_full()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.inbox.open = false;
                    cx.notify();
                }))
                .child(panel),
        )
    }
}
