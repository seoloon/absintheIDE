//! « Routes » (left column): the pages of the project's Next.js apps (`app/**/page.tsx`,
//! `pages/**`), by URL; a click opens the page's file. The activity bar's button and the palette's `view.routes`.
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use absinthe_i18n::tr;
use absinthe_project::next_routes::App as NextApp;
use gpui_kit::assets::IconName;
use gpui_kit::component::dock::{register_panel, BasePanel, DockPlacement, Panel, PanelEvent, PanelId};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::*;

use super::{add, handle, Restoring, Workbench};
use crate::ui::menu::{self, Entry};
use crate::ui::{icon, icon_button, Side, Tipped as _};

type Slot = Rc<RefCell<Option<(PanelId, WeakEntity<RoutesPanel>)>>>;

#[derive(Default)]
struct Slots(HashMap<AnyWindowHandle, Slot>);

impl Global for Slots {}

fn slot(window: &Window, cx: &mut App) -> Slot {
    cx.default_global::<Slots>().0.entry(window.window_handle()).or_default().clone()
}

pub(super) fn register(cx: &mut App) {
    register_panel(cx, "routes", |_, window, cx| {
        let wb = cx.global::<Restoring>().workbench.clone();
        let project = cx.global::<Restoring>().project.clone();
        let panel = cx.new(|cx| RoutesPanel::new(wb, project, cx));
        *slot(window, cx).borrow_mut() = Some((PanelId::from(panel.entity_id()), panel.downgrade()));
        handle(panel)
    });
}

impl Workbench {
    fn routes_panel(&self, window: &Window, cx: &mut App) -> Option<(PanelId, WeakEntity<RoutesPanel>)> {
        let shown = slot(window, cx).borrow().clone();
        shown.filter(|(id, _)| self.area.read(cx).panel(*id).is_some())
    }

    /// « Routes »: the one already open, or a new one in the left column (256 px, as the explorer).
    pub(super) fn show_routes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((id, _)) = self.routes_panel(window, cx) {
            return self.area.update(cx, |a, cx| a.select_panel(id, window, cx));
        }
        let (wb, project) = (cx.weak_entity(), self.project.clone());
        let panel = cx.new(|cx| RoutesPanel::new(wb, project, cx));
        *slot(window, cx).borrow_mut() = Some((PanelId::from(panel.entity_id()), panel.downgrade()));
        add(&self.area, panel, DockPlacement::Left, Some(px(256.)), window, cx);
    }

    /// The activity bar's « Routes Next.js »: shown or closed.
    pub(super) fn toggle_routes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.routes_panel(window, cx) {
            Some((_, p)) if p.upgrade().is_some_and(|p| p.read(cx).shown) => self.close_panel(p, window, cx),
            _ => self.show_routes(window, cx),
        }
    }

    /// The project's files changed: the open panel reads the routes again.
    pub(super) fn routes_changed(&self, window: &Window, cx: &mut App) {
        if let Some(p) = self.routes_panel(window, cx).and_then(|(_, p)| p.upgrade()) {
            p.update(cx, |p, cx| p.files_changed(cx));
        }
    }

    pub(super) fn routes_shown(&self, window: &Window, cx: &mut App) -> bool {
        self.routes_panel(window, cx).and_then(|(_, p)| p.upgrade()).is_some_and(|p| p.read(cx).shown)
    }
}

/// `path` from `base`, `/`-separated (`relativePath`); empty for `base` itself.
fn relative(path: &Path, base: &Path) -> String {
    path.strip_prefix(base).map_or_else(|_| path.display().to_string(), |r| r.to_string_lossy().replace('\\', "/"))
}

pub struct RoutesPanel {
    wb: WeakEntity<Workbench>,
    project: crate::shell::Project,
    apps: Option<Vec<NextApp>>,
    error: Option<String>,
    shown: bool,
    focus: FocusHandle,
    _loading: Option<Task<()>>,
}

impl EventEmitter<PanelEvent> for RoutesPanel {}

