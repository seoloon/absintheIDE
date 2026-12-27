//! « Réglages »: a dock panel in a project window, the same tabs in a dialog on the
//! home (without « Agents »). Changes apply at once to every window.
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use absinthe_core::settings::Settings;
use gpui_kit::assets::IconName;
use gpui_kit::component::dock::{BasePanel, Panel, PanelEvent};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::shell::Shell;
use crate::ui::icon;

mod agents;
pub mod diagnostics;
mod general;
pub(crate) use general::decimal;
pub mod keys;
mod mcp;
pub(crate) mod modules;
pub use modules::state_label;
mod plugins;
mod security;
mod updates;

/// `SettingsTab`, in the order of the tab list.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    General,
    Keys,
    Modules,
    Plugins,
    Agents,
    Mcp,
    Security,
    Updates,
}

impl Tab {
    const ALL: [Tab; 8] = [Tab::General, Tab::Keys, Tab::Modules, Tab::Plugins, Tab::Agents, Tab::Mcp, Tab::Security, Tab::Updates];

    /// « Modules », « Plugins », « Agents » and « MCP » are the same words in every language (as in the TSX).
    fn label(self) -> &'static str {
        match self {
            Tab::General => absinthe_i18n::tr!("settingsPanel.general"),
            Tab::Keys => absinthe_i18n::tr!("settingsPanel.shortcuts"),
            Tab::Modules => "Modules",
            Tab::Plugins => "Plugins",
            Tab::Agents => "Agents",
            Tab::Mcp => "MCP",
            Tab::Security => absinthe_i18n::tr!("settingsPanel.security"),
            Tab::Updates => absinthe_i18n::tr!("settingsPanel.updates"),
        }
    }
}

/// The settings every window shows, as last written.
struct Current(Settings);

impl Global for Current {}

pub fn current(shell: &Shell, cx: &mut App) -> Settings {
    if !cx.has_global::<Current>() {
        cx.set_global(Current(shell.store.load_settings()));
    }
    cx.global::<Current>().0.clone()
}

/// `updateSettings`: written, then the language, the theme and the size applied to every window.
pub fn update(shell: &Shell, change: impl FnOnce(&mut Settings), cx: &mut App) {
    let before = current(shell, cx);
    let after = shell.update_settings(change);
    if before.language != after.language {
        absinthe_i18n::set_language(&after.language);
        gpui_kit::component::set_locale(absinthe_i18n::language());
        #[cfg(target_os = "macos")]
        crate::macos::menus(cx);
        #[cfg(target_os = "macos")]
        crate::macos::menus(cx);
    }
    if before.theme != after.theme {
        crate::apply_theme(after.theme, cx);
    }
    #[cfg(windows)]
    if before.ui_scale != after.ui_scale {
        crate::zoom::set(after.ui_scale, cx);
    }
    cx.set_global(Current(after));
    cx.refresh_windows();
}

/// `SettingsTabs`: the tab list (`Tabs` of cscl-ui) and the chosen tab.
pub struct SettingsTabs {
    tab: Tab,
    /// On the home: no « Agents » (they start in a project's terminal).
    home: bool,
    general: Entity<general::General>,
    keys: Entity<keys::Keys>,
    modules: Entity<modules::Modules>,
    plugins: Entity<plugins::Plugins>,
    mcp: Entity<mcp::Mcp>,
    security: Entity<security::Security>,
    updates: Entity<updates::Updates>,
    /// Made when the tab is first shown: it runs each agent's version command (`agents_detect` on mount).
    agents: Option<Entity<agents::Agents>>,
    shell: Arc<Shell>,
    /// The tab list's own scroll: the wheel moves it sideways when it overflows, and never the page.
    strip: ScrollHandle,
}

