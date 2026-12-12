//! « SESSIONS » (jet-01 Agents, left column): every open project's sessions, filtered, by
//! project (this window's first), each with its state; « Nouvelle »; the agents found on the machine; the memory they use. And « Nouvelle session ».
use absinthe_agents::detect::Detection;
use absinthe_agents::session::SessionInfo;
use absinthe_i18n::tr;
use gpui_kit::assets::IconName;
use gpui_kit::component::dock::{BasePanel, Panel, PanelEvent};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{is_active, is_open, is_waiting, project_name, same_root, state_badge, AgentsView, Tone};
use crate::style;
use crate::ui::menu::{self, Entry};
use crate::ui::{button, icon, modal, Variant};

#[derive(Clone, Copy, PartialEq)]
enum Filter {
    All,
    Waiting,
    Active,
}

pub struct SessionsPanel {
    view: Entity<AgentsView>,
    filter: Filter,
    focus: FocusHandle,
    pub shown: bool,
    _view: Subscription,
}

impl EventEmitter<PanelEvent> for SessionsPanel {}

impl Focusable for SessionsPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BasePanel for SessionsPanel {
    fn panel_name(&self) -> &'static str {
        "agentSessions"
    }

    fn set_active(&mut self, active: bool, _: &mut Window, cx: &mut Context<Self>) {
        self.shown = active;
        cx.notify();
    }
}

impl Panel for SessionsPanel {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        h_flex().gap_2().child(icon(IconName::Sparkles, 14.).flex_shrink_0()).child("Sessions")
    }

    fn title_bar(&self, _: &App) -> bool {
        false
    }
}

/// The 11 px uppercase heading of the agents' panels and sections.
pub(super) fn caps(text: impl Into<SharedString>, cx: &App) -> Div {
    div().text_size(px(11.)).font_weight(FontWeight::MEDIUM).text_color(cx.theme().muted_foreground).child(text.into().to_uppercase())
}

/// The agent's two letters in a box (18 px; the rows' 36 px one with `big`).
pub(super) fn agent_badge(text: String, big: bool, cx: &App) -> Div {
    let theme = cx.theme();
    h_flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .border_1()
        .border_color(theme.border)
        .bg(style::tokens(cx).surface_raised)
        .font_family("JetBrains Mono")
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.foreground)
        .map(|s| if big { s.size(px(36.)).rounded(px(8.)).text_size(px(12.)) } else { s.h(px(18.)).min_w(px(22.)).px_1().rounded(px(5.)).text_size(px(9.5)) })
        .child(text)
}

/// A state pill (PERMISSION, EN COURS…): 10 px semibold uppercase in its tone.
pub(super) fn pill(label: &str, tone: Tone, cx: &App) -> Div {
    let theme = cx.theme();
    let t = style::tokens(cx);
    let (fg, bg, border) = match tone {
        Tone::Warn => (t.accent_2, t.accent_2.opacity(0.14), t.accent_2.opacity(0.55)),
        Tone::Accent => (theme.primary, t.accent_muted, theme.primary.opacity(0.55)),
        Tone::Danger => (theme.danger, theme.danger.opacity(0.14), theme.danger.opacity(0.55)),
        Tone::Muted => (theme.muted_foreground, gpui_kit::transparent_black(), theme.border),
    };
    div().flex_shrink_0().rounded_full().border_1().border_color(border).bg(bg).px_2().text_size(px(10.)).line_height(px(15.)).font_weight(FontWeight::SEMIBOLD).text_color(fg).child(label.to_uppercase())
}

impl SessionsPanel {
    pub fn new(view: Entity<AgentsView>, cx: &mut Context<Self>) -> Self {
        let watching = cx.observe(&view, |_, _, cx| cx.notify());
        Self { view, filter: Filter::All, focus: cx.focus_handle(), shown: false, _view: watching }
    }

    fn keep(&self, s: &SessionInfo, files: usize) -> bool {
        match self.filter {
            Filter::All => true,
            Filter::Waiting => is_waiting(s, files),
            Filter::Active => is_active(s),
        }
    }

