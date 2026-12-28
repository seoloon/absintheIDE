//! « Aperçu »: the rendered Markdown, or the drawn SVG, of an editor, in a group to its right, following its edits live
//! (even unsaved). Ctrl+Maj+V, the group's eye and the palette.
use std::net::IpAddr;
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
            self.picture = Some(Arc::new(Image::from_bytes(ImageFormat::Svg, self.text.as_bytes().to_vec())));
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

/// Where the preview takes the picture `uri` names: beside the document (`/`: from the project's root, as on GitHub),
/// or on the web. Only this view loads from the web: the app has no HTTP client, so no other Markdown can.
fn picture(uri: &str, dir: &Path, root: &Path, remote: bool) -> ImageSource {
    if uri.starts_with("https://") || uri.starts_with("http://") {
        let url = SharedString::from(uri.to_string());
        return ImageSource::Custom(Arc::new(move |window, cx| {
            if !remote {
                return Some(Err(ImageCacheError::Asset("restricted".into())));
            }
            match window.use_asset::<RemoteImage>(&url, cx)? {
                Some(image) => image.use_render_image(window, cx).map(Ok),
                None => Some(Err(ImageCacheError::Asset(url.clone()))),
            }
        }));
    }
    if uri.starts_with("data:") {
        return ImageSource::Custom(Arc::new(|_, _| None));
    }
    match local_picture(uri, dir, root) {
        Some(file) => ImageSource::from(file),
        None => ImageSource::Custom(Arc::new(|_, _| None)),
    }
}

/// The file a relative address names. Never a network share or a drive: opening `\\host\share` would send the user's
/// Windows credentials to whoever wrote the document.
fn local_picture(uri: &str, dir: &Path, root: &Path) -> Option<PathBuf> {
    let path = percent_decode(uri.split(['#', '?']).next().unwrap_or_default());
    let (base, rest) = match path.starts_with(['/', '\\']) {
        true => (root, path.trim_start_matches(['/', '\\'])),
        false => (dir, path.as_str()),
    };
    let relative = !rest.contains(':') && !Path::new(rest).components().any(|c| matches!(c, std::path::Component::Prefix(_) | std::path::Component::RootDir));
    relative.then(|| base.join(rest))
}

/// A picture of the web, once per address.
struct RemoteImage;

impl Asset for RemoteImage {
    type Source = SharedString;
    type Output = Option<Arc<Image>>;

    fn load(url: SharedString, cx: &mut App) -> impl std::future::Future<Output = Self::Output> + Send + 'static {
        // The app's runtime, the same for every window.
        // shortcut: fetched once per run and kept, a failure too; a cache that expires if documents' pictures change often.
        let fetching = cx.global::<Restoring>().project.shell().spawn(fetch(url));
        async move { fetching.await.flatten() }
    }
}

/// An address of the internet: a document must not make the IDE call this machine or its network.
fn public(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(a) => {
            let [first, second, ..] = a.octets();
            !(a.is_loopback() || a.is_private() || a.is_link_local() || a.is_broadcast() || a.is_multicast() || first == 0 || (first == 100 && second & 0xc0 == 64))
        }
        IpAddr::V6(a) => !(a.is_loopback() || a.is_unspecified() || a.is_multicast() || a.is_unique_local() || a.is_unicast_link_local()),
    }
}

/// Not an address written out as a private one; a name is checked once resolved (`PublicOnly`).
fn reachable(url: &reqwest::Url) -> bool {
    matches!(url.scheme(), "http" | "https") && url.host_str().is_some_and(|h| h.trim_matches(['[', ']']).parse().map_or(true, public))
}

/// Resolves a name to its public addresses only, the ones then connected to.
struct PublicOnly;

impl reqwest::dns::Resolve for PublicOnly {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        Box::pin(async move {
            let found: Vec<_> = tokio::net::lookup_host((name.as_str(), 0)).await?.filter(|a| public(a.ip())).collect();
            if found.is_empty() {
                return Err("not a public address".into());
            }
            Ok(Box::new(found.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

/// 10 MB and 15 s at most.
async fn fetch(url: SharedString) -> Option<Arc<Image>> {
    let url = reqwest::Url::parse(&url).ok().filter(reachable)?;
    let redirects = reqwest::redirect::Policy::custom(|a| if a.previous().len() < 5 && reachable(a.url()) { a.follow() } else { a.stop() });
    // shortcut: behind an HTTP proxy, the proxy resolves the names; check there if that network matters.
    let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(15)).user_agent("Absinthe").redirect(redirects).dns_resolver(Arc::new(PublicOnly)).build().ok()?;
    let mut response = client.get(url).send().await.ok()?.error_for_status().ok()?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        bytes.extend_from_slice(&chunk);
        if bytes.len() > 10 << 20 {
            return None;
        }
    }
    Some(Arc::new(Image::from_bytes(format_of(&bytes), bytes)))
}

/// By its first bytes; what is none of the pictures is read as SVG (a badge).
fn format_of(bytes: &[u8]) -> ImageFormat {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => ImageFormat::Png,
        [0xFF, 0xD8, ..] => ImageFormat::Jpeg,
        [b'G', b'I', b'F', b'8', ..] => ImageFormat::Gif,
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => ImageFormat::Webp,
        [b'B', b'M', ..] => ImageFormat::Bmp,
        _ => ImageFormat::Svg,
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
        // A restricted project loads nothing from the network: a picture's address says who opened the file.
        let remote = self.wb.upgrade().is_some_and(|w| !w.read(cx).restricted);
        let base = self.path.parent().map(Path::to_path_buf).unwrap_or_default();
        let root = self.wb.upgrade().map(|w| w.read(cx).project.root.clone()).unwrap_or_default();
        let doc = TextView::markdown(SharedString::from(format!("preview-{}", self.path.display())), self.text.clone())
            .image_source(move |uri| picture(uri, &base, &root, remote))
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
    fn a_picture_is_never_taken_from_a_network_share() {
        let (dir, root) = (super::Path::new("p/docs"), super::Path::new("p"));
        let at = |uri| super::local_picture(uri, dir, root);
        assert_eq!(at("img/a%20b.png?raw=true"), Some(dir.join("img/a b.png")));
        for uri in ["/logo.png", "///logo.png"] {
            assert_eq!(at(uri), Some(root.join("logo.png")));
        }
        assert_eq!(at("%5C%5Chost%5Cshare%5Ca.png"), Some(root.join("host\\share\\a.png")));
        assert_eq!(at("file://host/a.png"), None);
        assert_eq!(at("C:/a.png"), None);
    }

    #[test]
    fn a_picture_is_never_fetched_from_this_network() {
        let ok = |u: &str| super::reachable(&reqwest::Url::parse(u).unwrap());
        for url in ["http://127.0.0.1/a", "http://0x7f.1/a", "http://192.168.1.1/a", "http://169.254.169.254/a", "http://[::1]/a", "http://[::ffff:10.0.0.1]/a", "file:///a"] {
            assert!(!ok(url), "{url}");
        }
        assert!(ok("https://img.shields.io/a.svg") && ok("http://1.1.1.1/a"));
    }

    #[test]
    fn a_picture_is_known_by_its_first_bytes() {
        assert_eq!(super::format_of(b"\x89PNG\r\n"), super::ImageFormat::Png);
        assert_eq!(super::format_of(b"<svg xmlns"), super::ImageFormat::Svg);
    }

    #[test]
    fn link_paths_are_decoded() {
        assert_eq!(percent_decode("mon%20fichier.md"), "mon fichier.md");
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%zz"), "%zz");
    }
}