impl SettingsTabs {
    pub fn new(shell: Arc<Shell>, tab: Tab, home: bool, root: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let general = cx.new(|cx| general::General::new(shell.clone(), window, cx));
        let keys = cx.new(|cx| keys::Keys::new(shell.clone(), window, cx));
        let modules = cx.new(|cx| modules::Modules::new(shell.clone(), cx));
        let plugins = cx.new(|cx| plugins::Plugins::new(shell.clone(), root.clone(), window, cx));
        let mcp = cx.new(|_| mcp::Mcp::new(shell.clone(), root));
        let security = cx.new(|_| security::Security::new(shell.clone()));
        let updates = cx.new(|_| updates::Updates::new(shell.clone()));
        // A tab that changes height (its content read late) makes the panel check its overflow again.
        cx.observe(&general, |_, _, cx| cx.notify()).detach();
        cx.observe(&keys, |_, _, cx| cx.notify()).detach();
        cx.observe(&modules, |_, _, cx| cx.notify()).detach();
        cx.observe(&plugins, |_, _, cx| cx.notify()).detach();
        cx.observe(&mcp, |_, _, cx| cx.notify()).detach();
        cx.observe(&security, |_, _, cx| cx.notify()).detach();
        Self { tab, home, general, keys, modules, plugins, mcp, security, updates, agents: None, shell, strip: ScrollHandle::new() }
    }

    /// `askSettingsTab`: a command asked for this tab.
    pub fn show(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.tab = tab;
        cx.notify();
    }

    /// « Plugins », on the page of `id` in the official catalogue (an `absinthe:` link).
    pub fn show_store(&mut self, id: String, cx: &mut Context<Self>) {
        self.show(Tab::Plugins, cx);
        self.plugins.update(cx, |p, cx| p.show_official(id, cx));
    }

    /// « Plugins », on the catalogue with what can be updated.
    pub fn show_updates(&mut self, cx: &mut Context<Self>) {
        self.show(Tab::Plugins, cx);
        self.plugins.update(cx, |p, cx| p.show_tab(true, cx));
    }

    fn tabs(&self) -> impl Iterator<Item = Tab> + use<> {
        let home = self.home;
        Tab::ALL.into_iter().filter(move |t| !(home && *t == Tab::Agents))
    }
}

