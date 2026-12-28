//! « Réglages »: a modal, in a project window as on the home (without « Agents » there): the categories and a search
//! on the left, the chosen page on the right. Changes apply at once to every window.
use std::path::PathBuf;
use std::sync::Arc;

use absinthe_core::settings::Settings;
use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::keymap;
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

/// A category, in the order of the list. `General`, `Editor`, `Languages`, `Git`, `Terminal` and `Data` are the pages
/// `general::General` draws.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    General,
    Editor,
    Keys,
    Languages,
    Git,
    Terminal,
    Plugins,
    /// The same page as « Plugins », on the packages that only colour (`Manifest::is_theme`).
    Themes,
    Modules,
    Agents,
    Mcp,
    Security,
    Updates,
    Data,
}

impl Tab {
    /// The list, under its headings.
    const GROUPS: [&'static [Tab]; 4] =
        [&[Tab::General, Tab::Editor, Tab::Keys], &[Tab::Languages, Tab::Git, Tab::Terminal], &[Tab::Plugins, Tab::Themes, Tab::Modules, Tab::Agents, Tab::Mcp], &[Tab::Security, Tab::Updates, Tab::Data]];

    fn group(n: usize) -> &'static str {
        match n {
            0 => absinthe_i18n::tr!("rs.app.settings.preferences"),
            1 => absinthe_i18n::tr!("rs.app.settings.development"),
            2 => absinthe_i18n::tr!("rs.app.settings.extensions"),
            _ => absinthe_i18n::tr!("rs.app.settings.system"),
        }
    }

    /// « Git », « Terminal », « Modules », « Plugins », « Agents » and « MCP » are the same words in every language.
    fn label(self) -> &'static str {
        match self {
            Tab::General => absinthe_i18n::tr!("settingsPanel.general"),
            Tab::Editor => absinthe_i18n::tr!("settingsForm.editor"),
            Tab::Keys => absinthe_i18n::tr!("settingsPanel.shortcuts"),
            Tab::Languages => absinthe_i18n::tr!("importExport.languages"),
            Tab::Git => "Git",
            Tab::Terminal => "Terminal",
            Tab::Plugins => "Plugins",
            Tab::Themes => absinthe_i18n::tr!("rs.app.plugins.themes"),
            Tab::Modules => "Modules",
            Tab::Agents => "Agents",
            Tab::Mcp => "MCP",
            Tab::Security => absinthe_i18n::tr!("settingsPanel.security"),
            Tab::Updates => absinthe_i18n::tr!("settingsPanel.updates"),
            Tab::Data => absinthe_i18n::tr!("rs.app.settings.data"),
        }
    }

    fn icon(self) -> IconName {
        match self {
            Tab::General => IconName::Settings2,
            Tab::Editor => IconName::Code,
            Tab::Keys => IconName::Keyboard,
            Tab::Languages => IconName::Braces,
            Tab::Git => IconName::GitBranch,
            Tab::Terminal => IconName::SquareTerminal,
            Tab::Plugins => IconName::Package,
            Tab::Themes => IconName::Palette,
            Tab::Modules => IconName::Boxes,
            Tab::Agents => IconName::Sparkles,
            Tab::Mcp => IconName::Plug,
            Tab::Security => IconName::ShieldCheck,
            Tab::Updates => IconName::CircleArrowUp,
            Tab::Data => IconName::Database,
        }
    }

    fn general(self) -> bool {
        matches!(self, Tab::General | Tab::Editor | Tab::Languages | Tab::Git | Tab::Terminal | Tab::Data)
    }

    /// What the search finds a page by, when `General` does not draw it: its name and what is set there.
    fn words(self) -> String {
        let words = match self {
            Tab::Keys => {
                let titles = keymap::BINDINGS.iter().map(|b| keymap::title(b.id).to_string()).collect::<Vec<_>>().join(" ");
                format!("{} {titles}", absinthe_i18n::tr!("rs.app.settings.words_keys"))
            }
            Tab::Plugins => absinthe_i18n::tr!("rs.app.settings.words_plugins").into(),
            Tab::Themes => absinthe_i18n::tr!("rs.app.settings.words_themes").into(),
            Tab::Modules => absinthe_i18n::tr!("rs.app.settings.words_modules").into(),
            Tab::Agents => absinthe_i18n::tr!("rs.app.settings.words_agents").into(),
            Tab::Mcp => absinthe_i18n::tr!("rs.app.settings.words_mcp").into(),
            Tab::Security => absinthe_i18n::tr!("rs.app.settings.words_security").into(),
            Tab::Updates => absinthe_i18n::tr!("rs.app.settings.words_updates").into(),
            _ => String::new(),
        };
        format!("{} {words}", self.label())
    }
}

