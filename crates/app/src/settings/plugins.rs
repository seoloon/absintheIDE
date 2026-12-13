//! « Plugins »: the installed plugins and what they may do, the catalogues of signed indexes, updates.
use std::path::PathBuf;
use std::sync::Arc;

use absinthe_i18n::tr;
use absinthe_plugins::resolve::Status;
use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::plugins::permission_text;
use crate::shell::plugins::{Browse, Change, IndexSource, PluginInfo, Source, OFFICIAL_INDEX_URL};
use crate::shell::Shell;
use crate::ui::dialog::{confirm, Answer, Confirm};
use crate::ui::menu::{self, Entry};
use crate::ui::{button, checkbox, icon, switch, Variant};

pub struct Plugins {
    shell: Arc<Shell>,
    /// The window's project: « Actif dans ce projet » (none on the home).
    root: Option<PathBuf>,
    browse: bool,
    list: Vec<PluginInfo>,
    catalogue: Option<Browse>,
    indexes: Vec<IndexSource>,
    error: Option<String>,
    busy: bool,
    /// The plugin whose journal is open, and its text.
    journal: Option<(String, String)>,
    git: Entity<InputState>,
    index_url: Entity<InputState>,
    index_key: Entity<InputState>,
    _subs: Vec<Subscription>,
}

/// `badge`: where the plugin comes from.
fn badge(p: &PluginInfo) -> &'static str {
    match &p.origin {
        _ if p.dev => tr!("pluginsPanel.development"),
        None => tr!("pluginsPanel.unverified_file"),
        Some(o) if o.starts_with("git:") => tr!("pluginsPanel.unverified_git"),
        Some(_) => tr!("pluginsPanel.signed_index"),
    }
}

/// `reason`: why an enabled plugin does not run.
fn reason(p: &PluginInfo) -> Option<String> {
    if let Some(r) = &p.revoked {
        return Some(tr!("pluginsPanel.version_withdrawn_by_the_index", revoked = r.as_str()));
    }
    match &p.status {
        Status::Incompatible { needs, have } => Some(tr!("pluginsPanel.requires_api_this_ide_provides", needs = needs.as_str(), have = have.as_str())),
        Status::MissingDependency { id, req } => Some(tr!("pluginsPanel.is_missing", id = id.as_str(), req = req.as_str())),
        Status::Cycle => Some(tr!("pluginsPanel.circular_dependencies").into()),
        _ => None,
    }
}

