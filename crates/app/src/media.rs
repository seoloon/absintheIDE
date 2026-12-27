//! A picture or a video opened from the project. A picture is drawn by GPUI (PNG, JPEG, GIF, WebP, BMP, ICO, TIFF, TGA,
//! QOI…; an `.icns` by its largest PNG), never larger than it is (an SVG fills the tab and can be opened as text); a video
//! is opened with the system's player.
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use absinthe_i18n::tr;
use gpui_kit::component::dock::{BasePanel, Panel, PanelEvent, PanelInfo, PanelState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::assets::IconName;
use gpui_kit::*;

use crate::ui::{button, Variant};
use crate::workbench::Workbench;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Picture,
    Video,
}

pub fn is_svg(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg"))
}

/// An SVG of the project as a picture; `None` when it cannot be read or links to a file: GPUI would open it, and a
/// network path (`\\host\share`) sends the user's Windows credentials there. Embedded (`data:`) pictures are kept.
pub fn svg_image(bytes: Vec<u8>) -> Option<Image> {
    let linked = Arc::new(AtomicBool::new(false));
    let mut options = usvg::Options::default();
    let seen = linked.clone();
    options.image_href_resolver.resolve_string = Box::new(move |_, _| {
        seen.store(true, Ordering::Relaxed);
        None
    });
    usvg::Tree::from_data(&bytes, &options).ok()?;
    (!linked.load(Ordering::Relaxed)).then(|| Image::from_bytes(ImageFormat::Svg, bytes))
}

/// What a file is shown as, by its extension; `None`: text, in an editor.
pub fn kind(path: &Path) -> Option<Kind> {
    let ext = path.extension()?.to_str()?.to_lowercase();
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "icns" | "tif" | "tiff" | "tga" | "qoi" | "pnm" | "pbm" | "pgm" | "ppm" | "dds" | "hdr" | "exr" | "svg" => Some(Kind::Picture),
        "mp4" | "m4v" | "webm" | "mov" | "mkv" | "avi" | "wmv" | "flv" | "mpg" | "mpeg" | "ogv" => Some(Kind::Video),
        _ => None,
    }
}

/// The largest PNG image of an `.icns` (its entries: a 4-byte type and a 4-byte big-endian length, header included).
// shortcut: icons stored only as the old RLE bitmaps (`it32`, before macOS 10.7) or JPEG 2000 are not read; decode them
// if such a file shows up.
fn icns_png(bytes: &[u8]) -> Option<&[u8]> {
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
    let len = |at: usize| bytes.get(at..at + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize);
    if bytes.get(..4) != Some(b"icns") {
        return None;
    }
    let (mut at, mut best): (usize, Option<&[u8]>) = (8, None);
    while let Some(size) = len(at + 4).filter(|&s| s >= 8 && at + s <= bytes.len()) {
        let data = &bytes[at + 8..at + size];
        if data.starts_with(PNG) && best.is_none_or(|b| data.len() > b.len()) {
            best = Some(data);
        }
        at += size;
    }
    best
}

/// `1 234 Kio`, `5,2 Mio`: the file's size in the interface's language.
fn size_label(bytes: u64) -> String {
    let kib = bytes.div_ceil(1024);
    if kib < 1024 {
        return tr!("rs.app.media.kib", value = kib).to_string();
    }
    let mib = format!("{:.1}", bytes as f64 / (1024. * 1024.));
    tr!("rs.app.media.mib", value = if absinthe_i18n::language() == "fr" { mib.replace('.', ",") } else { mib }).to_string()
}

pub struct MediaPanel {
    path: PathBuf,
    name: SharedString,
    kind: Kind,
    size: Option<u64>,
    /// The picture of an `.icns` or an SVG, once read (`None` for the others: GPUI reads them from the path).
    read: Option<Arc<Image>>,
    wb: WeakEntity<Workbench>,
    focus: FocusHandle,
}

impl EventEmitter<PanelEvent> for MediaPanel {}