    fn row_menu(view: &Entity<AgentsView>, s: &SessionInfo, mine: bool) -> Vec<Entry> {
        let item = |label: &'static str, icon: IconName, run: fn(&Entity<AgentsView>, &SessionInfo, &mut Window, &mut App)| {
            let (view, s) = (view.clone(), s.clone());
            Entry::item(label, move |window, cx| run(&view, &s, window, cx)).icon(icon)
        };
        let (v, s2) = (view.clone(), s.clone());
        vec![
            Entry::item(if mine { tr!("sessionsPanel.open") } else { tr!("sessionsPanel.open_project") }, move |window, cx| open(&v, &s2, window, cx)).icon(IconName::FolderOpen),
            {
                let (v, s3) = (view.clone(), s.clone());
                Entry::item(tr!("sessionsPanel.open_in_a_new_window"), move |window, cx| {
                    open(&v, &s3, window, cx);
                    // The conversation shown by `open`, then moved out once it is in the dock.
                    if mine {
                        window.defer(cx, super::detach_conversation);
                    }
                })
                .icon(IconName::SquareArrowOutUpRight)
            },
            Entry::Separator,
            item(tr!("sessionsPanel.rename"), IconName::Pencil, super::rename_session),
            item(tr!("sessionsPanel.stop"), IconName::Square, super::stop_session).disabled(!super::can_stop(s)),
            item(tr!("sessionsPanel.resume"), IconName::Play, super::resume_session).disabled(!super::can_resume(s)),
            item(tr!("sessionsPanel.new_session_with_this_context"), IconName::GitFork, |v, s, window, cx| super::continue_in_new(v, s, show_conversation, window, cx)).disabled(!mine),
            Entry::Separator,
            if is_open(s) { item(tr!("sessionsPanel.close_session"), IconName::X, super::close_session).danger() } else { item(tr!("sessionsPanel.delete_history"), IconName::Eraser, super::forget_session).danger() },
        ]
    }
}

use super::show_conversation;

/// A row: this project's session in the conversation; another project's opens that project's window.
fn open(view: &Entity<AgentsView>, s: &SessionInfo, window: &mut Window, cx: &mut App) {
    let v = view.read(cx);
    if same_root(&s.project, &v.root) {
        view.update(cx, |v, cx| v.select(Some(s.id.0.clone()), cx));
        return show_conversation(window, cx);
    }
    let shell = v.project.shell().clone();
    crate::windows::open_project(&shell, s.project.clone(), cx).detach();
}

impl Render for SessionsPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let v = self.view.read(cx);
        let shown = v.shown().map(|s| s.id.0.clone());
        let files = |s: &SessionInfo| v.files_to_review(&s.id.0);
        let counts = [v.all.len(), v.all.iter().filter(|s| is_waiting(s, files(s))).count(), v.all.iter().filter(|s| is_active(s)).count()];
        // By project, this window's first, then by name; each in the core's order.
        let mut groups: Vec<(std::path::PathBuf, Vec<&SessionInfo>)> = Vec::new();
        for s in v.all.iter().filter(|s| self.keep(s, files(s))) {
            match groups.iter_mut().find(|(p, _)| same_root(p, &s.project)) {
                Some((_, l)) => l.push(s),
                None => groups.push((s.project.clone(), vec![s])),
            }
        }
        groups.sort_by_key(|(p, _)| (!same_root(p, &v.root), project_name(p).to_lowercase()));
        let memory: u64 = v.all.iter().filter(|s| is_open(s)).map(|s| s.memory_bytes).sum();
        let filters = [(Filter::All, tr!("sessionsPanel.all")), (Filter::Waiting, tr!("sessionsPanel.waiting")), (Filter::Active, tr!("sessionsPanel.active"))];
        let pills = filters.into_iter().zip(counts).map(|((f, label), n)| {
            let on = self.filter == f;
            let (hover, fg) = (theme.list_hover, theme.foreground);
            div()
                .id(SharedString::from(format!("agents-filter-{label}")))
                .flex()
                .h_7()
                .items_center()
                .gap_1()
                .whitespace_nowrap()
                .rounded(px(8.))
                .px(px(10.))
                .text_size(px(12.5))
                .map(|s| if on { s.bg(t.accent_muted).font_weight(FontWeight::MEDIUM).text_color(theme.primary) } else { s.text_color(theme.muted_foreground).hover(move |s| s.bg(hover).text_color(fg)) })
                .child(label)
                .when(n > 0, |s| s.child(n.to_string()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.filter = f;
                    cx.notify();
                }))
        });
        let rows = groups.iter().map(|(project, list)| {
            let mine = same_root(project, &v.root);
            v_flex()
                .pb_2()
                .child(caps(project_name(project), cx).px_2().pb_1().pt_2())
                .children(list.iter().map(|s| {
                    let on = shown.as_deref() == Some(s.id.0.as_str()) && mine;
                    let (view, s2, menu_view, menu_s) = (self.view.clone(), (*s).clone(), self.view.clone(), (*s).clone());
                    h_flex()
                        .id(SharedString::from(format!("agent-row-{}", s.id.0)))
                        .w_full()
                        .items_center()
                        .gap(px(10.))
                        .rounded(px(10.))
                        .px(px(10.))
                        .py_2()
                        .map(|r| if on { r.bg(t.accent_muted) } else { r.hover(|r| r.bg(theme.list_hover)) })
                        .on_click(move |_, window, cx| open(&view, &s2, window, cx))
                        .on_mouse_down(MouseButton::Right, move |e, window, cx| menu::show(SessionsPanel::row_menu(&menu_view, &menu_s, mine), e.position, false, window, cx))
                        .child(agent_badge(v.agent_badge(&s.agent), true, cx))
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .child(h_flex().gap_2().items_center().child(div().flex_1().min_w_0().truncate().text_size(px(14.)).font_weight(FontWeight::MEDIUM).text_color(theme.foreground).child(v.title(s))).children(state_badge(s).map(|(l, tone)| pill(l, tone, cx))))
                                .child(div().truncate().text_size(px(12.)).text_color(theme.muted_foreground).child(v.subtitle(s))),
                        )
                }))
        });
        let empty = groups.is_empty().then(|| div().px_2().py_4().text_size(px(12.5)).text_color(theme.muted_foreground).child(if v.all.is_empty() { tr!("sessionsPanel.no_session_new_starts_one") } else { tr!("sessionsPanel.no_session_in_this_filter") }));
        let detected = detected_agents(v, cx);
        let view = self.view.clone();
        v_flex()
            .size_full()
            .bg(theme.background)
            .track_focus(&self.focus)
            .child(
                gpui_kit::component::dock::header_drag(h_flex()
                    .id("sessions-heading")
                    .h(px(48.))
                    .flex_shrink_0()
                    .items_center()
                    .gap_2()
                    .pl(px(14.))
                    .pr(px(10.))
                    .child(caps("Sessions", cx).flex_1())
                    .child(button("agents-new", tr!("sessionsPanel.new"), Variant::Secondary, true, cx).child(icon(IconName::Plus, 14.)).flex_row_reverse().on_click(move |_, window, cx| NewSessionDialog::open(view.clone(), window, cx))),
                cx.entity_id(),
                cx),
            )
            .child(h_flex().flex_shrink_0().flex_wrap().gap_1().px_3().pb_2().children(pills))
            .child(v_flex().id("agent-sessions").flex_1().min_h_0().overflow_y_scroll().px_2().pb_2().children(empty).children(rows))
            .when(memory > 0, |s| s.child(div().flex_shrink_0().px(px(14.)).pb_2().text_size(px(11.5)).text_color(theme.muted_foreground).child(format!("{} {}", tr!("sessionsPanel.session_memory"), tr!("sessionsPanel.mb", value = (memory as f64 / 1e6).round())))))
            .child(detected)
    }
}

