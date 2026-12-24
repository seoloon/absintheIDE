//! `AppModal` (cscl-ui `Modal` with a close button): a view over a 60 % black backdrop, closed by Escape, a click on the
//! backdrop or its × (top right). One stack for every window; each window draws its own.
use gpui_kit::assets::IconName;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::style;
use crate::ui::icon;

actions!(modal, [Close]);

/// The modal's box, `width` wide: what a dialog drawn elsewhere (a plugin's) takes too.
pub fn surface(width: Pixels, cx: &App) -> Div {
    let theme = cx.theme();
    div().relative().w(width).rounded(theme.radius_lg).border_1().border_color(theme.border).bg(theme.background).shadow(style::tokens(cx).shadow_float())
}

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", Close, Some("AbModal"))]);
}

struct Open {
    window: AnyWindowHandle,
    view: AnyView,
    focus: FocusHandle,
    /// The panel's width (`w-[min(640px,92vw)]`: 640 at most, 92 % of the window) and padding.
    width: f32,
    padding: f32,
    /// cscl-ui `CommandPalette`'s modal: 8 % of the window from the top, no × (Escape and the backdrop close it).
    top: bool,
    /// Its × (the help has its own « Fermer »).
    cross: bool,
}

#[derive(Default)]
struct Stack(Vec<Open>);

impl Global for Stack {}

/// Shows `view` in this window, `width` px wide at most, with `padding` inside; the panel takes the focus.
pub fn open(view: AnyView, width: f32, padding: f32, window: &mut Window, cx: &mut App) {
    let focus = cx.focus_handle();
    window.focus(&focus, cx);
    cx.default_global::<Stack>().0.push(Open { window: window.window_handle(), view, focus, width, padding, top: false, cross: true });
    cx.refresh_windows();
}

/// `open` without the ×, nor padding: the view draws all of the panel.
pub fn open_bare(view: AnyView, width: f32, window: &mut Window, cx: &mut App) {
    let focus = cx.focus_handle();
    window.focus(&focus, cx);
    cx.default_global::<Stack>().0.push(Open { window: window.window_handle(), view, focus, width, padding: 0., top: false, cross: false });
    cx.refresh_windows();
}

/// `open` as `CommandPalette` does: near the top, without ×; the view focuses its own field.
pub fn open_top(view: AnyView, width: f32, window: &mut Window, cx: &mut App) {
    let focus = cx.focus_handle();
    cx.default_global::<Stack>().0.push(Open { window: window.window_handle(), view, focus, width, padding: 0., top: true, cross: false });
    cx.refresh_windows();
}

/// The view of this window's top modal.
pub fn top(window: &Window, cx: &App) -> Option<AnyView> {
    cx.try_global::<Stack>()?.0.iter().rev().find(|o| o.window == window.window_handle()).map(|o| o.view.clone())
}

/// Closes the top modal of this window.
pub fn close(window: &mut Window, cx: &mut App) {
    let handle = window.window_handle();
    let stack = &mut cx.default_global::<Stack>().0;
    if let Some(i) = stack.iter().rposition(|o| o.window == handle) {
        stack.remove(i);
    }
    cx.refresh_windows();
}

/// The top modal of this window. Put it in the window's root (`relative`), before `dialog::overlay`.
pub fn overlay(window: &Window, cx: &App) -> Option<impl IntoElement + use<>> {
    let o = cx.try_global::<Stack>()?.0.iter().rev().find(|o| o.window == window.window_handle())?;
    let theme = cx.theme();
    let width = px(o.width).min(window.viewport_size().width * 0.92);
    let (muted, fg, hover) = (theme.muted_foreground, theme.foreground, theme.list_hover);
    let close_button = div()
        .id("modal-close")
        .absolute()
        .right_3()
        .top_3()
        .size_7()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .text_color(muted)
        .hover(move |s| s.bg(hover).text_color(fg))
        .child(icon(IconName::X, 15.))
        .on_click(|_, window, cx| close(window, cx));
    let entering = o.view.entity_id().as_u64();
    let panel = surface(width, cx)
        .id("modal")
        .key_context("AbModal")
        .track_focus(&o.focus)
        .on_action(|_: &Close, window, cx| close(window, cx))
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .p(px(o.padding))
        .child(o.view.clone())
        .when(o.cross, |s| s.child(close_button));
    let panel = crate::ui::entrance(panel, ElementId::NamedInteger("modal-in".into(), entering), 200, 4.);
    let top = o.top.then(|| window.viewport_size().height * 0.08);
    Some(
        deferred(crate::ui::backdrop_in(
            div()
                .id("modal-backdrop")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .justify_center()
                .p_6()
                .map(|s| match top {
                    Some(top) => s.items_start().pt(top + px(24.)),
                    None => s.items_center(),
                })
                .bg(gpui_kit::black().opacity(0.6))
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, window, cx| close(window, cx))
                .child(panel),
            ElementId::NamedInteger("modal-backdrop-in".into(), entering),
        ))
        .with_priority(19),
    )
}