impl Focusable for MediaPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl MediaPanel {
    pub fn new(path: PathBuf, kind: Kind, wb: WeakEntity<Workbench>, cx: &mut Context<Self>) -> Self {
        let name = path.file_name().map_or_else(|| path.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned()).into();
        let reading = {
            let path = path.clone();
            cx.background_spawn(async move {
                let size = std::fs::metadata(&path).ok().map(|m| m.len());
                let icns = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("icns")).then(|| std::fs::read(&path).ok()).flatten();
                let icns = icns.and_then(|b| icns_png(&b).map(|png| Image::from_bytes(ImageFormat::Png, png.to_vec())));
                // By content, not by path: GPUI would keep showing an SVG as it was before an edit.
                let svg = is_svg(&path).then(|| std::fs::read(&path).ok()).flatten().and_then(svg_image);
                (size, icns.or(svg).map(Arc::new))
            })
        };
        cx.spawn(async move |this, cx| {
            let (size, read) = reading.await;
            this.update(cx, |this, cx| {
                this.size = size;
                this.read = read;
                cx.notify();
            })
            .ok();
        })
        .detach();
        Self { path, name, kind, size: None, read: None, wb, focus: cx.focus_handle() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl BasePanel for MediaPanel {
    fn panel_name(&self) -> &'static str {
        "media"
    }

    fn dump(&self, _: &App) -> PanelState {
        PanelState { panel_name: "media".into(), children: Vec::new(), info: PanelInfo::Panel(serde_json::json!({ "path": self.path })) }
    }
}

impl Panel for MediaPanel {
    fn title(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (theme, t) = (cx.theme(), crate::style::tokens(cx));
        h_flex()
            .gap_2()
            .min_w_0()
            .children(crate::style::file_type(&self.name, &t, theme.muted_foreground, theme.primary).map(|(icon, color)| crate::style::badge(icon, color, 18.)))
            .child(div().truncate().child(self.name.clone()))
    }
}

impl Render for MediaPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let muted = theme.muted_foreground;
        let path = self.path.clone();
        let svg = is_svg(&self.path);
        let as_text = svg.then(|| {
            let (wb, path, panel) = (self.wb.clone(), self.path.clone(), cx.weak_entity());
            button("media-text", tr!("rs.app.media.open_as_text"), Variant::Secondary, true, cx).h_7().on_click(move |_, window, cx| drop(wb.update(cx, |w, cx| w.open_as_text(panel.clone(), path.clone(), window, cx))))
        });
        let header = h_flex()
            .h_11()
            .flex_shrink_0()
            .items_center()
            .gap(px(10.))
            .border_b_1()
            .border_color(theme.border)
            .pl_4()
            .pr_2()
            .text_size(px(13.))
            .child(div().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(self.name.clone()))
            .children(self.size.map(|s| div().flex_shrink_0().font_family("JetBrains Mono").text_size(px(12.)).text_color(muted).child(size_label(s))))
            .child(div().flex_1())
            .children(as_text)
            .child(button("media-open", tr!("rs.app.media.open_with_system"), Variant::Secondary, true, cx).h_7().on_click(move |_, _, cx| cx.open_with_system(&path)));
        let notice = |text: &'static str| v_flex().items_center().gap_3().text_size(px(13.)).text_color(muted).child(crate::ui::icon(if self.kind == Kind::Video { IconName::Film } else { IconName::Image }, 40.)).child(text);
        let body = match self.kind {
            Kind::Video => notice(tr!("rs.app.media.videos_play_outside")).into_any_element(),
            Kind::Picture => {
                let source: ImageSource = match &self.read {
                    Some(image) => image.clone().into(),
                    // Never an SVG by path: GPUI would follow its links, and keep it as it was before an edit.
                    None if svg => {
                        let text = if self.size.is_some() { tr!("rs.app.media.cannot_show") } else { "" };
                        return v_flex().size_full().bg(theme.background).track_focus(&self.focus).child(header).child(div().p_6().text_size(px(13.)).text_color(muted).child(text)).into_any_element();
                    }
                    None => self.path.clone().into(),
                };
                img(source)
                    .size_full()
                    .object_fit(if svg { ObjectFit::Contain } else { ObjectFit::ScaleDown })
                    .with_fallback(move || {
                        v_flex().size_full().items_center().justify_center().text_size(px(13.)).text_color(muted).child(tr!("rs.app.media.cannot_show")).into_any_element()
                    })
                    .into_any_element()
            }
        };
        v_flex()
            .size_full()
            .bg(theme.background)
            .track_focus(&self.focus)
            .child(header)
            .child(div().flex().flex_1().min_h_0().items_center().justify_center().p_6().child(body))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: it brings GPUI's own `test` attribute.
    use super::{icns_png, svg_image};

    #[test]
    fn an_svg_that_links_to_a_file_is_not_drawn() {
        let svg = |inside: &str| svg_image(format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">{inside}</svg>"#).into_bytes()).is_some();
        assert!(svg(r#"<rect width="5" height="5"/>"#));
        assert!(svg(r#"<image width="5" height="5" href="data:image/png;base64,iVBORw0KGgo="/>"#));
        assert!(!svg(r#"<image width="5" height="5" href="\\host\share\a.png"/>"#));
        assert!(!svg(r#"<image width="5" height="5" href="&#92;&#92;host&#92;a.png"/>"#));
        assert!(!svg(r#"<filter id="f"><feImage href="//host/a.png"/></filter><rect width="5" height="5" filter="url(#f)"/>"#));
    }

    #[test]
    fn an_icns_gives_its_largest_png() {
        let entry = |kind: &[u8], data: &[u8]| [kind, &((data.len() + 8) as u32).to_be_bytes(), data].concat();
        let small = b"\x89PNG\r\n\x1a\nsmall".as_slice();
        let large = b"\x89PNG\r\n\x1a\nthe larger one".as_slice();
        let body = [entry(b"ic07", small), entry(b"it32", b"old bitmap, much longer than both"), entry(b"ic08", large)].concat();
        let file = [b"icns".as_slice(), &((body.len() + 8) as u32).to_be_bytes(), &body].concat();
        assert_eq!(icns_png(&file), Some(large));
        // Cut short, or not an icns: nothing.
        assert_eq!(icns_png(&file[..20]), None);
        assert_eq!(icns_png(b"\x89PNG\r\n\x1a\n"), None);
    }
}
