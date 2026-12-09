//! Spike: GPUI dock + code editor, to compare RAM/latency with the Tauri UI.
use gpui_kit::component::{
    dock::{BasePanel, DockArea, DockPlacement, DockSkin, Panel, PanelEvent},
    input::{Editor, EditorState},
    v_flex,
};
use gpui_kit::*;

struct Text {
    name: &'static str,
    body: SharedString,
    focus: FocusHandle,
}

impl Text {
    fn new(name: &'static str, body: &str, cx: &mut Context<Self>) -> Self {
        Self { name, body: body.to_string().into(), focus: cx.focus_handle() }
    }
}
impl EventEmitter<PanelEvent> for Text {}
impl Focusable for Text {
    fn focus_handle(&self, _: &App) -> FocusHandle { self.focus.clone() }
}
impl Render for Text {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        v_flex().p_3().child(self.body.clone())
    }
}
impl BasePanel for Text {
    fn panel_name(&self) -> &'static str { self.name }
}
impl Panel for Text {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement { self.name }
}

struct CodePanel {
    state: Entity<EditorState>,
    focus: FocusHandle,
}
impl EventEmitter<PanelEvent> for CodePanel {}
impl Focusable for CodePanel {
    fn focus_handle(&self, _: &App) -> FocusHandle { self.focus.clone() }
}
impl Render for CodePanel {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Editor::new(&self.state).h_full()
    }
}
impl BasePanel for CodePanel {
    fn panel_name(&self) -> &'static str { "editor" }
}
impl Panel for CodePanel {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement { "main.rs" }
}

fn big_source() -> String {
    (0..10_000)
        .map(|i| format!("fn function_{i}(a: u32, b: u32) -> u32 {{ a.wrapping_mul(b) + {i} }}\n"))
        .collect()
}

fn main() {
    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(|cx| {
        gpui_kit::init(cx);
        let bounds = Bounds::centered(None, size(px(1440.), px(900.)), cx);
        gpui_kit::open_window(
            WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() },
            cx,
            |window, cx| {
                let area = cx.new(|cx| DockArea::new("main", Some(1), window, cx).with_renderer(DockSkin::new(cx)));
                let editor = cx.new(|cx| {
                    let state = cx.new(|cx| EditorState::new(window, cx).language("rust"));
                    state.update(cx, |s, cx| s.set_value(big_source(), window, cx));
                    CodePanel { state, focus: cx.focus_handle() }
                });
                let files = cx.new(|cx| Text::new("Explorer", "src/main.rs\nsrc/lib.rs\nCargo.toml", cx));
                let term = cx.new(|cx| Text::new("Terminal", "$ cargo build", cx));
                let notes = cx.new(|cx| Text::new("Problems", "no problems", cx));
                area.update(cx, |a, cx| {
                    a.add_panel(editor, DockPlacement::Center, None, window, cx);
                    a.add_panel(files, DockPlacement::Left, Some(px(240.)), window, cx);
                    a.add_panel(term, DockPlacement::Bottom, Some(px(200.)), window, cx);
                    a.add_panel(notes, DockPlacement::Bottom, Some(px(200.)), window, cx);
                });
                area
            },
        )
        .detach_and_log_err(cx);
    });
}
