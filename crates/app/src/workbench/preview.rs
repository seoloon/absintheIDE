//! « Aperçu »: the rendered Markdown, or the drawn SVG, of an editor, in a group to its right, following its edits live
//! (even unsaved). Ctrl+Maj+V, the group's eye and the palette.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::base::text::{TextView, TextViewStyle};
use gpui_kit::component::dock::{register_panel, BasePanel, DockPlacement, Panel, PanelEvent, PanelId, PanelInfo, PanelState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Placement};
use gpui_kit::*;

use super::{add, handle, split_tab, Restoring, Workbench};
use crate::editor::EditorPanel;
use crate::ui::icon;

pub fn is_markdown(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown"))
}

fn is_svg(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg"))
}

/// What « Aperçu » shows: Markdown rendered, an SVG drawn.
pub fn is_previewable(path: &Path) -> bool {
    is_markdown(path) || is_svg(path)
}

/// Each window's previews, by document.
#[derive(Default)]
struct Previews(HashMap<AnyWindowHandle, Vec<(PathBuf, PanelId, WeakEntity<PreviewPanel>)>>);

impl Global for Previews {}

pub(super) fn register(cx: &mut App) {
    register_panel(cx, "markdownPreview", |ctx, window, cx| {
        let wb = cx.global::<Restoring>().workbench.clone();
        let path = match ctx.info() {
            PanelInfo::Panel(v) => v.get("path").and_then(|p| p.as_str()).map(PathBuf::from).unwrap_or_default(),
            _ => PathBuf::new(),
        };
        let panel = cx.new(|cx| PreviewPanel::new(wb, path.clone(), cx));
        cx.default_global::<Previews>().0.entry(window.window_handle()).or_default().push((path, PanelId::from(panel.entity_id()), panel.downgrade()));
        handle(panel)
    });
}

impl Workbench {
    /// `openPreview`: the preview of `editor`'s document to its right, or the existing one focused.
    pub(crate) fn open_preview(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if !is_previewable(&path) {
            return;
        }
        let handle = window.window_handle();
        let list = cx.default_global::<Previews>().0.entry(handle).or_default();
        list.retain(|(_, _, p)| p.upgrade().is_some());
        let existing = list.iter().find(|(p, ..)| *p == path).map(|(_, id, _)| *id).filter(|id| self.area.read(cx).panel(*id).is_some());
        if let Some(id) = existing {
            return self.area.update(cx, |a, cx| a.select_panel(id, window, cx));
        }
        let editor = self.editor_of(&path).map(|e| PanelId::from(e.entity_id()));
        let wb = cx.weak_entity();
        let panel = cx.new(|cx| PreviewPanel::new(wb, path.clone(), cx));
        let id = PanelId::from(panel.entity_id());
        cx.default_global::<Previews>().0.entry(handle).or_default().push((path, id, panel.downgrade()));
        add(&self.area, panel, DockPlacement::Center, None, window, cx);
        // In a new group to the right of the editor's, the editor still the active tab of its own.
        cx.defer_in(window, move |w, window, cx| {
            let Some(node) = w.area.read(cx).layout(DockPlacement::Center).and_then(|t| t.find_panel_node(id)) else { return };
            w.area.update(cx, |a, cx| {
                split_tab(a, node, id, Placement::Right, window, cx);
                if let Some(editor) = editor {
                    a.select_panel(editor, window, cx);
                }
                a.select_panel(id, window, cx);
            });
        });
    }
}

pub struct PreviewPanel {
    wb: WeakEntity<Workbench>,
    path: PathBuf,
    text: SharedString,
    /// An SVG's picture of `text`, made again when the text changes.
    picture: Option<Arc<Image>>,
    focus: FocusHandle,
    scroll: ScrollHandle,
    /// The editor whose text is shown, once it is there (a restored layout may draw the preview first).
    watching: Option<(WeakEntity<EditorPanel>, Subscription)>,
}

impl PreviewPanel {
    fn new(wb: WeakEntity<Workbench>, path: PathBuf, cx: &mut Context<Self>) -> Self {
        // Without an open editor, the file as saved.
        let text = std::fs::read_to_string(&path).unwrap_or_default().into();
        let mut this = Self { wb, path, text, picture: None, focus: cx.focus_handle(), scroll: ScrollHandle::new(), watching: None };
        this.draw();
        this
    }

    /// An SVG's picture from the text now (an invalid one draws nothing: the fallback says so).
    fn draw(&mut self) {
        if is_svg(&self.path) {
            // A refused one stays a picture, empty: the fallback says so.
            self.picture = Some(Arc::new(crate::media::svg_image(self.text.as_bytes().to_vec()).unwrap_or_else(|| Image::from_bytes(ImageFormat::Svg, Vec::new()))));
        }
    }

    fn watch(&mut self, cx: &mut Context<Self>) {
        if self.watching.as_ref().is_some_and(|(e, _)| e.upgrade().is_some()) {
            return;
        }
        let Some(editor) = self.wb.upgrade().and_then(|w| w.read(cx).editor_of(&self.path)) else { return };
        self.text = editor.read(cx).text(cx).into();
        self.draw();
        let sub = cx.observe(&editor, |this, editor, cx| {
            let text = editor.read(cx).text(cx);
            if *this.text != *text {
                this.text = text.into();
                this.draw();
                cx.notify();
            }
        });
        self.watching = Some((editor.downgrade(), sub));
    }

