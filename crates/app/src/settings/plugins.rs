//! « Plugins » (`PluginsPanel.tsx`): the installed plugins, and the catalogues of signed indexes.
use std::sync::Arc;

use absinthe_plugins::store::{Installed, Store};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::shell::Shell;
use crate::ui::{button, switch, Variant};

pub struct Plugins {
    browse: bool,
    list: Vec<Installed>,
    indexes: Vec<String>,
    git: Entity<InputState>,
    index_url: Entity<InputState>,
    index_key: Entity<InputState>,
    _subs: Vec<Subscription>,
}

/// `badge`: where the plugin comes from.
fn badge(p: &Installed) -> &'static str {
    match &p.origin {
        _ if p.dev => absinthe_i18n::tr!("pluginsPanel.development"),
        None => absinthe_i18n::tr!("pluginsPanel.unverified_file"),
        Some(o) if o.starts_with("git:") => absinthe_i18n::tr!("pluginsPanel.unverified_git"),
        Some(_) => absinthe_i18n::tr!("pluginsPanel.signed_index"),
    }
}

impl Plugins {
    pub fn new(shell: Arc<Shell>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let data = shell.store.data_dir().to_path_buf();
        let list = Store::new(data.join("plugins")).list();
        // shortcut: the GPUI app keeps `plugin-indexes.json` in its data folder (the Tauri app in `<config>`).
        let indexes: Vec<serde_json::Value> = std::fs::read(data.join("plugin-indexes.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let indexes = indexes.iter().filter_map(|i| i["url"].as_str().map(str::to_string)).collect();
        let input = |placeholder: &'static str, window: &mut Window, cx: &mut Context<Self>| cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let git = input(absinthe_i18n::tr!("pluginsPanel.git_repository_address_https_or"), window, cx);
        let index_url = input("https://…/index.json", window, cx);
        let index_key = input(absinthe_i18n::tr!("pluginsPanel.minisign_public_key"), window, cx);
        let typed = |cx: &mut Context<Self>, i: &Entity<InputState>| {
            cx.subscribe(i, |_, _, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    cx.notify();
                }
            })
        };
        let subs = vec![typed(cx, &git), typed(cx, &index_url), typed(cx, &index_key)];
        Self { browse: false, list, indexes, git, index_url, index_key, _subs: subs }
    }
}

/// The panel's plain `input`: 13 px, 8 px inside, 30 px high, on the surface, 224 px at least.
fn input(state: &Entity<InputState>, cx: &App) -> Div {
    let theme = cx.theme();
    h_flex()
        .min_w(px(224.))
        .flex_1()
        .h(px(30.))
        .rounded(px(8.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.background)
        .px_2()
        .text_size(px(13.))
        .child(Input::new(state).appearance(false).px_0())
}

/// A muted 12 px line.
fn note(text: impl Into<SharedString>, cx: &App) -> Div {
    div().text_size(px(12.)).line_height(px(16.)).text_color(cx.theme().muted_foreground).child(text.into())
}

impl Render for Plugins {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let tab = |id: &'static str, label: &'static str, browse: bool, cx: &mut Context<Self>| {
            let on = self.browse == browse;
            button(id, label, if on { Variant::Primary } else { Variant::Ghost }, true, cx).on_click(cx.listener(move |this, _, _, cx| {
                this.browse = browse;
                cx.notify();
            }))
        };
        let tabs = h_flex()
            .gap(px(6.))
            .child(tab("plugins-installed", absinthe_i18n::tr!("pluginsPanel.installed"), false, cx))
            .child(tab("plugins-browse", absinthe_i18n::tr!("pluginsPanel.browse_and_update"), true, cx));
        // shortcut: installing, enabling, removing and the catalogues need the plugin runtime (`plugins_change`, `plugins_browse`
        // of the Tauri app), ported with the plugins (step 3); their controls are shown, inert.
        let body = if !self.browse {
            let no_git = self.git.read(cx).value().trim().is_empty();
            let rows = self.list.iter().enumerate().map(|(n, p)| {
                let m = &p.manifest;
                v_flex()
                    .gap_2()
                    .py_3()
                    .when(n > 0, |s| s.border_t_1().border_color(theme.border))
                    .child(
                        h_flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .text_size(px(13.))
                                    .child(format!("{} ", m.name))
                                    .child(div().text_color(theme.muted_foreground).child(format!("{} · {} · {}", m.version, m.publisher, badge(p)))),
                            )
                            .when(p.can_roll_back, |s| s.child(button(SharedString::from(format!("pl-back-{}", m.id)), absinthe_i18n::tr!("pluginsPanel.previous_version"), Variant::Secondary, true, cx)))
                            .child(button(SharedString::from(format!("pl-log-{}", m.id)), absinthe_i18n::tr!("pluginsPanel.log"), Variant::Secondary, true, cx))
                            .child(button(SharedString::from(format!("pl-rm-{}", m.id)), absinthe_i18n::tr!("pluginsPanel.uninstall_2"), Variant::Secondary, true, cx))
                            .child(switch(SharedString::from(format!("pl-on-{}", m.id)), p.enabled, cx)),
                    )
                    .when(!m.description.is_empty(), |s| s.child(note(m.description.clone(), cx)))
            });
            v_flex()
                .gap_4()
                .child(
                    h_flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(6.))
                        .child(button("pl-file", absinthe_i18n::tr!("pluginsPanel.install_a_file"), Variant::Primary, true, cx))
                        .child(button("pl-folder", absinthe_i18n::tr!("pluginsPanel.load_a_folder_development"), Variant::Secondary, true, cx))
                        .child(input(&self.git, cx))
                        .child(button("pl-git", absinthe_i18n::tr!("pluginsPanel.install_from_git"), Variant::Secondary, true, cx).when(no_git, |b| b.opacity(0.5))),
                )
                .child(note(absinthe_i18n::tr!("pluginsPanel.added_languages_take_effect_at"), cx))
                .when(self.list.is_empty(), |s| s.child(note(absinthe_i18n::tr!("pluginsPanel.no_plugin_installed"), cx)))
                // Always there, empty too (the Tauri list's `divide-y` takes its gap).
                .child(v_flex().children(rows))
        } else {
            let incomplete = self.index_url.read(cx).value().trim().is_empty() || self.index_key.read(cx).value().trim().is_empty();
            v_flex()
                .gap_4()
                .when(self.indexes.is_empty(), |s| s.child(note(absinthe_i18n::tr!("pluginsPanel.no_index_an_index_is"), cx)))
                .children(self.indexes.iter().map(|url| {
                    h_flex().gap_2().text_size(px(12.)).text_color(theme.muted_foreground).child(div().flex_1().min_w_0().truncate().child(url.clone())).child(div().underline().child(absinthe_i18n::tr!("pluginsPanel.remove")))
                }))
                .child(
                    h_flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(6.))
                        .child(input(&self.index_url, cx))
                        .child(input(&self.index_key, cx))
                        .child(button("pl-add-index", absinthe_i18n::tr!("pluginsPanel.add_index"), Variant::Secondary, true, cx).when(incomplete, |b| b.opacity(0.5)))
                        .when(!self.indexes.is_empty(), |s| s.child(button("pl-refresh", absinthe_i18n::tr!("pluginsPanel.refresh"), Variant::Ghost, true, cx))),
                )
        };
        v_flex().gap_4().child(tabs).child(body)
    }
}
