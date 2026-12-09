//! The home window: open a folder, or one of the recent projects.
use std::sync::Arc;

use absinthe_core::persist::RecentProject;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, TitleBar};
use gpui_kit::*;

use crate::shell::Shell;
use crate::windows;

pub struct Home {
    shell: Arc<Shell>,
    recent: Vec<RecentProject>,
}

impl Home {
    pub fn new(shell: Arc<Shell>, _: &mut Window, _: &mut Context<Self>) -> Self {
        let recent = shell.store.load_recent();
        Self { shell, recent }
    }
}

impl Render for Home {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (hover, muted) = (cx.theme().list_hover, cx.theme().muted_foreground);
        let rows = self.recent.iter().enumerate().map(|(i, r)| {
            let path = std::path::PathBuf::from(&r.path);
            h_flex()
                .id(("recent", i))
                .px_3()
                .h(px(44.))
                .gap_3()
                .items_center()
                .rounded(px(6.))
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .child(div().w(px(220.)).child(r.name.clone()))
                .child(div().text_color(muted).child(r.path.clone()))
                .on_click(cx.listener(move |this, _, window, cx| {
                    windows::open_then_close(&this.shell, path.clone(), Some(window.window_handle()), cx);
                }))
        });
        let list = if self.recent.is_empty() { div().text_color(muted).child(absinthe_i18n::tr!("home.no_recent_project_open_a")).into_any_element() } else { v_flex().children(rows).into_any_element() };
        v_flex()
            .size_full()
            .bg(cx.theme().background)
            .child(TitleBar::new())
            .child(
                v_flex()
                    .id("home")
                    .flex_1()
                    .overflow_y_scroll()
                    .items_center()
                    .py_12()
                    .child(
                        v_flex()
                            .w(px(640.))
                            .gap_6()
                            .child(div().text_3xl().child(absinthe_i18n::tr!("home.code_distilled")))
                            .child(Button::new("open-folder").primary().label(absinthe_i18n::tr!("home.open_a_folder")).on_click(cx.listener(|this, _, window, cx| {
                                windows::pick_and_open(this.shell.clone(), Some(window.window_handle()), cx);
                            })))
                            .child(v_flex().gap_2().child(div().font_weight(FontWeight::SEMIBOLD).child(absinthe_i18n::tr!("home.recent_projects"))).child(list)),
                    ),
            )
    }
}