impl Plugins {
    pub fn new(shell: Arc<Shell>, root: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = |placeholder: &'static str, window: &mut Window, cx: &mut Context<Self>| cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let git = input(tr!("pluginsPanel.git_repository_address_https_or"), window, cx);
        let index_url = input("https://…/index.json", window, cx);
        let index_key = input(tr!("pluginsPanel.minisign_public_key"), window, cx);
        let typed = |cx: &mut Context<Self>, i: &Entity<InputState>| {
            cx.subscribe(i, |_, _, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    cx.notify();
                }
            })
        };
        let subs = vec![typed(cx, &git), typed(cx, &index_url), typed(cx, &index_key)];
        let (indexes, error) = match shell.plugin_indexes() {
            Ok(i) => (i, None),
            Err(e) => (Vec::new(), Some(e)),
        };
        let mut this = Self { shell, root, browse: false, list: Vec::new(), catalogue: None, indexes, error, busy: false, journal: None, git, index_url, index_key, _subs: subs };
        this.load();
        this
    }

    fn load(&mut self) {
        self.list = self.shell.plugins_list(self.root.as_deref());
    }

    /// `change`: then the list, and every window (commands, menus, panels, theme), read again.
    fn change(&mut self, change: Change, cx: &mut Context<Self>) -> Task<bool> {
        let doing = self.shell.plugin_change(self.root.as_deref(), change);
        cx.spawn(async move |this, cx| {
            let done = doing.await;
            this.update(cx, |this, cx| {
                this.error = match done {
                    Some(Err(e)) => Some(e),
                    _ => None,
                };
                this.load();
                crate::apply_plugin_theme(&this.shell, cx);
                cx.refresh_windows();
                cx.notify();
                this.error.is_none()
            })
            .unwrap_or(false)
        })
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.busy = true;
        let reading = self.shell.plugins_browse();
        cx.spawn(async move |this, cx| {
            let read = reading.await;
            this.update(cx, |this, cx| {
                this.busy = false;
                match read {
                    Some(Ok(b)) => this.catalogue = Some(b),
                    Some(Err(e)) => this.error = Some(e),
                    None => {}
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn show_tab(&mut self, browse: bool, cx: &mut Context<Self>) {
        self.browse = browse;
        // The catalogues are read when asked for: opening the tab is asking.
        if browse && !self.indexes.is_empty() {
            self.refresh(cx);
        }
        cx.notify();
    }

    /// `install`: what it would do, confirmed, then each plugin installed.
    fn install(&mut self, source: Source, window: &mut Window, cx: &mut Context<Self>) {
        self.busy = true;
        cx.notify();
        let planning = self.shell.plugin_plan(source);
        cx.spawn_in(window, async move |this, cx| {
            let planned = match planning.await {
                Some(Ok(p)) if !p.is_empty() => p,
                other => {
                    this.update(cx, |this, cx| {
                        this.busy = false;
                        if let Some(Err(e)) = other {
                            this.error = Some(e);
                        }
                        cx.notify();
                    })
                    .ok();
                    return;
                }
            };
            let title = match planned.as_slice() {
                [one] => tr!("pluginsPanel.install", name = one.plan.name.as_str(), version = one.plan.version.as_str()),
                _ => tr!("pluginsPanel.install_plugins", length = planned.len()),
            };
            let body = planned
                .iter()
                .map(|p| {
                    let unverified = if p.origin.as_deref().is_none_or(|o| o.starts_with("git:")) { tr!("pluginsPanel.unverified_source") } else { "" };
                    let head = format!("{} {} {} {}{unverified}", p.plan.name, p.plan.version, tr!("pluginsPanel.declared_publisher"), p.plan.publisher);
                    let asks = if p.plan.new_permissions.is_empty() { tr!("pluginsPanel.no_new_permission").to_string() } else { p.plan.new_permissions.iter().map(|g| format!("•  {}", permission_text(g))).collect::<Vec<_>>().join("\n") };
                    format!("{head}\n{asks}")
                })
                .collect::<Vec<_>>()
                .join("\n\n");
            let Ok(asked) = cx.update(|window, cx| confirm(Confirm { title, body: Some(body), confirm_label: tr!("pluginsPanel.install_2").into(), primary: true, ..Default::default() }, window, cx)) else { return };
            let yes = matches!(asked.await, Ok(Answer::Yes));
            for p in planned.into_iter().filter(|_| yes) {
                let change = Change::Install { source: p.source, accepted: p.plan.new_permissions, origin: p.origin };
                let Ok(done) = this.update(cx, |this, cx| this.change(change, cx)) else { return };
                if !done.await {
                    break;
                }
            }
            this.update(cx, |this, cx| {
                this.busy = false;
                if this.browse {
                    this.refresh(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// `pickPath`: a package, or a folder in development.
    // shortcut: the system dialog has no « Absinthe plugin (.absplugin) » filter (GPUI's `PathPromptOptions` has none); add it when it does.
    fn pick(&mut self, folder: bool, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions { files: !folder, directories: folder, multiple: false, prompt: None });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picked.await
                && let Some(path) = paths.into_iter().next()
            {
                this.update_in(cx, |this, window, cx| this.install(Source::Path(path), window, cx)).ok();
            }
        })
        .detach();
    }

    fn remove(&mut self, id: String, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let asked = confirm(Confirm { title: tr!("pluginsPanel.uninstall", name = name.as_str()), body: Some(tr!("pluginsPanel.its_data_is_deleted_too").into()), confirm_label: tr!("pluginsPanel.uninstall_2").into(), ..Default::default() }, window, cx);
        cx.spawn(async move |this, cx| {
            if matches!(asked.await, Ok(Answer::Yes)) {
                this.update(cx, |this, cx| this.change(Change::Uninstall { id }, cx).detach()).ok();
            }
        })
        .detach();
    }

    fn toggle_log(&mut self, id: String, cx: &mut Context<Self>) {
        self.journal = match &self.journal {
            Some((open, _)) if *open == id => None,
            _ => {
                let text = self.shell.plugin_log(&id).unwrap_or_else(|e| e);
                Some((id, text))
            }
        };
        cx.notify();
    }

    fn save_indexes(&mut self, next: Vec<IndexSource>, cx: &mut Context<Self>) -> bool {
        cx.notify();
        match self.shell.set_plugin_indexes(&next) {
            Ok(()) => {
                (self.indexes, self.error) = (next, None);
                true
            }
            Err(e) => {
                self.error = Some(e);
                false
            }
        }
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

/// A 12 px line, muted.
fn note(text: impl Into<SharedString>, cx: &App) -> Div {
    div().text_size(px(12.)).line_height(px(16.)).text_color(cx.theme().muted_foreground).child(text.into())
}

/// A 12 px line in the danger colour.
fn danger(text: impl Into<SharedString>, cx: &App) -> Div {
    div().text_size(px(12.)).line_height(px(16.)).text_color(cx.theme().danger).child(text.into())
}

/// The underlined text button (`<button class="underline">`).
fn link(id: impl Into<ElementId>, label: &'static str) -> Stateful<Div> {
    div().id(id).flex_shrink_0().underline().cursor_pointer().child(label)
}

impl Plugins {
    fn installed(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let no_git = self.git.read(cx).value().trim().is_empty();
        let merged = self.shell.plugins_merged(self.root.as_deref());
        let (keys, key_problems) = crate::plugins::bindings(&merged, &crate::plugins::user_keybindings(self.shell.store.data_dir()));
        let rows: Vec<Div> = self
            .list
            .iter()
            .enumerate()
            .map(|(n, p)| {
                let id = p.id.clone();
                let sid = |what: &str| SharedString::from(format!("pl-{what}-{id}"));
                let on = |change: fn(String) -> Change, id: String| cx.listener(move |this: &mut Self, _: &ClickEvent, _, cx| this.change(change(id.clone()), cx).detach());
                let journal = self.journal.as_ref().filter(|(j, _)| *j == p.id).map(|(_, t)| t.clone());
                let problems: Vec<String> = merged.problems.iter().filter(|x| x.plugin == p.id).map(|x| x.message.clone()).chain(key_problems.iter().filter(|x| x.starts_with(&format!("{}.", p.id))).cloned()).collect();
                v_flex()
                    .gap_2()
                    .py_3()
                    .when(n > 0, |s| s.border_t_1().border_color(theme.border))
                    .child(
                        h_flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(h_flex().flex_wrap().min_w_0().flex_1().gap(px(4.)).text_size(px(13.)).child(p.name.clone()).child(div().text_color(theme.muted_foreground).child(format!("{} · {} · {}", p.version, p.publisher, badge(p)))))
                            .when(p.failed.is_some(), |s| s.child(button(sid("retry"), tr!("pluginsPanel.re_enable"), Variant::Secondary, true, cx).on_click(on(|id| Change::Retry { id }, id.clone()))))
                            .when(p.can_roll_back, |s| s.child(button(sid("back"), tr!("pluginsPanel.previous_version"), Variant::Secondary, true, cx).on_click(on(|id| Change::Rollback { id }, id.clone()))))
                            .child(button(sid("log"), tr!("pluginsPanel.log"), Variant::Secondary, true, cx).on_click({
                                let id = id.clone();
                                cx.listener(move |this, _, _, cx| this.toggle_log(id.clone(), cx))
                            }))
                            .child(button(sid("rm"), tr!("pluginsPanel.uninstall_2"), Variant::Secondary, true, cx).on_click({
                                let (id, name) = (id.clone(), p.name.clone());
                                cx.listener(move |this, _, window, cx| this.remove(id.clone(), name.clone(), window, cx))
                            }))
                            .child(switch(sid("on"), p.enabled, cx).on_click({
                                let (id, enabled) = (id.clone(), !p.enabled);
                                cx.listener(move |this, _, _, cx| this.change(Change::Enable { id: id.clone(), enabled }, cx).detach())
                            })),
                    )
                    .when(!p.description.is_empty(), |s| s.child(note(p.description.clone(), cx)))
                    .children(p.failed.as_ref().map(|f| danger(format!("{} {f}", tr!("pluginsPanel.stopped")), cx)))
                    .children(journal.map(|text| {
                        div()
                            .id(sid("journal"))
                            .max_h(px(160.))
                            .overflow_y_scroll()
                            .rounded(px(8.))
                            .border_1()
                            .border_color(theme.border)
                            .p_2()
                            .font_family("JetBrains Mono")
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .child(if text.is_empty() { tr!("pluginsPanel.nothing_written").to_string() } else { text })
                    }))
                    .children(reason(p).map(|r| danger(r, cx)))
                    .when(p.enabled && self.root.is_some(), |s| {
                        let (id, enabled) = (id.clone(), !p.enabled_here);
                        s.child(
                            div()
                                .text_size(px(12.))
                                .text_color(theme.muted_foreground)
                                .child(checkbox(sid("here"), p.enabled_here, tr!("pluginsPanel.active_in_this_project"), cx).on_click(cx.listener(move |this, _, _, cx| this.change(Change::EnableHere { id: id.clone(), enabled }, cx).detach()))),
                        )
                    })
                    .children(p.granted.iter().enumerate().map(|(k, g)| {
                        let (id, permission) = (id.clone(), g.clone());
                        h_flex()
                            .gap_2()
                            .text_size(px(12.))
                            .text_color(theme.muted_foreground)
                            .child(div().min_w_0().flex_1().child(permission_text(g)))
                            .child(link(SharedString::from(format!("pl-revoke-{id}-{k}")), tr!("pluginsPanel.remove")).on_click(cx.listener(move |this, _, _, cx| this.change(Change::Revoke { id: id.clone(), permission: permission.clone() }, cx).detach())))
                    }))
                    .children(keys.iter().filter(|k| k.plugin == p.id).map(|k| note(format!("{} : {} {}", k.combo.label(), k.command, tr!("pluginsPanel.editable_as", command = k.command.as_str())), cx)))
                    .children(problems.into_iter().map(|m| danger(m, cx)))
            })
            .collect();
        let themes: Vec<(String, String)> = merged.themes.iter().map(|t| (t.id.clone(), t.label.clone())).collect();
        let chosen = crate::settings::current(&self.shell, cx).plugin_theme;
        let theme_label = chosen.as_ref().and_then(|c| themes.iter().find(|t| t.0 == *c)).map_or_else(|| tr!("pluginsPanel.none").to_string(), |t| t.1.clone());
        let _ = window;
        v_flex()
            .gap_4()
            .child(
                h_flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.))
                    .child(button("pl-file", tr!("pluginsPanel.install_a_file"), Variant::Primary, true, cx).on_click(cx.listener(|this, _, window, cx| this.pick(false, window, cx))))
                    .child(button("pl-folder", tr!("pluginsPanel.load_a_folder_development"), Variant::Secondary, true, cx).on_click(cx.listener(|this, _, window, cx| this.pick(true, window, cx))))
                    .child(input(&self.git, cx))
                    .child(button("pl-git", tr!("pluginsPanel.install_from_git"), Variant::Secondary, true, cx).when(no_git || self.busy, |b| b.opacity(0.5)).when(!no_git && !self.busy, |b| {
                        b.on_click(cx.listener(|this, _, window, cx| {
                            let url = this.git.read(cx).value().trim().to_string();
                            this.install(Source::Git(url), window, cx);
                        }))
                    })),
            )
            .child(note(tr!("pluginsPanel.added_languages_take_effect_at"), cx))
            .when(self.list.is_empty(), |s| s.child(note(tr!("pluginsPanel.no_plugin_installed"), cx)))
            // Always there, empty too.
            .child(v_flex().children(rows))
            .when(!themes.is_empty(), |s| {
                let shell = self.shell.clone();
                let items = move |_: &mut Window, _: &mut App| {
                    let pick = |id: Option<String>, label: String| {
                        let shell = shell.clone();
                        Entry::item(label, move |_, cx| {
                            let id = id.clone();
                            crate::settings::update(&shell, |s| s.plugin_theme = id, cx);
                            crate::apply_plugin_theme(&shell, cx);
                        })
                    };
                    std::iter::once(pick(None, tr!("pluginsPanel.none").into())).chain(themes.iter().map(|t| pick(Some(t.0.clone()), t.1.clone()))).collect::<Vec<_>>()
                };
                let trigger = h_flex().id("pl-theme").h(px(30.)).items_center().gap_1().rounded(px(8.)).border_1().border_color(theme.border).bg(theme.background).px_2().child(theme_label).child(icon(IconName::ChevronDown, 14.).text_color(theme.muted_foreground));
                s.child(h_flex().items_center().gap_3().text_size(px(13.)).child(tr!("pluginsPanel.plugin_theme")).child(menu::dropdown(trigger, false, items)))
            })
    }

    fn catalogues(&mut self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let (url, key) = (self.index_url.read(cx).value().trim().to_string(), self.index_key.read(cx).value().trim().to_string());
        let incomplete = url.is_empty() || key.is_empty();
        let catalogue = self.catalogue.as_ref();
        v_flex()
            .gap_4()
            .when(self.indexes.is_empty(), |s| s.child(note(tr!("pluginsPanel.no_index_an_index_is"), cx)))
            .children(self.indexes.iter().enumerate().map(|(k, i)| {
                let gone = i.url.clone();
                let official = i.url == OFFICIAL_INDEX_URL;
                h_flex()
                    .gap_2()
                    .text_size(px(12.))
                    .text_color(theme.muted_foreground)
                    .child(div().flex_1().min_w_0().truncate().child(i.url.clone()))
                    .when(official, |s| s.child(note(tr!("pluginsPanel.official"), cx)))
                    .when(!official, |s| s.child(link(("pl-index-rm", k), tr!("pluginsPanel.remove")).on_click(cx.listener(move |this, _, _, cx| {
                        let next = this.indexes.iter().filter(|x| x.url != gone).cloned().collect();
                        this.save_indexes(next, cx);
                    }))))
            }))
            .child(
                h_flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.))
                    .child(input(&self.index_url, cx))
                    .child(input(&self.index_key, cx))
                    .child(button("pl-add-index", tr!("pluginsPanel.add_index"), Variant::Secondary, true, cx).when(incomplete, |b| b.opacity(0.5)).when(!incomplete, |b| {
                        b.on_click(cx.listener(move |this, _, window, cx| {
                            let mut next: Vec<IndexSource> = this.indexes.iter().filter(|x| x.url != url).cloned().collect();
                            next.push(IndexSource { url: url.clone(), key: key.clone() });
                            if this.save_indexes(next, cx) {
                                this.index_url.update(cx, |s, cx| s.set_value("", window, cx));
                                this.index_key.update(cx, |s, cx| s.set_value("", window, cx));
                            }
                        }))
                    }))
                    .when(!self.indexes.is_empty(), |s| s.child(button("pl-refresh", tr!("pluginsPanel.refresh"), Variant::Ghost, true, cx).when(self.busy, |b| b.opacity(0.5)).when(!self.busy, |b| b.on_click(cx.listener(|this, _, _, cx| this.refresh(cx)))))),
            )
            .children(catalogue.into_iter().flat_map(|b| b.errors.iter().map(|e| danger(e.clone(), cx))))
            .children(catalogue.into_iter().flat_map(|b| b.updates.iter()).enumerate().map(|(k, (index, u))| {
                let source = (index.clone(), u.id.clone());
                h_flex()
                    .gap_2()
                    .items_center()
                    .text_size(px(13.))
                    .child(div().min_w_0().flex_1().child(format!("{} : {} → {}", u.id, u.from, u.to)).when(!u.new_permissions.is_empty(), |s| s.child(div().text_color(theme.danger).child(format!(" {}", tr!("pluginsPanel.asks_for_a_new_permission"))))))
                    .child(button(("pl-update", k), tr!("pluginsPanel.update"), Variant::Primary, true, cx).on_click(cx.listener(move |this, _, window, cx| this.install(Source::Index { index: source.0.clone(), id: source.1.clone() }, window, cx))))
            }))
            .child(v_flex().children(catalogue.into_iter().flat_map(|b| b.entries.iter()).enumerate().map(|(k, e)| {
                let source = (e.index.clone(), e.id.clone());
                h_flex()
                    .gap_2()
                    .items_center()
                    .py_2()
                    .text_size(px(13.))
                    .when(k > 0, |s| s.border_t_1().border_color(theme.border))
                    .child(v_flex().min_w_0().flex_1().child(h_flex().gap_1().child(e.name.clone()).child(div().text_color(theme.muted_foreground).child(format!("{} · {}", e.version, e.publisher)))).child(note(e.description.clone(), cx)))
                    .child(match &e.installed {
                        Some(v) => note(format!("{}{v})", tr!("pluginsPanel.installed_2")), cx).into_any_element(),
                        None => button(("pl-install", k), tr!("pluginsPanel.install_2"), Variant::Primary, true, cx).on_click(cx.listener(move |this, _, window, cx| this.install(Source::Index { index: source.0.clone(), id: source.1.clone() }, window, cx))).into_any_element(),
                    })
            })))
    }
}

impl Render for Plugins {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = |id: &'static str, label: &'static str, browse: bool, cx: &mut Context<Self>| {
            let on = self.browse == browse;
            button(id, label, if on { Variant::Primary } else { Variant::Ghost }, true, cx).on_click(cx.listener(move |this, _, _, cx| this.show_tab(browse, cx)))
        };
        let tabs = h_flex().gap(px(6.)).child(tab("plugins-installed", tr!("pluginsPanel.installed"), false, cx)).child(tab("plugins-browse", tr!("pluginsPanel.browse_and_update"), true, cx));
        let body = if self.browse { self.catalogues(cx) } else { self.installed(window, cx) };
        v_flex()
            .gap_4()
            .child(tabs)
            .children(self.error.clone().map(|e| danger(e, cx)))
            .when(self.busy, |s| s.child(note(tr!("pluginsPanel.working"), cx)))
            .child(body)
    }
}
