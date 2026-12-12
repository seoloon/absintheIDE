//! « Aide »: the user guide built into the app (the pages of `docs/book`), readable offline. F1, the
//! palette, in a project window and on the home screen.
use gpui_kit::base::text::{TextView, TextViewStyle};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::ui::{button, modal, Variant};

actions!(help, [ShowHelp]);

const PAGES: [(&str, &str); 14] = [
    ("SUMMARY.md", include_str!("../../../docs/book/src/SUMMARY.md")),
    ("getting-started.md", include_str!("../../../docs/book/src/getting-started.md")),
    ("window.md", include_str!("../../../docs/book/src/window.md")),
    ("editor.md", include_str!("../../../docs/book/src/editor.md")),
    ("git.md", include_str!("../../../docs/book/src/git.md")),
    ("run.md", include_str!("../../../docs/book/src/run.md")),
    ("agents.md", include_str!("../../../docs/book/src/agents.md")),
    ("tools.md", include_str!("../../../docs/book/src/tools.md")),
    ("shortcuts.md", include_str!("../../../docs/book/src/shortcuts.md")),
    ("settings.md", include_str!("../../../docs/book/src/settings.md")),
    ("files.md", include_str!("../../../docs/book/src/files.md")),
    ("privacy.md", include_str!("../../../docs/book/src/privacy.md")),
    ("plugins-use.md", include_str!("../../../docs/book/src/plugins-use.md")),
    ("plugins-write.md", include_str!("../../../docs/book/src/plugins-write.md")),
];
const WIT: &str = include_str!("../../../crates/plugins/wit/absinthe-plugin.wit");

/// The page `name`, its `{{#include ….wit}}` replaced by the plugins' interface (as mdBook does).
fn page(name: &str) -> String {
    let text = PAGES.iter().find(|(f, _)| *f == name).map_or("", |(_, t)| t);
    match text.find("{{#include") {
        Some(a) => {
            let b = text[a..].find("}}").map_or(text.len(), |b| a + b + 2);
            format!("{}{WIT}{}", &text[..a], &text[b..])
        }
        None => text.to_string(),
    }
}

/// The summary's links (`- [Titre](fichier.md)`), in its order.
fn summary() -> Vec<(&'static str, &'static str)> {
    PAGES[0]
        .1
        .lines()
        .filter_map(|l| {
            let (title, rest) = l.split_once('[')?.1.split_once("](")?;
            let file = rest.split_once(')')?.0;
            PAGES.iter().find(|(f, _)| *f == file).map(|(f, _)| (title, *f))
        })
        .collect()
}

struct Help {
    file: &'static str,
    pages: Vec<(&'static str, &'static str)>,
}

/// Opens the guide on its first page (or brings the open one back).
pub fn open(window: &mut Window, cx: &mut App) {
    let pages = summary();
    let Some(first) = pages.first().map(|p| p.1) else { return };
    let view = cx.new(|_| Help { file: first, pages });
    modal::open_bare(view.into(), 960., window, cx);
}

/// cscl-ui `MarkdownText`: headings are 16 px (levels 1 and 2) or 14 px, medium, 4 px above; 12 px between blocks.
pub fn markdown_style(cx: &App) -> TextViewStyle {
    TextViewStyle::from_theme(&gpui_kit::base::Theme::global(cx)).with_paragraph_gap(rems(0.75)).with_heading(|level| {
        let (size, line) = if level <= 2 { (16., 24.) } else { (14., 20.) };
        let mut s = StyleRefinement::default().text_size(px(size)).line_height(px(line)).font_weight(FontWeight::MEDIUM);
        s.padding.top = Some(px(4.).into());
        s.padding.bottom = Some(px(12.).into());
        s
    })
}

impl Render for Help {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let (hover, fg, muted) = (theme.list_hover, theme.foreground, theme.muted_foreground);
        let nav = v_flex()
            .w(px(224.))
            .flex_shrink_0()
            .h_full()
            .gap(px(2.))
            .p_2()
            .border_r_1()
            .border_color(theme.border)
            .children(self.pages.iter().map(|&(title, file)| {
                let current = file == self.file;
                div()
                    .id(SharedString::from(format!("help-{file}")))
                    .rounded(px(8.))
                    .px_2()
                    .py_1()
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .text_color(if current { fg } else { muted })
                    .when(current, |s| s.bg(hover))
                    .hover(move |s| s.bg(hover))
                    .child(title)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.file = file;
                        cx.notify();
                    }))
            }))
            .child(div().flex_1())
            .child(button("help-close", absinthe_i18n::tr!("helpDialog.close"), Variant::Ghost, true, cx).on_click(|_, window, cx| modal::close(window, cx)));
        let article = TextView::markdown(SharedString::from(format!("help-page-{}", self.file)), page(self.file))
            .style(markdown_style(cx))
            .scrollable(true)
            .selectable(true)
            .size_full()
            .p_6()
            .text_size(px(13.))
            .line_height(px(21.));
        h_flex()
            .h(window.viewport_size().height * 0.8)
            .w_full()
            .overflow_hidden()
            .rounded(theme.radius_lg)
            .bg(crate::style::tokens(cx).surface_raised)
            .child(nav)
            .child(div().flex_1().min_w_0().h_full().child(article))
    }
}

#[cfg(test)]
mod tests {
    use super::{page, summary, PAGES, WIT};

    #[test]
    fn every_page_of_the_summary_is_built_in() {
        let s = summary();
        assert_eq!(s.len(), PAGES.len() - 1);
        assert_eq!(s[0], ("Getting started", "getting-started.md"));
        assert!(page("plugins-write.md").contains(WIT) && !page("plugins-write.md").contains("{{#include"));
    }
}