    /// `follow`: a web or mail link in the browser, a relative one in the project's editor.
    fn follow(wb: WeakEntity<Workbench>, dir: PathBuf, href: &str, window: &mut Window, cx: &mut App) {
        if href.starts_with("http:") || href.starts_with("https:") || href.starts_with("mailto:") {
            return cx.open_url(href);
        }
        // shortcut: an anchor (`#titre`) of the same document is not scrolled to (TextView has no heading ids).
        if href.starts_with('#') {
            return;
        }
        let rel = href.split('#').next().unwrap_or_default();
        let rel = percent_decode(rel);
        let mut target = dir;
        for part in rel.split('/') {
            match part {
                ".." => drop(target.pop()),
                "." | "" => {}
                p => target.push(p),
            }
        }
        wb.update(cx, |w, cx| w.open_path(target, window, cx)).ok();
    }
}

/// `decodeURIComponent` for the `%XX` of a link's path (an invalid sequence stays as it is).
fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && let Some(v) = s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(v);
                i += 3;
                continue;
            }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

impl EventEmitter<PanelEvent> for PreviewPanel {}

impl Focusable for PreviewPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BasePanel for PreviewPanel {
    fn panel_name(&self) -> &'static str {
        "markdownPreview"
    }

    fn dump(&self, _: &App) -> PanelState {
        PanelState { panel_name: "markdownPreview".into(), children: Vec::new(), info: PanelInfo::Panel(serde_json::json!({ "path": self.path })) }
    }
}

impl Panel for PreviewPanel {
    /// The eye, then « Aperçu de <fichier> ».
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let name = self.path.file_name().map_or_else(|| self.path.display().to_string(), |n| n.to_string_lossy().into_owned());
        h_flex().gap_2().min_w_0().child(icon(IconName::Eye, 14.).flex_shrink_0()).child(div().truncate().child(absinthe_i18n::tr!("rs.app.windows.preview", a0 = name)))
    }
}

impl Render for PreviewPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.watch(cx);
        if let Some(picture) = &self.picture {
            let muted = cx.theme().muted_foreground;
            return div()
                .flex()
                .size_full()
                .items_center()
                .justify_center()
                .p_6()
                .bg(cx.theme().background)
                .track_focus(&self.focus)
                .child(img(picture.clone()).size_full().object_fit(ObjectFit::Contain).with_fallback(move || {
                    div().text_size(px(13.)).text_color(muted).child(absinthe_i18n::tr!("rs.app.media.cannot_show")).into_any_element()
                }))
                .into_any_element();
        }
        let (wb, dir) = (self.wb.clone(), self.path.parent().map(Path::to_path_buf).unwrap_or_default());
        let theme = cx.theme().clone();
        let t = crate::style::tokens(cx);
        // `headingClass` of MarkdownPreview.tsx: 26, 20, 16, 14, 13, 13 px semibold; a rule under the first two.
        let border = theme.border;
        let style = TextViewStyle::from_theme(&gpui_kit::base::Theme::global(cx))
            .with_paragraph_gap(rems(0.75))
            .with_link(theme.primary)
            .with_heading(move |level| {
                let (size, line, top) = match level {
                    1 => (26., 32.5, 8.),
                    2 => (20., 25., 24.),
                    3 => (16., 24., 20.),
                    4 => (14., 21., 16.),
                    _ => (13., 20., 12.),
                };
                let mut s = StyleRefinement::default().text_size(px(size)).line_height(px(line)).font_weight(FontWeight::SEMIBOLD);
                s.padding.top = Some(px(top).into());
                s.padding.bottom = Some(px(if level <= 2 { 8. } else { 0. }).into());
                s.margin.bottom = Some(px(12.).into());
                if level <= 2 {
                    s = s.border_b_1().border_color(border);
                }
                s
            })
            .with_code_block(StyleRefinement::default().rounded(px(8.)).border_1().border_color(theme.border).bg(t.surface_raised).p_3())
            .with_blockquote_style(StyleRefinement::default().border_color(theme.primary));
        let doc = TextView::markdown(SharedString::from(format!("preview-{}", self.path.display())), self.text.clone())
            .style(style)
            .selectable(true)
            .on_link_click(move |href, _, window, cx| PreviewPanel::follow(wb.clone(), dir.clone(), href, window, cx))
            .text_size(px(14.))
            .line_height(px(23.));
        div()
            .relative()
            .size_full()
            .bg(theme.background)
            .track_focus(&self.focus)
            .child(v_flex().id("preview").size_full().overflow_y_scroll().track_scroll(&self.scroll).child(div().mx_auto().w_full().max_w(px(760.)).px_8().py_6().child(doc)))
            .child(gpui_kit::component::scroll::Scrollbar::vertical(&self.scroll))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::percent_decode;

    #[test]
    fn link_paths_are_decoded() {
        assert_eq!(percent_decode("mon%20fichier.md"), "mon fichier.md");
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%zz"), "%zz");
    }
}
