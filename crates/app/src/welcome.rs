//! The centre of a window with no file open, in « Bienvenue » or once every tab is closed: the sign and how to start.
use gpui_kit::component::dock::{BasePanel, Panel, PanelEvent};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::*;

use crate::{keymap, workbench as w};

pub struct Welcome(FocusHandle);

impl Welcome {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self(cx.focus_handle())
    }
}

impl EventEmitter<PanelEvent> for Welcome {}

impl Focusable for Welcome {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.0.clone()
    }
}

/// The Absinthe sign: its strokes in `color`, the drop in the accent.
pub fn mark(size: Pixels, color: Hsla, accent: Hsla) -> Div {
    div()
        .relative()
        .flex_shrink_0()
        .size(size)
        .child(svg().path("brand/mark-lines.svg").size_full().absolute().text_color(color))
        .child(svg().path("brand/mark-drop.svg").size_full().absolute().text_color(accent))
}

/// The ways in: each with its keys, and run by a click.
fn shortcuts(cx: &App) -> Div {
    let theme = cx.theme();
    let (hover, fg, muted) = (theme.list_hover, theme.foreground, theme.muted_foreground);
    let ways: [(&'static str, Box<dyn Action>); 4] =
        [("quickOpen", Box::new(w::QuickOpen)), ("palette", Box::new(w::CommandPalette)), ("searchPanel", Box::new(w::ShowSearch)), ("newTerminal", Box::new(w::NewTerminal))];
    v_flex().w(px(320.)).max_w_full().gap_1().children(ways.into_iter().map(|(id, action)| {
        h_flex()
            .id(id)
            .h(px(30.))
            .px_2()
            .gap_3()
            .items_center()
            .justify_between()
            .rounded(px(8.))
            .text_size(px(13.))
            .text_color(muted)
            .hover(move |s| s.bg(hover).text_color(fg))
            .child(keymap::title(id))
            .child(crate::ui::kbd(keymap::label(id), cx))
            .on_click(move |_, window, cx| window.dispatch_action(action.boxed_clone(), cx))
    }))
}

/// The sign, what to do, and the shortcuts.
pub fn empty(cx: &App) -> Div {
    let theme = cx.theme();
    v_flex()
        .size_full()
        .items_center()
        .justify_center()
        .gap_3()
        .overflow_hidden()
        .child(mark(px(40.), theme.muted_foreground, theme.primary))
            .child(
                div()
                    .max_w(px(384.))
                    .text_center()
                    .text_size(px(14.))
                    .line_height(px(22.75))
                    .text_color(theme.muted_foreground)
                    .child(absinthe_i18n::tr!("workbench.open_a_file_from_the")),
            )
        .child(shortcuts(cx))
}

impl Render for Welcome {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        empty(cx).bg(cx.theme().background)
    }
}

impl BasePanel for Welcome {
    fn panel_name(&self) -> &'static str {
        "welcome"
    }
}

impl Panel for Welcome {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        absinthe_i18n::tr!("rs.panel.welcome")
    }
}