/// Every word of `query` is somewhere in `texts`, whatever the capitals and accents.
fn matches(query: &str, texts: &[&str]) -> bool {
    let fold = |s: &str| {
        s.to_lowercase()
            .chars()
            .map(|c| match c {
                'à' | 'â' | 'ä' => 'a',
                'é' | 'è' | 'ê' | 'ë' => 'e',
                'î' | 'ï' => 'i',
                'ô' | 'ö' => 'o',
                'ù' | 'û' | 'ü' => 'u',
                'ç' => 'c',
                c => c,
            })
            .collect::<String>()
    };
    let text = fold(&texts.join(" "));
    fold(query).split_whitespace().all(|word| text.contains(word))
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

/// `SettingsTabs`: the categories, the search and the chosen page.
pub struct SettingsTabs {
    tab: Tab,
    /// On the home: no « Agents » (they start in a project's terminal).
    home: bool,
    search: Entity<InputState>,
    general: Entity<general::General>,
    keys: Entity<keys::Keys>,
    modules: Entity<modules::Modules>,
    plugins: Entity<plugins::Plugins>,
    mcp: Entity<mcp::Mcp>,
    security: Entity<security::Security>,
    updates: Entity<updates::Updates>,
    /// Made when the page is first shown: it runs each agent's version command (`agents_detect` on mount).
    agents: Option<Entity<agents::Agents>>,
    shell: Arc<Shell>,
    /// The page's scroll: back to the top on another page.
    scroll: ScrollHandle,
    _subs: [Subscription; 2],
}

impl SettingsTabs {
    pub fn new(shell: Arc<Shell>, tab: Tab, home: bool, root: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(absinthe_i18n::tr!("rs.app.settings.search")));
        let general = cx.new(|cx| general::General::new(shell.clone(), window, cx));
        let keys = cx.new(|cx| keys::Keys::new(shell.clone(), window, cx));
        let modules = cx.new(|cx| modules::Modules::new(shell.clone(), cx));
        let plugins = cx.new(|cx| plugins::Plugins::new(shell.clone(), root.clone(), window, cx));
        let mcp = cx.new(|_| mcp::Mcp::new(shell.clone(), root));
        let security = cx.new(|_| security::Security::new(shell.clone()));
        let updates = cx.new(|_| updates::Updates::new(shell.clone()));
        // A page that changes height (its content read late) makes the panel check its overflow again.
        cx.observe(&general, |_, _, cx| cx.notify()).detach();
        cx.observe(&keys, |_, _, cx| cx.notify()).detach();
        cx.observe(&modules, |_, _, cx| cx.notify()).detach();
        plugins.update(cx, |p, cx| p.show_kind(tab == Tab::Themes, cx));
        cx.observe(&plugins, |_, _, cx| cx.notify()).detach();
        cx.observe(&mcp, |_, _, cx| cx.notify()).detach();
        cx.observe(&security, |_, _, cx| cx.notify()).detach();
        let subs = [
            cx.subscribe(&search, |this, _, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    this.scroll.set_offset(point(px(0.), px(0.)));
                    this.sync(cx);
                }
            }),
            // A search result on another page: there, its list filtered the same way for the shortcuts.
            cx.subscribe_in(&general, window, |this, _, jump: &general::Jump, window, cx| {
                let query = this.search.read(cx).value();
                if jump.0 == Tab::Keys && keymap::BINDINGS.iter().any(|b| matches(&query, &[&keymap::title(b.id)])) {
                    this.keys.update(cx, |k, cx| k.filter(query, window, cx));
                }
                this.choose(jump.0, window, cx);
            }),
        ];
        let mut this = Self { tab, home, search, general, keys, modules, plugins, mcp, security, updates, agents: None, shell, scroll: ScrollHandle::new(), _subs: subs };
        this.sync(cx);
        this
    }

    /// `askSettingsTab`: a command asked for this page.
    pub fn show(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.tab = tab;
        if matches!(tab, Tab::Plugins | Tab::Themes) {
            self.plugins.update(cx, |p, cx| p.show_kind(tab == Tab::Themes, cx));
        }
        self.scroll.set_offset(point(px(0.), px(0.)));
        self.sync(cx);
    }

    /// A category clicked: the search gives way to it.
    fn choose(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |s, cx| s.set_value("", window, cx));
        self.show(tab, cx);
    }

    /// `General` told which of its pages to draw, or what is searched and which other pages answer.
    fn sync(&mut self, cx: &mut Context<Self>) {
        let query = self.search.read(cx).value().trim().to_string();
        let others: Vec<Tab> = if query.is_empty() { Vec::new() } else { self.tabs().filter(|t| !t.general() && matches(&query, &[&t.words()])).collect() };
        let page = self.tab;
        self.general.update(cx, |g, cx| g.set_view(page, query, others, cx));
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
        Tab::GROUPS.into_iter().flatten().copied().filter(move |t| !(home && *t == Tab::Agents))
    }
}

