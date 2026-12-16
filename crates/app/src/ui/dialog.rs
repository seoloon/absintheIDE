//! cscl-ui `Dialogs`: `confirm` and `prompt`, awaited, queued one at a time, on `Modal` (a 60 % black backdrop, a
//! 384 px panel; Escape or a click on the backdrop cancels, Enter confirms).
use std::collections::VecDeque;

use futures::channel::oneshot;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::style;
use crate::ui::{button, Variant};

actions!(dialog, [Cancel, Submit]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", Cancel, Some("AbDialog")), KeyBinding::new("enter", Submit, Some("AbDialog"))]);
}

/// How a confirmation ended: its button, its second button (`alt_label`), or cancelled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Yes,
    Alt,
    No,
}

#[derive(Default)]
pub struct Confirm {
    pub title: String,
    pub body: Option<String>,
    /// Under the body: what will run or be written, in a monospaced block.
    pub code: Option<String>,
    /// Under the code, muted.
    pub note: Option<String>,
    pub confirm_label: String,
    pub cancel_label: Option<String>,
    /// `destructive: false` makes the button the accent one (`primary`).
    pub primary: bool,
    pub alt_label: Option<String>,
}

#[derive(Default)]
pub struct Prompt {
    pub title: String,
    pub body: Option<String>,
    /// Under the body: what will run or be written, in a monospaced block.
    pub code: Option<String>,
    /// Under the code, muted.
    pub note: Option<String>,
    pub label: Option<String>,
    pub placeholder: Option<String>,
    pub initial: String,
    pub confirm_label: String,
    pub cancel_label: Option<String>,
}

/// One box of `Choose`.
pub struct Choice {
    pub label: String,
    pub checked: bool,
    /// Drawn in the danger color.
    pub danger: bool,
}

/// A confirmation with boxes to tick, the primary button.
#[derive(Default)]
pub struct Choose {
    pub title: String,
    pub body: Option<String>,
    pub items: Vec<Choice>,
    pub confirm_label: String,
}

enum Kind {
    Confirm(Confirm, Option<oneshot::Sender<Answer>>),
    Choose(Choose, Option<oneshot::Sender<Option<Vec<bool>>>>),
    Prompt(Prompt, Entity<InputState>, Option<oneshot::Sender<Option<String>>>),
}

struct Pending {
    /// Its number: each dialog's entrance plays once.
    serial: u64,
    window: AnyWindowHandle,
    focus: FocusHandle,
    kind: Kind,
}

#[derive(Default)]
struct Queue(VecDeque<Pending>);

impl Global for Queue {}

pub fn confirm(opts: Confirm, window: &mut Window, cx: &mut App) -> oneshot::Receiver<Answer> {
    let (tx, rx) = oneshot::channel();
    push(Kind::Confirm(opts, Some(tx)), window, cx);
    rx
}

/// Resolves to each box's state when confirmed, `None` when cancelled.
pub fn choose(opts: Choose, window: &mut Window, cx: &mut App) -> oneshot::Receiver<Option<Vec<bool>>> {
    let (tx, rx) = oneshot::channel();
    push(Kind::Choose(opts, Some(tx)), window, cx);
    rx
}

/// `useFail`: what went wrong, in a dialog to close (« Opération impossible »).
pub fn fail(error: impl std::fmt::Display, window: &mut Window, cx: &mut App) {
    drop(confirm(
        Confirm {
            title: absinthe_i18n::tr!("clipboard.operation_failed").to_string(),
            body: Some(error.to_string()),
            confirm_label: absinthe_i18n::tr!("clipboard.close").to_string(),
            primary: true,
            ..Default::default()
        },
        window,
        cx,
    ));
}

/// Resolves to the trimmed text, `None` when cancelled or empty.
pub fn prompt(opts: Prompt, window: &mut Window, cx: &mut App) -> oneshot::Receiver<Option<String>> {
    let (tx, rx) = oneshot::channel();
    let (initial, placeholder) = (opts.initial.clone(), opts.placeholder.clone());
    let input = cx.new(|cx| {
        let state = InputState::new(window, cx).default_value(initial);
        match placeholder {
            Some(p) => state.placeholder(p),
            None => state,
        }
    });
    push(Kind::Prompt(opts, input, Some(tx)), window, cx);
    rx
}