impl RoutesPanel {
    fn new(wb: WeakEntity<Workbench>, project: crate::shell::Project, cx: &mut Context<Self>) -> Self {
        let mut this = Self { wb, project, apps: None, error: None, shown: false, focus: cx.focus_handle(), _loading: None };
        this.load(cx);
        this
    }

    /// Pages added, renamed or deleted (the watcher): read again once the changes stop for 300 ms.
    pub(super) fn files_changed(&mut self, cx: &mut Context<Self>) {
        self._loading = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(300)).await;
            this.update(cx, |this, cx| this.load(cx)).ok();
        }));
    }

    /// `next_routes`: the apps (folders with a `next.config.*`) and their pages, read off the UI.
    fn load(&mut self, cx: &mut Context<Self>) {
        let root = self.project.root.clone();
        let scanning = self.project.shell().spawn(async move { tokio::task::spawn_blocking(move || absinthe_project::next_routes::scan(&root)).await });
        self._loading = Some(cx.spawn(async move |this, cx| {
            let found = scanning.await;
            this.update(cx, |this, cx| {
                match found {
                    Some(Ok(apps)) => (this.apps, this.error) = (Some(apps), None),
                    Some(Err(e)) => this.error = Some(e.to_string()),
                    None => this.error = Some("cancelled".into()),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn open(&self, file: PathBuf, window: &mut Window, cx: &mut App) {
        self.wb.update(cx, |w, cx| w.open(file, None, window, cx)).ok();
    }

    fn panel_items(&self, cx: &Context<Self>) -> Vec<Entry> {
        let view = cx.entity().downgrade();
        let urls: Vec<String> = self.apps.iter().flatten().flat_map(|a| a.routes.iter().map(|r| r.url.clone())).collect();
        vec![
            Entry::item(tr!("routesPanel.refresh"), move |_, cx| drop(view.update(cx, |p, cx| p.load(cx)))).icon(IconName::RefreshCw),
            Entry::item(tr!("routesPanel.copy_all_urls"), {
                let all = urls.join("\n");
                move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(all.clone()))
            })
            .icon(IconName::Copy)
            .disabled(urls.is_empty()),
        ]
    }

    fn route_items(&self, url: String, file: PathBuf, cx: &Context<Self>) -> Vec<Entry> {
        let copy = |text: String| move |_: &mut Window, cx: &mut App| cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
        let (view, wb) = (cx.entity().downgrade(), self.wb.clone());
        let rel = relative(&file, &self.project.root);
        let mut items = vec![
            {
                let (view, file) = (view.clone(), file.clone());
                Entry::item(tr!("routesPanel.open"), move |window, cx| drop(view.update(cx, |p, cx| p.open(file.clone(), window, cx)))).icon(IconName::FileText)
            },
            Entry::Separator,
            Entry::item(tr!("routesPanel.copy_url"), copy(url)).icon(IconName::Copy),
            Entry::item(tr!("routesPanel.copy_path"), copy(file.display().to_string())).icon(IconName::Copy),
            Entry::item(tr!("routesPanel.copy_relative_path"), copy(rel)).icon(IconName::Copy),
            Entry::Separator,
            {
                let file = file.clone();
                Entry::item(tr!("routesPanel.reveal_in_the_ide_explorer"), move |window, cx| drop(wb.update(cx, |w, cx| w.reveal_file(file.clone(), window, cx)))).icon(IconName::ListTree)
            },
            Entry::item(crate::editor::reveal_label(), move |_, cx| cx.reveal_path(&file)).icon(IconName::FolderOpen),
            Entry::Separator,
        ];
        items.extend(self.panel_items(cx));
        items
    }
}

impl Focusable for RoutesPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BasePanel for RoutesPanel {
    fn panel_name(&self) -> &'static str {
        "routes"
    }

    fn set_active(&mut self, active: bool, _: &mut Window, cx: &mut Context<Self>) {
        if active && !self.shown && self.apps.is_some() {
            self.load(cx);
        }
        self.shown = active;
        cx.notify();
    }
}

impl Panel for RoutesPanel {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        h_flex().gap_2().child(icon(IconName::Route, 14.).flex_shrink_0()).child("Routes")
    }

    fn title_bar(&self, _: &App) -> bool {
        false
    }
}

impl Render for RoutesPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let t = crate::style::tokens(cx);
        let muted = theme.muted_foreground;
        let heading = h_flex()
            .id("routes-heading")
            .h_9()
            .flex_shrink_0()
            .items_center()
            .gap_2()
            .pl(px(14.))
            .pr(px(10.))
            .text_size(px(11.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(muted)
            .child(div().flex_1().truncate().child("ROUTES"))
            .child(icon_button("routes-refresh", IconName::RefreshCw, 24., 16., cx).tip(Side::Bottom, tr!("routesPanel.refresh"), None::<&str>).on_click(cx.listener(|this, _, _, cx| this.load(cx))));
        let note = |text: String, color: Hsla| div().px_2().py_1().text_size(px(12.5)).text_color(color).child(text);
        let root = self.project.root.clone();
        let mut list = v_flex().id("routes-list").flex_1().min_h_0().overflow_y_scroll().px_2().pb_2();
        if let Some(e) = &self.error {
            list = list.child(note(e.clone(), theme.danger).text_size(px(12.)));
        }
        let apps = self.apps.clone().unwrap_or_default();
        if self.apps.is_some() && apps.is_empty() {
            list = list.child(note(tr!("routesPanel.no_next_js_application_in").into(), muted));
        }
        let several = apps.len() > 1;
        for (a, app) in apps.iter().enumerate() {
            if several || app.dir != root {
                let name = Some(relative(&app.dir, &root)).filter(|r| !r.is_empty()).unwrap_or_else(|| self.project.name.clone());
                list = list.child(h_flex().h(px(26.)).items_center().px_2().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).child(name));
            }
            if app.routes.is_empty() {
                list = list.child(note(tr!("routesPanel.no_page_app_page_tsx").into(), muted));
            }
            for (i, r) in app.routes.iter().enumerate() {
                let file = PathBuf::from(&r.file);
                let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let kind = crate::style::file_type(&name, &t, muted, theme.primary);
                let (open, menu_file, url) = (file.clone(), file.clone(), r.url.clone());
                list = list.child(
                    h_flex()
                        .id(("route", a * 100_000 + i))
                        .h(px(26.))
                        .flex_shrink_0()
                        .items_center()
                        .gap(px(6.))
                        .whitespace_nowrap()
                        .rounded(px(6.))
                        .px_2()
                        .text_size(px(12.5))
                        .hover(|s| s.bg(theme.list_hover))
                        .tip(Side::Right, relative(&file, &root), None::<&str>)
                        .child(match kind {
                            Some((label, color)) => crate::style::badge(label, color, 14.).into_any_element(),
                            None => div().w(px(14.)).flex_shrink_0().into_any_element(),
                        })
                        .child(div().flex_shrink_0().font_family("JetBrains Mono").text_size(px(12.)).child(r.url.clone()))
                        .child(div().min_w_0().truncate().text_size(px(11.5)).text_color(muted).child(relative(&file, &app.dir)))
                        .on_click(cx.listener(move |this, _, window, cx| this.open(open.clone(), window, cx)))
                        .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                            let items = this.route_items(url.clone(), menu_file.clone(), cx);
                            menu::show(items, e.position, false, window, cx);
                            cx.stop_propagation();
                        })),
                );
            }
        }
        // The empty space and an app's header: « Actualiser », « Copier toutes les URL ».
        let list = list.on_mouse_down(MouseButton::Right, cx.listener(|this, e: &MouseDownEvent, window, cx| {
            let items = this.panel_items(cx);
            menu::show(items, e.position, false, window, cx);
        }));
        v_flex().size_full().bg(theme.background).track_focus(&self.focus).child(gpui_kit::component::dock::header_drag(heading, cx.entity_id(), cx)).child(list)
    }
}