/// What the machine has of an agent: its label, icon and color.
fn detection_look(d: &Detection, cx: &App) -> (String, IconName, Hsla) {
    let theme = cx.theme();
    match d {
        Detection::Installed { version, .. } => (version.as_ref().map_or_else(|| tr!("detectedAgents.installed").to_string(), |v| format!("{} · {v}", tr!("detectedAgents.installed"))), IconName::Check, theme.primary),
        Detection::NeedsAuth { .. } => (tr!("detectedAgents.not_signed_in").into(), IconName::CircleQuestionMark, style::tokens(cx).accent_2),
        Detection::Broken { .. } => (tr!("detectedAgents.broken").into(), IconName::CircleAlert, theme.danger),
        Detection::Missing => ("absent".into(), IconName::X, theme.muted_foreground),
    }
}

/// « AGENTS DÉTECTÉS »: one line each; « Gérer » opens Réglages › Agents (install, update, sign in).
fn detected_agents(v: &AgentsView, cx: &App) -> Div {
    let theme = cx.theme();
    let list = v.detected.as_ref().map(|found| {
        found.iter().map(|(id, d)| {
            let (label, ico, color) = detection_look(d, cx);
            h_flex().h_7().items_center().gap_2().text_size(px(13.)).child(icon(ico, 15.).flex_shrink_0().text_color(color)).child(div().flex_1().min_w_0().truncate().child(v.agent_name(id))).child(div().flex_shrink_0().text_size(px(12.)).text_color(theme.muted_foreground).child(label))
        })
    });
    let (accent, muted) = (theme.primary, theme.muted_foreground);
    v_flex()
        .flex_shrink_0()
        .border_t_1()
        .border_color(theme.border)
        .px(px(14.))
        .py_3()
        .child(
            h_flex()
                .pb(px(6.))
                .items_center()
                .child(caps(tr!("detectedAgents.detected_agents"), cx).flex_1())
                .child(div().id("agents-manage").text_size(px(12.)).text_color(accent).hover(|s| s.underline()).child(tr!("detectedAgents.manage")).on_click(|_, window, cx| {
                    let wb = crate::workbench::of_window(window, cx);
                    wb.update(cx, |w, cx| w.show_settings(crate::settings::Tab::Agents, window, cx)).ok();
                })),
        )
        .when(list.is_none(), |s| s.child(div().text_size(px(12.)).text_color(muted).child(tr!("detectedAgents.searching"))))
        .children(list.into_iter().flatten())
}