fn push(kind: Kind, window: &mut Window, cx: &mut App) {
    let focus = cx.focus_handle();
    let queue = &mut cx.default_global::<Queue>().0;
    let first = queue.is_empty();
    static SERIAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let serial = SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    queue.push_back(Pending { serial, window: window.window_handle(), focus: focus.clone(), kind });
    if first {
        focus_first(window, cx);
    }
    cx.refresh_windows();
}

/// The panel takes the focus, or the prompt's field (`Modal`: only a field takes focus on open).
fn focus_first(window: &mut Window, cx: &mut App) {
    let Some(p) = cx.try_global::<Queue>().and_then(|q| q.0.front()) else { return };
    match &p.kind {
        Kind::Prompt(_, input, _) => {
            let input = input.clone();
            input.update(cx, |i, cx| {
                i.focus(window, cx);
                i.select_all(window, cx);
            });
        }
        Kind::Confirm(..) | Kind::Choose(..) => {
            let focus = p.focus.clone();
            window.focus(&focus, cx);
        }
    }
}

/// Ends the dialog on screen: `Some(answer)` for a confirmation; a prompt reads its field when `answer` is `Yes`.
fn settle(answer: Answer, window: &mut Window, cx: &mut App) {
    let Some(mut p) = cx.default_global::<Queue>().0.pop_front() else { return };
    match &mut p.kind {
        Kind::Confirm(_, tx) => {
            if let Some(tx) = tx.take() {
                let _ = tx.send(answer);
            }
        }
        Kind::Choose(o, tx) => {
            if let Some(tx) = tx.take() {
                let _ = tx.send((answer == Answer::Yes).then(|| o.items.iter().map(|c| c.checked).collect()));
            }
        }
        Kind::Prompt(_, input, tx) => {
            let text = input.read(cx).value().trim().to_string();
            if let Some(tx) = tx.take() {
                let _ = tx.send((answer == Answer::Yes && !text.is_empty()).then_some(text));
            }
        }
    }
    focus_first(window, cx);
    cx.refresh_windows();
}