impl Render for SettingsTabs {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let searching = !self.search.read(cx).value().trim().is_empty();
        let shown = if self.tabs().any(|t| t == self.tab) { self.tab } else { Tab::General };
        let focused = self.search.read(cx).focus_handle(cx).contains_focused(window, cx);
        let muted = theme.muted_foreground;
        let field = h_flex()
            .h_8()
            .flex_shrink_0()
            .items_center()
            .rounded(px(8.))
            .border_1()
            .border_color(if focused { theme.primary } else { theme.border })
            .when(!focused, |s| s.hover(move |s| s.border_color(muted)))
            .bg(crate::style::tokens(cx).surface_raised)
            .px_2p5()
            .text_size(px(13.))
            .child(Input::new(&self.search).appearance(false).px_0());
        let home = self.home;
        let groups = Tab::GROUPS.into_iter().enumerate().map(|(n, group)| {
            v_flex()
                .gap(px(1.))
                .child(section(Tab::group(n), true, cx).pt_3().px_2p5())
                .children(group.iter().copied().filter(|t| !(home && *t == Tab::Agents)).map(|t| {
                    let on = !searching && t == shown;
                    let (fg, hover, active) = (theme.foreground, theme.list_hover, theme.list_active);
                    h_flex()
                        .id(SharedString::from(format!("settings-tab-{t:?}")))
                        .h(px(28.))
                        .flex_shrink_0()
                        .px_2p5()
                        .items_center()
                        .gap_2()
                        .rounded(px(8.))
                        .text_size(px(13.))
                        .map(|s| if on { s.bg(active).text_color(fg).font_weight(FontWeight::MEDIUM) } else { s.text_color(muted).hover(move |s| s.bg(hover).text_color(fg)) })
                        .child(icon(t.icon(), 14.))
                        .child(t.label())
                        .on_click(cx.listener(move |this, _, window, cx| this.choose(t, window, cx)))
                }))
        }).collect::<Vec<_>>();
        let content = match shown {
            _ if searching => self.general.clone().into_any_element(),
            t if t.general() => self.general.clone().into_any_element(),
            Tab::Keys => self.keys.clone().into_any_element(),
            Tab::Modules => self.modules.clone().into_any_element(),
            Tab::Plugins | Tab::Themes => self.plugins.clone().into_any_element(),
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
            _ => self.updates.clone().into_any_element(),
        };
        let title = if searching { absinthe_i18n::tr!("rs.app.settings.results") } else { shown.label() };
        // The corners of the modal: a background would show square past them.
        let radius = theme.radius_lg - px(1.);
        h_flex()
            .size_full()
            .items_start()
            .child(
                v_flex()
                    .w(px(200.))
                    .h_full()
                    .flex_shrink_0()
                    .rounded_tl(radius)
                    .rounded_bl(radius)
                    .border_r_1()
                    .border_color(theme.border)
                    .bg(crate::style::tokens(cx).surface_raised.opacity(0.4))
                    .p_3()
                    .child(div().px_2p5().pb_3().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(absinthe_i18n::tr!("settingsPanel.settings")))
                    .child(field)
                    .child(v_flex().id("settings-categories").flex_1().min_h_0().overflow_y_scroll().children(groups)),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(div().flex_shrink_0().px_6().pt_4().pb_3().border_b_1().border_color(theme.border).text_size(px(16.)).line_height(px(24.)).font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .child(div().id("settings-page").size_full().overflow_y_scroll().track_scroll(&self.scroll).px_6().pt_3().pb_6().child(content))
                            .child(gpui_kit::component::scroll::Scrollbar::vertical(&self.scroll)),
                    ),
            )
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

/// « Réglages »: a modal 960 × 640 px at most, the same size on every page.
pub struct SettingsDialog {
    tabs: Entity<SettingsTabs>,
}

impl SettingsDialog {
    /// On `tab`; `root` is the window's project (none on the home: no « Agents »). Already open on top: that one.
    pub fn open(shell: Arc<Shell>, tab: Tab, root: Option<PathBuf>, window: &mut Window, cx: &mut App) -> Entity<SettingsTabs> {
        if let Some(open) = crate::ui::modal::top(window, cx).and_then(|v| v.downcast::<SettingsDialog>().ok()) {
            let tabs = open.read(cx).tabs.clone();
            tabs.update(cx, |t, cx| t.show(tab, cx));
            return tabs;
        }
        let view = cx.new(|cx| {
            let tabs = cx.new(|cx| SettingsTabs::new(shell, tab, root.is_none(), root, window, cx));
            cx.observe(&tabs, |_, _, cx| cx.notify()).detach();
            SettingsDialog { tabs }
        });
        let tabs = view.read(cx).tabs.clone();
        crate::ui::modal::open(view.into(), 960., 0., window, cx);
        tabs
    }
}

impl Render for SettingsDialog {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().h(px(640.).min(window.viewport_size().height * 0.9)).child(self.tabs.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn a_search_ignores_capitals_and_accents_and_takes_every_word() {
        assert!(matches("memoire serveurs", &["Mémoire maximale", "des SERVEURS de langage"]));
        assert!(matches("Thème", &["theme"]));
        assert!(!matches("memoire git", &["Mémoire maximale"]));
    }
}