/// « Nouvelle session »: the agent (the ones found on the machine first; an absent one cannot start — installing is
/// Réglages › Agents), an optional title.
pub struct NewSessionDialog {
    view: Entity<AgentsView>,
    agent: Option<String>,
    title: Entity<InputState>,
    busy: bool,
    _subs: Vec<Subscription>,
}

impl NewSessionDialog {
    pub fn open(view: Entity<AgentsView>, window: &mut Window, cx: &mut App) {
        view.update(cx, |v, cx| v.detect(cx));
        let dialog = cx.new(|cx| {
            let title = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("newSessionDialog.title_optional")));
            let subs = vec![
                cx.observe(&view, |_, _, cx| cx.notify()),
                cx.subscribe_in(&title, window, |this: &mut Self, _, e: &InputEvent, window, cx| {
                    if let InputEvent::PressEnter { .. } = e {
                        this.start(window, cx);
                    }
                }),
            ];
            NewSessionDialog { view: view.clone(), agent: None, title, busy: false, _subs: subs }
        });
        modal::open(dialog.into(), 420., 0., window, cx);
    }

    fn usable(d: Option<&Detection>) -> bool {
        matches!(d, Some(Detection::Installed { .. } | Detection::NeedsAuth { .. }))
    }

    /// The agents, usable first; the chosen one (else the first usable).
    fn ordered(&self, cx: &App) -> (Vec<(String, Option<Detection>)>, Option<String>) {
        let v = self.view.read(cx);
        let state = |id: &str| v.detected.as_ref().and_then(|d| d.iter().find(|(x, _)| x == id).map(|(_, d)| d.clone()));
        let mut list: Vec<(String, Option<Detection>)> = v.specs.iter().map(|s| (s.id.clone(), state(&s.id))).collect();
        list.sort_by_key(|(_, d)| !Self::usable(d.as_ref()));
        let chosen = self.agent.clone().or_else(|| list.iter().find(|(_, d)| Self::usable(d.as_ref())).map(|(id, _)| id.clone()));
        (list, chosen)
    }

    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(agent) = self.ordered(cx).1 else { return };
        if self.busy {
            return;
        }
        self.busy = true;
        let title = Some(self.title.read(cx).value().to_string());
        modal::close(window, cx);
        super::start_session(&self.view, agent, title, |_, window, cx| show_conversation(window, cx), window, cx);
    }
}

impl Render for NewSessionDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let (list, chosen) = self.ordered(cx);
        let read = self.view.read(cx).detected.is_some();
        let rows = list.into_iter().map(|(id, d)| {
            let usable = Self::usable(d.as_ref());
            let on = chosen.as_deref() == Some(id.as_str());
            let v = self.view.read(cx);
            let state = if !usable { "absent".to_string() } else if matches!(d, Some(Detection::NeedsAuth { .. })) { tr!("newSessionDialog.not_signed_in").into() } else { tr!("newSessionDialog.installed").into() };
            let pick = id.clone();
            h_flex()
                .id(SharedString::from(format!("new-session-{id}")))
                .items_center()
                .gap_3()
                .rounded(px(8.))
                .border_1()
                .px_3()
                .py_2()
                .map(|s| if on { s.border_color(theme.primary).bg(t.accent_muted) } else { s.border_color(theme.border).hover(|s| s.bg(theme.list_hover)) })
                .when(!usable, |s| s.opacity(0.5))
                .when(usable, |s| {
                    s.on_click(cx.listener(move |this, _, _, cx| {
                        this.agent = Some(pick.clone());
                        cx.notify();
                    }))
                })
                .child(agent_badge(v.agent_badge(&id), false, cx))
                .child(div().flex_1().text_size(px(13.)).child(v.agent_name(&id)))
                .child(div().text_size(px(12.)).text_color(theme.muted_foreground).child(state))
        });
        let ready = chosen.is_some() && !self.busy;
        v_flex()
            .p_6()
            .gap_4()
            .child(div().text_size(px(16.)).line_height(px(24.)).font_weight(FontWeight::SEMIBOLD).child(tr!("newSessionDialog.new_session")))
            .child(v_flex().gap(px(6.)).when(!read, |s| s.child(div().text_size(px(12.)).text_color(theme.muted_foreground).child(tr!("newSessionDialog.looking_for_agents")))).when(read, |s| s.children(rows)))
            .child(crate::ui::dialog::field(&self.title, window, cx))
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .child(button("new-session-cancel", tr!("newSessionDialog.cancel"), Variant::Secondary, false, cx).on_click(|_, window, cx| modal::close(window, cx)))
                    .child(button("new-session-start", tr!("newSessionDialog.start"), Variant::Primary, false, cx).when(!ready, |b| b.opacity(0.5)).when(ready, |b| b.on_click(cx.listener(|this, _, window, cx| this.start(window, cx))))),
            )
    }
}