impl Render for SettingsTabs {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let shown = if self.tabs().any(|t| t == self.tab) { self.tab } else { Tab::General };
        // Tabs hidden on a side: a fade and a chevron say so, and scroll to them. Known after layout: checked again then.
        let more = |strip: &ScrollHandle| (strip.offset().x < px(-0.5), strip.offset().x > px(0.5) - strip.max_offset().x);
        let (left, right) = more(&self.strip);
        let recheck = {
            let (strip, view) = (self.strip.clone(), cx.entity().downgrade());
            canvas(
                move |_, _, cx| {
                    if more(&strip) != (left, right) {
                        view.update(cx, |_, cx| cx.notify()).ok();
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_0()
        };
        let fade = |right: bool| {
            let (strip, bg) = (self.strip.clone(), theme.background);
            let (from, to) = if right { (0., 0.6) } else { (1., 0.4) };
            h_flex()
                .id(if right { "settings-tabs-right" } else { "settings-tabs-left" })
                .absolute()
                .top_0()
                .h(px(38.))
                .w_10()
                .items_center()
                .map(|s| if right { s.right_0().justify_end() } else { s.left_0() })
                .bg(linear_gradient(90., linear_color_stop(bg.opacity(1. - from), from.min(to)), linear_color_stop(bg.opacity(from), from.max(to))))
                .cursor_pointer()
                .occlude()
                .text_color(theme.muted_foreground)
                .hover(|s| s.text_color(theme.foreground))
                .child(icon(if right { IconName::ChevronRight } else { IconName::ChevronLeft }, 14.))
                .on_click(move |_, window, _| {
                    slide(&strip, px(if right { -160. } else { 160. }));
                    window.refresh();
                })
        };
        // `h-10 px-3 text-sm font-medium`, a 2 px underline over the list's 1 px border (`-mb-px`).
        let list = h_flex()
            .id("settings-tabs")
            .relative()
            .h_10()
            .gap_1()
            .overflow_x_scroll()
            .track_scroll(&self.strip)
            .on_scroll({
                let strip = self.strip.clone();
                move |e, window, cx| {
                    // Sideways only; a page that scrolls under a tab list that overflows is what this stops.
                    if strip.max_offset().x > px(0.) {
                        let d = e.delta.pixel_delta(window.line_height());
                        slide(&strip, if d.x != px(0.) { d.x } else { d.y });
                        cx.stop_propagation();
                        window.refresh();
                    }
                }
            })
            .children(self.tabs().map(|t| {
                let on = t == shown;
                let fg = theme.foreground;
                h_flex()
                    .id(SharedString::from(format!("settings-tab-{t:?}")))
                    .flex_shrink_0()
                    .h_10()
                    .px_3()
                    .items_center()
                    .whitespace_nowrap()
                    .border_b_2()
                    .text_size(px(14.))
                    .font_weight(FontWeight::MEDIUM)
                    .map(|s| if on { s.border_color(theme.primary).text_color(fg) } else { s.border_color(transparent_black()).text_color(theme.muted_foreground).hover(move |s| s.text_color(fg)) })
                    .child(t.label())
                    .on_click(cx.listener(move |this, _, _, cx| this.show(t, cx)))
            }));
        let content = match shown {
            Tab::General => self.general.clone().into_any_element(),
            Tab::Keys => self.keys.clone().into_any_element(),
            Tab::Modules => self.modules.clone().into_any_element(),
            Tab::Plugins => self.plugins.clone().into_any_element(),
            Tab::Agents => {
                let shell = self.shell.clone();
                self.agents
                    .get_or_insert_with(|| {
                        let agents = cx.new(|cx| agents::Agents::new(shell, cx));
                        cx.observe(&agents, |_, _, cx| cx.notify()).detach();
                        agents
                    })
                    .clone()
                    .into_any_element()
            }
            Tab::Mcp => self.mcp.clone().into_any_element(),
            Tab::Security => self.security.clone().into_any_element(),
            Tab::Updates => self.updates.clone().into_any_element(),
        };
        // The line stays still under the tabs, which scroll.
        let bar = div()
            .relative()
            .mb_5()
            .child(div().absolute().left_0().right_0().bottom_0().h(px(1.)).bg(theme.border))
            .child(list)
            .when(left, |s| s.child(fade(false)))
            .when(right, |s| s.child(fade(true)))
            .child(recheck);
        v_flex().w_full().child(bar).child(content)
    }
}

/// Moves the tab list sideways by `by`, within its ends.
fn slide(strip: &ScrollHandle, by: Pixels) {
    let mut at = strip.offset();
    at.x = (at.x + by).min(px(0.)).max(-strip.max_offset().x);
    strip.set_offset(at);
}

/// « Réglages » in the dock (one per window, in the centre like an editor).
pub struct SettingsPanel {
    pub tabs: Entity<SettingsTabs>,
    scroll: ScrollHandle,
    /// The panel's width at the last frame: `px-8` from 560 px (`@min-[560px]`), else `px-4`.
    width: Rc<Cell<Pixels>>,
    focus: FocusHandle,
}

impl SettingsPanel {
    pub fn new(shell: Arc<Shell>, tab: Tab, root: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let tabs = cx.new(|cx| SettingsTabs::new(shell, tab, false, Some(root), window, cx));
        cx.observe(&tabs, |_, _, cx| cx.notify()).detach();
        Self { tabs, scroll: ScrollHandle::new(), width: Rc::new(Cell::new(px(1000.))), focus: cx.focus_handle() }
    }
}

impl EventEmitter<PanelEvent> for SettingsPanel {}

impl Focusable for SettingsPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for SettingsPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let width = self.width.clone();
        let wide = width.get() >= px(560.);
        // 10 px for the scrollbar when the page overflows (GPUI draws it over the page).
        let overflows = self.scroll.max_offset().y > px(0.);
        // The overflow is known after layout: a tab whose height crosses the panel's draws again with the right margin.
        let (scroll, view) = (self.scroll.clone(), cx.entity().downgrade());
        let recheck = canvas(
            move |_, _, cx| {
                if (scroll.max_offset().y > px(0.)) != overflows {
                    view.update(cx, |_, cx| cx.notify()).ok();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_0();
        div()
            .size_full()
            .relative()
            .bg(theme.background)
            .track_focus(&self.focus)
            .child(canvas(move |b, _, _| width.set(b.size.width), |_, _, _, _| {}).absolute().size_full())
            .child(
                div().id("settings").size_full().overflow_y_scroll().track_scroll(&self.scroll).when(overflows, |s| s.pr(px(10.))).child(
                    v_flex()
                        .mx_auto()
                        .w_full()
                        .max_w(px(672.))
                        .px(px(if wide { 32. } else { 16. }))
                        .py_6()
                        .child(div().pb_3().text_size(px(18.)).line_height(px(28.)).font_weight(FontWeight::SEMIBOLD).child(absinthe_i18n::tr!("settingsPanel.settings")))
                        .child(self.tabs.clone()),
                ),
            )
            .child(gpui_kit::component::scroll::Scrollbar::vertical(&self.scroll))
            .child(recheck)
    }
}

impl BasePanel for SettingsPanel {
    fn panel_name(&self) -> &'static str {
        "settings"
    }
}

impl Panel for SettingsPanel {
    /// The `Settings2` icon, then « Réglages ».
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        h_flex().gap_2().child(icon(gpui_kit::assets::IconName::Settings2, 14.).flex_shrink_0()).child(absinthe_i18n::tr!("settingsPanel.settings"))
    }
}

/// A section title (`h2`): 11 px medium capitals, muted, 4 px under; 24 px above but for the first.
pub fn section(title: &str, first: bool, cx: &App) -> Div {
    div()
        .pb_1()
        .when(!first, |s| s.pt_6())
        .text_size(px(11.))
        .line_height(px(16.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(cx.theme().muted_foreground)
        .child(title.to_uppercase())
}

/// `Row`: the label and its hint on the left (220 px at least), the control on the right, or under them when there is no
/// room; a line above but for the first of its section.
pub fn row(label: impl Into<SharedString>, hint: Option<SharedString>, control: impl IntoElement, first: bool, cx: &App) -> Div {
    let theme = cx.theme();
    h_flex()
        .flex_wrap()
        .items_center()
        .gap_x_6()
        .gap_y_2()
        .py_3()
        .when(!first, |s| s.border_t_1().border_color(theme.border))
        .child(
            v_flex()
                .min_w(px(220.))
                .flex_1()
                .gap(px(2.))
                .child(div().text_size(px(13.)).line_height(px(20.)).child(label.into()))
                .children(hint.map(|h| div().text_size(px(12.)).line_height(px(16.)).text_color(theme.muted_foreground).child(h))),
        )
        .child(div().max_w_full().child(control))
}

/// « Réglages » of the home: the tabs without « Agents », in a modal 760 px wide at most, 90 % of the
/// window high at most, scrolled inside.
pub struct HomeSettings {
    tabs: Entity<SettingsTabs>,
    scroll: ScrollHandle,
}

impl HomeSettings {
    /// Already open on top: that one.
    pub fn open(shell: Arc<Shell>, window: &mut Window, cx: &mut App) -> Entity<SettingsTabs> {
        if let Some(open) = crate::ui::modal::top(window, cx).and_then(|v| v.downcast::<HomeSettings>().ok()) {
            return open.read(cx).tabs.clone();
        }
        let view = cx.new(|cx| {
            let tabs = cx.new(|cx| SettingsTabs::new(shell, Tab::General, true, None, window, cx));
            cx.observe(&tabs, |_, _, cx| cx.notify()).detach();
            HomeSettings { tabs, scroll: ScrollHandle::new() }
        });
        let tabs = view.read(cx).tabs.clone();
        crate::ui::modal::open(view.into(), 760., 0., window, cx);
        tabs
    }
}

impl Render for HomeSettings {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .relative()
            .child(
                div()
                    .id("home-settings")
                    .max_h(window.viewport_size().height * 0.9)
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .p_6()
                    .child(div().pb_4().text_size(px(16.)).line_height(px(24.)).font_weight(FontWeight::SEMIBOLD).child(absinthe_i18n::tr!("home.settings")))
                    .child(self.tabs.clone()),
            )
            .child(gpui_kit::component::scroll::Scrollbar::vertical(&self.scroll))
    }
}