/// The dialog on screen, if this window asked for it. Put it last in the window's root, which must be `relative`.
pub fn overlay(window: &Window, cx: &App) -> Option<impl IntoElement + use<>> {
    let p = cx.try_global::<Queue>()?.0.front().filter(|p| p.window == window.window_handle())?;
    let theme = cx.theme();
    let t = style::tokens(cx);
    let title = |text: &str| div().mb_2().text_size(px(14.)).line_height(px(20.)).font_weight(FontWeight::MEDIUM).text_color(theme.foreground).child(text.to_string());
    let body = |text: &Option<String>, mb: f32| {
        text.as_ref().map(|b| div().mb(px(mb)).text_size(px(12.)).line_height(px(19.5)).text_color(theme.muted_foreground).child(b.clone()))
    };
    // `pre`: selectable, at most 240 px, mono 12 px, `surface-raised` with a border.
    let code = |text: &Option<String>| {
        text.as_ref().map(|c| {
            div().id("dialog-code").mb(px(8.)).max_h(px(240.)).overflow_y_scroll().rounded(px(6.)).border_1().border_color(theme.border).bg(t.surface_raised).px_3().py_2()
                .font_family("JetBrains Mono").text_size(px(12.)).line_height(px(18.)).text_color(theme.foreground).whitespace_normal()
                .children(c.lines().map(|l| div().child(l.to_string())))
        })
    };
    let note = |text: &Option<String>, mb: f32| text.as_ref().map(|n| div().mb(px(mb)).text_size(px(12.)).line_height(px(19.5)).text_color(theme.muted_foreground).child(n.clone()));
    let cancel_label = |own: &Option<String>| own.clone().unwrap_or_else(|| absinthe_i18n::tr!("app.cancel").to_string());
    let buttons = |cancel: String, alt: Option<String>, ok: String, variant: Variant, enabled: bool| {
        h_flex()
            .justify_end()
            .gap_2()
            .child(button("dialog-cancel", cancel, Variant::Secondary, true, cx).on_click(|_, window, cx| settle(Answer::No, window, cx)))
            .children(alt.map(|a| button("dialog-alt", a, Variant::Secondary, true, cx).on_click(|_, window, cx| settle(Answer::Alt, window, cx))))
            .child(button("dialog-ok", ok, variant, true, cx).when(!enabled, |b| b.opacity(0.5)).when(enabled, |b| b.on_click(|_, window, cx| settle(Answer::Yes, window, cx))))
    };
    let (content, wide) = match &p.kind {
        Kind::Confirm(o, _) => (
            v_flex()
                .child(title(&o.title))
                .children(body(&o.body, if o.code.is_some() { 8. } else { 16. }))
                .children(code(&o.code))
                .children(note(&o.note, 16.))
                .child(buttons(cancel_label(&o.cancel_label), o.alt_label.clone(), o.confirm_label.clone(), if o.primary { Variant::Primary } else { Variant::Destructive }, true)),
            o.alt_label.is_some(),
        ),
        Kind::Choose(o, _) => (
            v_flex()
                .child(title(&o.title))
                .children(body(&o.body, 12.))
                .child(v_flex().id("dialog-choices").mb_4().gap_2().max_h(px(320.)).overflow_y_scroll().children(o.items.iter().enumerate().map(|(i, c)| {
                    let color = if c.danger { theme.danger } else { theme.foreground };
                    crate::ui::checkbox(("dialog-choice", i), c.checked, "", cx)
                        .child(div().flex_1().min_w_0().text_size(px(13.)).line_height(px(20.)).text_color(color).child(c.label.clone()))
                        .on_click(move |_, _, cx| {
                            if let Some(Pending { kind: Kind::Choose(o, _), .. }) = cx.default_global::<Queue>().0.front_mut() {
                                o.items[i].checked = !o.items[i].checked;
                            }
                            cx.refresh_windows();
                        })
                })))
                .child(buttons(cancel_label(&None), None, o.confirm_label.clone(), Variant::Primary, true)),
            true,
        ),
        Kind::Prompt(o, input, _) => {
            let filled = !input.read(cx).value().trim().is_empty();
            (
                v_flex()
                    .child(title(&o.title))
                    .children(body(&o.body, if o.code.is_some() { 8. } else { 12. }))
                    .children(code(&o.code))
                    .children(note(&o.note, 12.))
                    .child(
                        v_flex()
                            .mb_4()
                            .gap(px(6.))
                            .children(o.label.as_ref().map(|l| div().text_size(px(14.)).font_weight(FontWeight::MEDIUM).child(l.clone())))
                            .child(field(input, window, cx)),
                    )
                    .child(buttons(cancel_label(&o.cancel_label), None, o.confirm_label.clone(), Variant::Primary, filled)),
                false,
            )
        }
    };
    let panel = div()
        .id("dialog")
        .key_context("AbDialog")
        .track_focus(&p.focus)
        .on_action(|_: &Cancel, window, cx| settle(Answer::No, window, cx))
        .on_action(move |_: &Submit, window, cx| settle(Answer::Yes, window, cx))
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .w_full()
        .max_w(px(if wide { 448. } else { 384. }))
        .rounded(theme.radius_lg)
        .border_1()
        .border_color(theme.border)
        .bg(theme.background)
        .p_4()
        .shadow(t.shadow_float())
        .relative()
        .child(content);
    let panel = crate::ui::entrance(panel, ElementId::NamedInteger("dialog-in".into(), p.serial), 200, 4.);
    Some(
        deferred(crate::ui::backdrop_in(
            div()
                .id("dialog-backdrop")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .p_6()
                .bg(gpui_kit::black().opacity(0.6))
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, window, cx| settle(Answer::No, window, cx))
                .child(panel),
            ElementId::NamedInteger("dialog-backdrop-in".into(), p.serial),
        ))
        .with_priority(20),
    )
}

/// `TextField`'s box: 36 px, 8 px radius, `surface-raised`, the border turning accent while it has the focus.
pub fn field(input: &Entity<InputState>, window: &Window, cx: &App) -> Div {
    let theme = cx.theme();
    let focused = input.read(cx).focus_handle(cx).contains_focused(window, cx);
    let accent = theme.primary;
    let muted = theme.muted_foreground;
    h_flex()
        .min_h_9()
        .w_full()
        .items_center()
        .rounded(px(8.))
        .border_1()
        .border_color(if focused { accent } else { theme.border })
        .when(!focused, |s| s.hover(move |s| s.border_color(muted)))
        .bg(style::tokens(cx).surface_raised)
        .px_3()
        .text_size(px(14.))
        .child(Input::new(input).appearance(false).px_0())
}
