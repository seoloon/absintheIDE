//! « Plugins »: the installed plugins and what they may do, the catalogues of signed indexes, updates.
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use absinthe_i18n::tr;
use absinthe_plugins::contributions::Merged;
use absinthe_plugins::manifest::{SettingDecl, SettingKind};
use absinthe_plugins::media::Logo;
use absinthe_plugins::resolve::Status;
use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::plugins::{markdown, open_link, permission_text, picture};
use crate::shell::plugins::{Browse, Change, Entry as Listed, IndexSource, PluginInfo, Planned, Source, OFFICIAL_INDEX_URL};
use crate::shell::Shell;
use crate::ui::dialog::{choose, confirm, prompt, Answer, Choice, Choose, Confirm, Prompt};
use crate::ui::menu::{self, Entry};
use crate::ui::{button, checkbox, icon, switch, Variant};

pub struct Plugins {
    shell: Arc<Shell>,
    /// The window's project: « Actif dans ce projet » (none on the home).
    root: Option<PathBuf>,
    browse: bool,
    /// « Thèmes » rather than « Plugins ».
    themes: bool,
    list: Vec<PluginInfo>,
    catalogue: Option<Browse>,
    indexes: Vec<IndexSource>,
    error: Option<String>,
    busy: bool,
    /// « Tout mettre à jour » is running.
    updating: bool,
    /// The plugin being installed or changed: its row says so, and shows what failed.
    at: Option<String>,
    /// The plugin whose journal is open, and its text.
    journal: Option<(String, String)>,
    /// The plugin whose own page is shown, over the list.
    open: Option<Open>,
    /// The logos on screen, decoded once, by their data.
    logos: HashMap<String, Arc<Image>>,
    /// The index sources, unfolded.
    sources: bool,
    search: Entity<InputState>,
    index_url: Entity<InputState>,
    index_key: Entity<InputState>,
    /// The fields of the settings of the plugin whose page is shown: its id, the setting's, the field.
    fields: Vec<(String, String, Entity<InputState>, Subscription)>,
    _subs: Vec<Subscription>,
}

#[derive(Clone)]
enum Open {
    Installed(String),
    /// The index's URL, the plugin's id.
    Store(String, String),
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
        let search = input(tr!("rs.app.plugins.search"), window, cx);
        let index_url = input("https://…/index.json", window, cx);
        let index_key = input(tr!("pluginsPanel.minisign_public_key"), window, cx);
        let typed = |cx: &mut Context<Self>, i: &Entity<InputState>| {
            cx.subscribe(i, |_, _, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    cx.notify();
                }
            })
        };
        let subs = vec![typed(cx, &search), typed(cx, &index_url), typed(cx, &index_key)];
        let (indexes, error) = match shell.plugin_indexes() {
            Ok(i) => (i, None),
            Err(e) => (Vec::new(), Some(e)),
        };
        let mut this = Self { shell, root, browse: false, themes: false, list: Vec::new(), catalogue: None, indexes, error, busy: false, updating: false, at: None, journal: None, open: None, logos: HashMap::new(), sources: false, search, index_url, index_key, fields: Vec::new(), _subs: subs };
        this.load();
        this
    }

    fn load(&mut self) {
        self.list = self.shell.plugins_list(self.root.as_deref());
        self.decode_logos();
    }

    fn decode_logos(&mut self) {
        let installed = self.list.iter().filter_map(|p| p.logo.as_ref());
        let listed = self.catalogue.iter().flat_map(|b| &b.entries).filter_map(|e| e.logo.as_ref());
        for logo in installed.chain(listed) {
            // 1,024 × 1,024 at most: an SVG is drawn at twice its size.
            if !self.logos.contains_key(&logo.data)
                && let Some((image, _)) = picture(&logo.data, &logo.format, 1 << 20)
            {
                self.logos.insert(logo.data.clone(), Arc::new(image));
            }
        }
    }

    /// The logo, or the plugin's initial when it has none.
    fn avatar(&self, logo: Option<&Logo>, name: &str, size: f32, cx: &App) -> AnyElement {
        let theme = cx.theme();
        let frame = div().size(px(size)).flex_shrink_0().rounded(px(size / 4.));
        match logo.and_then(|l| self.logos.get(&l.data)) {
            Some(image) => frame.overflow_hidden().child(img(image.clone()).size_full()).into_any_element(),
            None => frame
                .flex()
                .items_center()
                .justify_center()
                .border_1()
                .border_color(theme.border)
                .text_size(px(size * 0.45))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.muted_foreground)
                .child(name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default())
                .into_any_element(),
        }
    }

    fn show(&mut self, open: Option<Open>, cx: &mut Context<Self>) {
        (self.open, self.journal) = (open, None);
        self.fields.clear();
        cx.notify();
    }

    /// `change`: then the list, and every window (commands, menus, panels, theme), read again.
    fn change(&mut self, change: Change, cx: &mut Context<Self>) -> Task<bool> {
        self.at = match &change {
            Change::Install { .. } => self.at.take(),
            Change::Enable { id, .. }
            | Change::EnableHere { id, .. }
            | Change::Revoke { id, .. }
            | Change::Grant { id, .. }
            | Change::ForgetProgram { id, .. }
            | Change::Setting { id, .. }
            | Change::Rollback { id }
            | Change::Uninstall { id }
            | Change::Retry { id } => Some(id.clone()),
        };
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

    /// A field for each text or number setting of the plugin whose page is shown, saved by Enter or when left.
    fn make_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Open::Installed(open)) = &self.open else { return self.fields.clear() };
        let Some(p) = self.list.iter().find(|p| p.id == *open) else { return };
        self.fields.retain(|(id, ..)| *id == p.id);
        for (decl, value) in p.settings.iter().filter(|(s, _)| matches!(s.kind, SettingKind::String | SettingKind::Number)) {
            if self.fields.iter().any(|(_, key, ..)| *key == decl.id) {
                continue;
            }
            let field = cx.new(|cx| InputState::new(window, cx).default_value(value.clone()));
            let (id, key) = (p.id.clone(), decl.id.clone());
            let saved = cx.subscribe(&field, move |this: &mut Self, field, ev: &InputEvent, cx| match ev {
                InputEvent::Blur | InputEvent::PressEnter { .. } => {
                    let value = field.read(cx).value().to_string();
                    this.set(&id, &key, value, cx);
                }
                InputEvent::Change => cx.notify(),
                _ => {}
            });
            self.fields.push((p.id.clone(), decl.id.clone(), field, saved));
        }
    }

    /// Saves a setting of the plugin `id`, unless it is not of its type or did not change.
    fn set(&mut self, id: &str, key: &str, value: String, cx: &mut Context<Self>) {
        let Some((decl, now)) = self.list.iter().find(|p| p.id == id).and_then(|p| p.settings.iter().find(|(s, _)| s.id == key)) else { return };
        let value = if decl.kind == SettingKind::Number { value.trim().to_string() } else { value };
        if decl.accepts(&value) && value != *now {
            self.change(Change::Setting { id: id.into(), key: key.into(), value }, cx).detach();
        }
    }

    /// One setting of the plugin `id`, on its page.
    fn setting(&self, id: &str, decl: &SettingDecl, value: &str, first: bool, cx: &mut Context<Self>) -> Div {
        let french = absinthe_i18n::language() == "fr";
        let words = |en: Option<&String>, fr: &Option<String>| fr.as_ref().filter(|_| french).or(en).cloned();
        let label = words(Some(&decl.title), &decl.title_fr).unwrap_or_default();
        let hint = words(decl.description.as_ref(), &decl.description_fr).map(SharedString::from);
        let name = SharedString::from(format!("pl-setting-{id}-{}", decl.id));
        let (id, key) = (id.to_string(), decl.id.clone());
        let mut wrong = false;
        let control = match decl.kind {
            SettingKind::Bool => {
                let on = value == "true";
                switch(name, on, cx).on_click(cx.listener(move |this, _, _, cx| this.set(&id, &key, (!on).to_string(), cx))).into_any_element()
            }
            SettingKind::Choice => {
                let (choices, this) = (decl.choices.clone(), cx.weak_entity());
                let items = move |_: &mut Window, _: &mut App| {
                    let pick = |choice: &String| {
                        let (this, id, key, choice) = (this.clone(), id.clone(), key.clone(), choice.clone());
                        Entry::item(choice.clone(), move |_, cx| drop(this.update(cx, |this, cx| this.set(&id, &key, choice.clone(), cx))))
                    };
                    choices.iter().map(pick).collect::<Vec<_>>()
                };
                menu::dropdown(select(name, value.to_string(), cx), false, items).into_any_element()
            }
            SettingKind::String | SettingKind::Number => {
                let Some((.., field, _)) = self.fields.iter().find(|(p, k, ..)| *p == id && *k == key) else { return div() };
                wrong = !decl.accepts(field.read(cx).value().trim());
                input(field, cx).into_any_element()
            }
        };
        v_flex().child(super::row(label, hint, control, first, cx)).when(wrong, |s| s.child(danger(tr!("rs.app.plugins.not_a_number"), cx)))
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.busy = true;
        let reading = self.shell.plugins_browse();
        cx.spawn(async move |this, cx| {
            let read = reading.await;
            this.update(cx, |this, cx| {
                this.busy = false;
                match read {
                    Some(Ok(b)) => {
                        // A link's plugin (`show_official`) the signed catalogue, read without error, does not list.
                        if let Some(Open::Store(index, id)) = &this.open
                            && b.errors.is_empty()
                            && !b.entries.iter().any(|e| &e.index == index && &e.id == id)
                        {
                            this.error = Some(tr!("rs.app.plugins.not_in_catalogue", id = id));
                            this.open = None;
                        }
                        this.catalogue = Some(b);
                        this.decode_logos();
                    }
                    Some(Err(e)) => this.error = Some(e),
                    None => {}
                }
                if this.error.is_none() {
                    this.at = None;
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// The page of one kind or the other; a plugin's own page does not follow.
    pub(super) fn show_kind(&mut self, themes: bool, cx: &mut Context<Self>) {
        if self.themes != themes {
            (self.themes, self.open, self.journal) = (themes, None, None);
            cx.notify();
        }
    }

    pub(super) fn show_tab(&mut self, browse: bool, cx: &mut Context<Self>) {
        self.browse = browse;
        (self.open, self.journal) = (None, None);
        // The catalogues are read when asked for: opening the tab is asking.
        if browse && !self.indexes.is_empty() {
            self.refresh(cx);
        }
        cx.notify();
    }

    /// « Parcourir », on the page of `id` in the official catalogue, read again (an `absinthe:` link): installing it
    /// is the page's button, with its confirmation.
    pub fn show_official(&mut self, id: String, cx: &mut Context<Self>) {
        self.error = None;
        self.show_tab(true, cx);
        self.open = Some(Open::Store(OFFICIAL_INDEX_URL.into(), id));
    }

    /// Every plugin an index has a newer version of, once.
    fn updatable(&self) -> Vec<Source> {
        let mut seen = std::collections::HashSet::new();
        self.catalogue.iter().flat_map(|b| &b.updates).filter(|(_, u)| seen.insert(u.id.clone())).map(|(index, u)| Source::Index { index: index.clone(), id: u.id.clone() }).collect()
    }

    fn install(&mut self, source: Source, window: &mut Window, cx: &mut Context<Self>) {
        self.install_all(vec![source], false, window, cx);
    }

    /// `install`: what it would do, confirmed once, then each plugin installed. `updating`: « Tout mettre à jour »,
    /// where one that fails does not stop the others.
    fn install_all(&mut self, sources: Vec<Source>, updating: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.updating = updating;
        self.error = None;
        self.at = match sources.as_slice() {
            [Source::Index { id, .. }] if !updating => Some(id.clone()),
            _ => None,
        };
        cx.notify();
        let shell = self.shell.clone();
        cx.spawn_in(window, async move |this, cx| {
            let (mut planned, mut failed) = (Vec::<Planned>::new(), Vec::new());
            for source in sources {
                match shell.plugin_plan(source).await {
                    // Two updates may bring the same dependency.
                    Some(Ok(more)) => {
                        for p in more {
                            if !planned.iter().any(|q| q.plan.id == p.plan.id) {
                                planned.push(p);
                            }
                        }
                    }
                    Some(Err(e)) => failed.push(e),
                    None => {}
                }
            }
            if planned.is_empty() {
                this.update(cx, |this, cx| {
                    (this.busy, this.updating) = (false, false);
                    if !failed.is_empty() {
                        this.error = Some(failed.join("\n"));
                    }
                    cx.notify();
                })
                .ok();
                return;
            }
            let title = match planned.as_slice() {
                _ if updating => absinthe_i18n::trn!("rs.app.plugins.update_title_one", "rs.app.plugins.update_title_other", planned.len()).to_string(),
                [one] => tr!("pluginsPanel.install", name = one.plan.name.as_str(), version = one.plan.version.as_str()),
                _ => tr!("pluginsPanel.install_plugins", length = planned.len()),
            };
            let body = planned
                .iter()
                .map(|p| {
                    let unverified = if p.origin.as_deref().is_none_or(|o| o.starts_with("git:")) { tr!("pluginsPanel.unverified_source") } else { "" };
                    let head = format!("{} {} {} {}{unverified}", p.plan.name, p.plan.version, tr!("pluginsPanel.declared_publisher"), p.plan.publisher);
                    if p.plan.new_permissions.is_empty() { format!("{head}\n{}", tr!("pluginsPanel.no_new_permission")) } else { head }
                })
                .collect::<Vec<_>>()
                .join("\n\n");
            // One box per new permission, full access first and unticked: (which plugin, which permission).
            let mut asked: Vec<(usize, String)> = planned.iter().enumerate().flat_map(|(k, p)| p.plan.new_permissions.iter().map(move |g| (k, g.clone()))).collect();
            asked.sort_by_key(|(_, g)| g != "full");
            let items = asked
                .iter()
                .map(|(k, g)| {
                    let text = permission_text(g);
                    let label = if planned.len() > 1 { format!("{} — {text}", planned[*k].plan.name) } else { text };
                    Choice { label, checked: g != "full", danger: g == "full" }
                })
                .collect();
            let Ok(chosen) = cx.update(|window, cx| choose(Choose { title, body: Some(body), items, confirm_label: if updating { tr!("pluginsPanel.update") } else { tr!("pluginsPanel.install_2") }.into() }, window, cx)) else { return };
            if let Some(mut checks) = chosen.await.ok().flatten() {
                if asked.iter().zip(&checks).any(|((_, g), on)| *on && g == "full") && !matches!(full_access(&mut *cx).await, Some(Answer::Yes)) {
                    // Cancelled: installed without it.
                    asked.iter().zip(checks.iter_mut()).filter(|((_, g), _)| g == "full").for_each(|(_, on)| *on = false);
                }
                for (k, p) in planned.into_iter().enumerate() {
                    let accepted = asked.iter().zip(&checks).filter(|((o, _), on)| *o == k && **on).map(|((_, g), _)| g.clone()).collect();
                    let id = p.plan.id.clone();
                    let change = Change::Install { source: p.source, shown: p.plan.new_permissions, accepted, origin: p.origin };
                    let Ok(done) = this.update(cx, |this, cx| this.change(change, cx)) else { return };
                    if !done.await {
                        if !updating {
                            break;
                        }
                        failed.extend(this.update(cx, |this, _| this.error.take()).ok().flatten());
                        continue;
                    }
                    cx.update(|window, cx| offer_restart(&shell, &id, window, cx)).ok();
                }
            }
            this.update(cx, |this, cx| {
                (this.busy, this.updating) = (false, false);
                if !failed.is_empty() {
                    this.error = Some(failed.join("\n"));
                }
                if this.browse || this.catalogue.is_some() {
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

    fn install_git(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let asked = prompt(Prompt { title: tr!("pluginsPanel.install_from_git").into(), placeholder: Some(tr!("pluginsPanel.git_repository_address_https_or").into()), confirm_label: tr!("pluginsPanel.install_2").into(), ..Default::default() }, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Some(url)) = asked.await {
                this.update_in(cx, |this, window, cx| this.install(Source::Git(url), window, cx)).ok();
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

/// Whether the search keeps a plugin of these words.
fn matches(query: &str, words: [&str; 3]) -> bool {
    words.iter().any(|w| w.to_lowercase().contains(query))
}

/// The catalogue's three columns.
fn grid(cards: Vec<Stateful<Div>>) -> Div {
    div().grid().grid_cols(3).gap_2().children(cards)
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

/// What opens a list of choices: the one chosen, and an arrow.
fn select(id: impl Into<ElementId>, label: String, cx: &App) -> Stateful<Div> {
    let theme = cx.theme();
    h_flex().id(id).h(px(30.)).items_center().gap_1().rounded(px(8.)).border_1().border_color(theme.border).bg(theme.background).px_2().text_size(px(13.)).child(label).child(icon(IconName::ChevronDown, 14.).text_color(theme.muted_foreground))
}

/// A 12 px line, muted.
fn note(text: impl Into<SharedString>, cx: &App) -> Div {
    div().text_size(px(12.)).line_height(px(16.)).text_color(cx.theme().muted_foreground).child(text.into())
}

/// A 12 px line in the danger colour.
fn danger(text: impl Into<SharedString>, cx: &App) -> Div {
    div().text_size(px(12.)).line_height(px(16.)).text_color(cx.theme().danger).child(text.into())
}

/// « Accès complet », in the danger colour, beside a plugin that asks for it.
fn full_badge(cx: &App) -> Div {
    let d = cx.theme().danger;
    h_flex().child(div().rounded(px(6.)).border_1().border_color(d.opacity(0.4)).bg(d.opacity(0.1)).px_2().py(px(2.)).text_size(px(11.)).font_weight(FontWeight::MEDIUM).text_color(d).child(tr!("rs.app.plugins.full_access")))
}

/// A language, a server or snippets only fully apply after a restart: offered in the window.
fn offer_restart(shell: &Shell, id: &str, window: &mut Window, cx: &mut App) {
    let needs = shell.plugin_store().list().into_iter().any(|p| p.manifest.id == id && (p.manifest.contributes.languages.iter().next().is_some() || !p.manifest.contributes.snippets.is_empty()));
    let bench = cx.try_global::<crate::workbench::Benches>().and_then(|b| b.0.get(&window.window_handle())?.upgrade());
    if let (true, Some(bench)) = (needs, bench) {
        let message = tr!("rs.app.notice.restart_needed").to_string();
        bench.update(cx, |w, cx| w.ask_notice(id.to_string(), message, crate::workbench::Offer::Restart, cx));
    }
}

/// The second confirmation before full access is granted.
async fn full_access(cx: &mut AsyncWindowContext) -> Option<Answer> {
    let asked = cx
        .update(|window, cx| {
            confirm(Confirm { title: tr!("rs.app.plugins.full_access").into(), body: Some(tr!("rs.app.plugins.full_access_confirm").into()), confirm_label: tr!("rs.app.plugins.grant").into(), ..Default::default() }, window, cx)
        })
        .ok()?;
    asked.await.ok()
}

fn title(text: &'static str) -> Div {
    div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(text)
}

/// The plugin's repository, when it says one: shown, then confirmed, before it opens.
fn repository(url: Option<String>, id: &str) -> Option<Stateful<Div>> {
    let (url, id) = (url?, id.to_string());
    Some(link("pl-repository", tr!("rs.app.plugins.repository")).text_size(px(12.)).on_click(move |_, window, cx| open_link(&url, &id, window, cx)))
}

/// The plugin's `README.md`, as its panels draw Markdown: nothing loaded, links confirmed.
fn readme(text: &str, id: &str, cx: &App) -> Option<Div> {
    (!text.is_empty()).then(|| {
        div()
            .w_full()
            .pt_3()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(markdown(SharedString::from(format!("pl-readme-{id}")), text.to_string(), id).style(crate::help::markdown_style(cx)).selectable(true).text_size(px(13.)))
    })
}

/// The underlined text button (`<button class="underline">`).
fn link(id: impl Into<ElementId>, label: &'static str) -> Stateful<Div> {
    div().id(id).flex_shrink_0().underline().cursor_pointer().child(label)
}

impl Plugins {
    /// What stops or troubles an installed plugin.
    fn issues(&self, p: &PluginInfo, merged: &Merged, key_problems: &[String]) -> Vec<String> {
        let own = format!("{}.", p.id);
        p.failed
            .iter()
            .map(|f| format!("{} {f}", tr!("pluginsPanel.stopped")))
            .chain(reason(p))
            .chain(merged.problems.iter().filter(|x| x.plugin == p.id).map(|x| x.message.clone()))
            .chain(key_problems.iter().filter(|x| x.starts_with(&own)).cloned())
            .collect()
    }

    /// A catalogue's card: the logo, the name and the words; the card opens the plugin's page, `action` stays apart.
    fn card(&self, n: usize, logo: Option<&Logo>, name: &str, publisher: &str, detail: String, description: &str, full: bool, mut issues: Vec<String>, open: Open, action: AnyElement, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = match &open {
            Open::Installed(id) | Open::Store(_, id) => id,
        };
        issues.extend(self.error.clone().filter(|_| self.at.as_ref() == Some(id)));
        let theme = cx.theme().clone();
        let edge = theme.primary.opacity(0.5);
        let head = h_flex().gap_3().items_center().child(self.avatar(logo, name, 40., cx)).child(
            v_flex()
                .min_w_0()
                .flex_1()
                .child(div().truncate().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(name.to_string()))
                .child(note(publisher.to_string(), cx).truncate()),
        );
        // The action takes its own clicks: it does not open the page.
        let action = div().flex_shrink_0().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(action);
        v_flex()
            .id(("pl-card", n))
            .min_w_0()
            .gap_2()
            .p_3()
            .rounded(px(10.))
            .border_1()
            .border_color(theme.border)
            .bg(crate::style::tokens(cx).surface_raised)
            .cursor_pointer()
            .hover(move |s| s.border_color(edge))
            .child(head)
            .child(note(description.to_string(), cx).h(px(48.)).line_clamp(3).text_ellipsis())
            .when(full, |s| s.child(full_badge(cx)))
            .children(issues.into_iter().map(|m| danger(m, cx)))
            .child(div().flex_1())
            .child(h_flex().gap_2().items_center().justify_between().child(note(detail, cx).min_w_0().flex_1().truncate()).child(action))
            .on_click(cx.listener(move |this, _, _, cx| this.show(Some(open.clone()), cx)))
    }

    /// The head of a plugin's page: the way back, the logo, the name and what it is.
    fn head(&self, logo: Option<&Logo>, name: &str, detail: String, description: &str, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        v_flex()
            .gap_3()
            .items_start()
            .child(button("pl-back", tr!("rs.app.plugins.back"), Variant::Ghost, true, cx).on_click(cx.listener(|this, _, _, cx| this.show(None, cx))))
            .child(
                h_flex().w_full().gap_4().items_center().child(self.avatar(logo, name, 64., cx)).child(
                    v_flex()
                        .min_w_0()
                        .flex_1()
                        .child(div().text_size(px(18.)).line_height(px(26.)).font_weight(FontWeight::SEMIBOLD).child(name.to_string()))
                        .child(note(detail, cx)),
                ),
            )
            .when(!description.is_empty(), |s| s.child(div().text_size(px(13.)).text_color(theme.foreground).child(description.to_string())))
    }

    fn installed_page(&mut self, p: &PluginInfo, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let merged = self.shell.plugins_merged(self.root.as_deref());
        let (keys, key_problems) = crate::plugins::bindings(&merged, &crate::plugins::user_keybindings(self.shell.store.data_dir()));
        let id = p.id.clone();
        let sid = |what: &str| SharedString::from(format!("pl-{what}-{id}"));
        let on = |change: fn(String) -> Change, id: String| cx.listener(move |this: &mut Self, _: &ClickEvent, _, cx| this.change(change(id.clone()), cx).detach());
        let journal = self.journal.as_ref().filter(|(j, _)| *j == p.id).map(|(_, t)| t.clone());
        let actions = h_flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(switch(sid("on"), p.enabled, cx).on_click({
                let (id, enabled) = (id.clone(), !p.enabled);
                cx.listener(move |this, _, _, cx| this.change(Change::Enable { id: id.clone(), enabled }, cx).detach())
            }))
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
            .children(repository(p.repository.clone(), &p.id));
        let permissions = v_flex()
            .gap_1()
            .child(title(tr!("rs.app.plugins.permissions")))
            .when(p.granted.is_empty() && p.refused.is_empty() && p.programs.is_empty(), |s| s.child(note(tr!("rs.app.plugins.no_permission"), cx)))
            .children(p.granted.iter().map(|g| (g, true)).chain(p.refused.iter().map(|g| (g, false))).enumerate().map(|(k, (g, granted))| {
                let (id, permission) = (id.clone(), g.clone());
                let color = if g == "full" { theme.danger } else if granted { theme.foreground } else { theme.muted_foreground };
                let action = if granted {
                    link(SharedString::from(format!("pl-revoke-{id}-{k}")), tr!("pluginsPanel.remove")).on_click(cx.listener(move |this, _, _, cx| this.change(Change::Revoke { id: id.clone(), permission: permission.clone() }, cx).detach()))
                } else {
                    link(SharedString::from(format!("pl-grant-{id}-{k}")), tr!("rs.app.plugins.grant")).on_click(cx.listener(move |_, _, window, cx| {
                        let (id, permission) = (id.clone(), permission.clone());
                        cx.spawn_in(window, async move |this, cx| {
                            if permission == "full" && !matches!(full_access(&mut *cx).await, Some(Answer::Yes)) {
                                return;
                            }
                            if let Ok(done) = this.update(cx, |this, cx| this.change(Change::Grant { id, permission }, cx)) {
                                done.await;
                            }
                        })
                        .detach();
                    }))
                };
                h_flex()
                    .gap_2()
                    .text_size(px(12.))
                    .text_color(theme.muted_foreground)
                    .child(div().min_w_0().flex_1().text_color(color).child(permission_text(g)))
                    .child(action)
            }))
            .children(p.programs.iter().enumerate().map(|(k, path)| {
                let (id, path) = (id.clone(), path.clone());
                h_flex()
                    .gap_2()
                    .text_size(px(12.))
                    .child(div().min_w_0().flex_1().text_color(theme.foreground).child(tr!("rs.app.plugins.chosen_program", path = path.as_str())))
                    .child(link(SharedString::from(format!("pl-program-{id}-{k}")), tr!("pluginsPanel.remove")).on_click(cx.listener(move |this, _, _, cx| this.change(Change::ForgetProgram { id: id.clone(), path: path.clone() }, cx).detach())))
            }));
        self.head(p.logo.as_ref(), &p.name, format!("{} · {} · {}", p.version, p.publisher, badge(p)), &p.description, cx)
            .when(p.full, |s| s.child(full_badge(cx)))
            .child(actions)
            .children(self.issues(p, &merged, &key_problems).into_iter().map(|m| danger(m, cx)))
            .children(journal.map(|text| {
                div()
                    .id(sid("journal"))
                    .w_full()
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
            .when(p.enabled && self.root.is_some(), |s| {
                let (id, enabled) = (id.clone(), !p.enabled_here);
                s.child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme.muted_foreground)
                        .child(checkbox(sid("here"), p.enabled_here, tr!("pluginsPanel.active_in_this_project"), cx).on_click(cx.listener(move |this, _, _, cx| this.change(Change::EnableHere { id: id.clone(), enabled }, cx).detach()))),
                )
            })
            .child(permissions.w_full())
            .when(!p.settings.is_empty(), |s| {
                let rows: Vec<Div> = p.settings.iter().enumerate().map(|(n, (decl, value))| self.setting(&p.id, decl, value, n == 0, cx)).collect();
                s.child(v_flex().w_full().child(title(tr!("rs.app.plugins.settings"))).children(rows))
            })
            .children(keys.iter().filter(|k| k.plugin == p.id).map(|k| note(format!("{} : {} {}", k.combo.label(), k.command, tr!("pluginsPanel.editable_as", command = k.command.as_str())), cx)))
            .children(readme(&p.readme, &p.id, cx))
    }

    fn store_page(&mut self, e: &Listed, cx: &mut Context<Self>) -> Div {
        let permissions = v_flex()
            .w_full()
            .gap_1()
            .child(title(tr!("rs.app.plugins.permissions")))
            .when(e.permissions.is_empty(), |s| s.child(note(tr!("rs.app.plugins.no_permission"), cx)))
            .children(e.permissions.iter().map(|g| note(permission_text(g), cx)));
        let versions = v_flex().w_full().gap_1().child(title(tr!("rs.app.plugins.versions"))).child(note(e.versions.join(" · "), cx));
        // The catalogue is out while its page is drawn: an installed, older version is what can be updated.
        let update = e.installed.as_ref().is_some_and(|v| *v != e.version);
        let action = h_flex().gap_3().items_center().child(self.install_button(0, e, update, cx)).children(repository(e.repository.clone(), &e.id));
        self.head(e.logo.as_ref(), &e.name, format!("{} · {}", e.version, e.publisher), &e.description, cx)
            .when(e.permissions.iter().any(|g| g == "full"), |s| s.child(full_badge(cx)))
            .child(action)
            .child(permissions)
            .child(versions)
            .children(readme(&e.readme, &e.id, cx))
    }

    /// « Installer », « Mettre à jour » or the installed version; « Installation… » while it is being done.
    fn install_button(&self, k: usize, e: &Listed, update: bool, cx: &mut Context<Self>) -> AnyElement {
        let source = (e.index.clone(), e.id.clone());
        if self.busy && self.at.as_ref() == Some(&e.id) {
            return note(tr!("rs.app.plugins.installing"), cx).into_any_element();
        }
        let label = match &e.installed {
            Some(_) if update => tr!("pluginsPanel.update"),
            Some(v) => return note(format!("{}{v})", tr!("pluginsPanel.installed_2")), cx).into_any_element(),
            None => tr!("pluginsPanel.install_2"),
        };
        button(("pl-install", k), label, Variant::Primary, true, cx).on_click(cx.listener(move |this, _, window, cx| this.install(Source::Index { index: source.0.clone(), id: source.1.clone() }, window, cx))).into_any_element()
    }

    fn installed(&mut self, query: &str, cx: &mut Context<Self>) -> Div {
        let merged = self.shell.plugins_merged(self.root.as_deref());
        let (_, key_problems) = crate::plugins::bindings(&merged, &crate::plugins::user_keybindings(self.shell.store.data_dir()));
        let list = std::mem::take(&mut self.list);
        let mut cards = Vec::new();
        let installed = list.iter().filter(|p| p.theme == self.themes).count();
        for (n, p) in list.iter().enumerate().filter(|(_, p)| p.theme == self.themes && matches(query, [&p.name, &p.description, &p.id])) {
            let (id, enabled) = (p.id.clone(), !p.enabled);
            let toggle = switch(SharedString::from(format!("pl-on-{id}")), p.enabled, cx).on_click(cx.listener(move |this, _, _, cx| this.change(Change::Enable { id: id.clone(), enabled }, cx).detach()));
            let detail = format!("{} · {}", p.version, badge(p));
            let issues = self.issues(p, &merged, &key_problems);
            cards.push(self.card(n, p.logo.as_ref(), &p.name, &p.publisher, detail, &p.description, p.full, issues, Open::Installed(p.id.clone()), toggle.into_any_element(), cx));
        }
        self.list = list;
        let nothing = cards.is_empty();
        let themes: Vec<(String, String)> = merged.themes.iter().map(|t| (t.id.clone(), t.label.clone())).collect();
        let chosen = crate::settings::current(&self.shell, cx).plugin_theme;
        let theme_label = chosen.as_ref().and_then(|c| themes.iter().find(|t| t.0 == *c)).map_or_else(|| tr!("pluginsPanel.none").to_string(), |t| t.1.clone());
        let chooser = (self.themes && !themes.is_empty()).then(|| {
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
            let trigger = select("pl-theme", theme_label, cx);
            h_flex().pb_2().items_center().gap_3().text_size(px(13.)).child(tr!("pluginsPanel.plugin_theme")).child(menu::dropdown(trigger, false, items))
        });
        let (none, heading) = if self.themes { (tr!("rs.app.plugins.no_theme"), tr!("rs.app.plugins.themes")) } else { (tr!("pluginsPanel.no_plugin_installed"), tr!("rs.app.plugins.plugins")) };
        v_flex()
            // A theme a plugin brings along is chosen here too.
            .children(chooser)
            .when(installed == 0, |s| s.child(note(none, cx)))
            .when(nothing && installed > 0, |s| s.child(note(tr!("rs.app.plugins.no_result"), cx)))
            .when(!nothing, |s| s.child(super::section(heading, true, cx)).child(grid(cards)))
            .when(!nothing && !self.themes, |s| s.child(note(tr!("pluginsPanel.added_languages_take_effect_at"), cx).pt_2()))
    }

    fn catalogues(&mut self, query: &str, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let (url, key) = (self.index_url.read(cx).value().trim().to_string(), self.index_key.read(cx).value().trim().to_string());
        let incomplete = url.is_empty() || key.is_empty();
        let catalogue = self.catalogue.take();
        let mut cards = Vec::new();
        for (k, e) in catalogue.iter().flat_map(|b| &b.entries).enumerate().filter(|(_, e)| e.theme == self.themes && matches(query, [&e.name, &e.description, &e.id])) {
            let update = catalogue.as_ref().and_then(|b| b.updates.iter().find(|(i, u)| *i == e.index && u.id == e.id)).map(|(_, u)| u);
            let issues: Vec<String> = update.filter(|u| !u.new_permissions.is_empty()).map(|_| tr!("pluginsPanel.asks_for_a_new_permission").to_string()).into_iter().collect();
            let full = e.permissions.iter().any(|g| g == "full");
            let detail = match update {
                Some(u) => format!("{} › {}", u.from, u.to),
                None => e.version.clone(),
            };
            let action = self.install_button(k, e, update.is_some(), cx);
            cards.push(self.card(k, e.logo.as_ref(), &e.name, &e.publisher, detail, &e.description, full, issues, Open::Store(e.index.clone(), e.id.clone()), action, cx));
        }
        self.catalogue = catalogue;
        let nothing = cards.is_empty();
        let heading = if self.themes { tr!("rs.app.plugins.themes") } else { tr!("rs.app.plugins.plugins") };
        let catalogue = self.catalogue.as_ref();
        let sources = self.sources || self.indexes.is_empty();
        let chevron = if sources { IconName::ChevronDown } else { IconName::ChevronRight };
        v_flex()
            .when(self.indexes.is_empty(), |s| s.child(note(tr!("pluginsPanel.no_index_an_index_is"), cx)))
            .when(self.busy && catalogue.is_none(), |s| s.child(note(tr!("pluginsPanel.working"), cx)))
            .children(catalogue.into_iter().flat_map(|b| b.errors.iter().map(|e| danger(e.clone(), cx))))
            .when(nothing && catalogue.is_some_and(|b| !b.entries.is_empty()), |s| s.child(note(tr!("rs.app.plugins.no_result"), cx)))
            .when(!nothing, |s| s.child(super::section(heading, true, cx)).child(grid(cards)))
            .child(
                h_flex()
                    .id("pl-sources")
                    .pt_6()
                    .gap_1()
                    .items_center()
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(theme.muted_foreground)
                    .child(icon(chevron, 14.))
                    .child(format!("{} ({})", tr!("rs.app.plugins.sources"), self.indexes.len()))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.sources = !this.sources;
                        cx.notify();
                    })),
            )
            .when(sources, |s| {
                s.child(
                    v_flex()
                        .pt_2()
                        .gap_2()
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
                                })),
                        ),
                )
            })
    }

    /// The search, what brings plugins in (or reads the indexes again), and the two lists' tabs.
    fn toolbar(&self, cx: &mut Context<Self>) -> Div {
        let right = if self.browse {
            button("pl-refresh", tr!("pluginsPanel.refresh"), Variant::Secondary, true, cx)
                .when(self.busy || self.indexes.is_empty(), |b| b.opacity(0.5))
                .when(!self.busy && !self.indexes.is_empty(), |b| b.on_click(cx.listener(|this, _, _, cx| {
                    (this.at, this.error) = (None, None);
                    this.refresh(cx);
                })))
                .into_any_element()
        } else {
            let me = cx.weak_entity();
            let items = move |_: &mut Window, _: &mut App| {
                let run = |f: fn(&mut Self, &mut Window, &mut Context<Self>)| {
                    let me = me.clone();
                    move |window: &mut Window, cx: &mut App| drop(me.update(cx, |this, cx| f(this, window, cx)))
                };
                vec![
                    Entry::item(tr!("pluginsPanel.install_a_file"), run(|this, w, cx| this.pick(false, w, cx))),
                    Entry::item(tr!("pluginsPanel.install_from_git"), run(Self::install_git)),
                    Entry::item(tr!("pluginsPanel.load_a_folder_development"), run(|this, w, cx| this.pick(true, w, cx))),
                ]
            };
            let trigger = button("pl-add", tr!("rs.app.plugins.add"), Variant::Primary, true, cx).gap_1().child(icon(IconName::ChevronDown, 14.));
            menu::dropdown(trigger, true, items).into_any_element()
        };
        let tab = |id: &'static str, label: String, browse: bool, cx: &mut Context<Self>| {
            button(id, label, if self.browse == browse { Variant::Primary } else { Variant::Ghost }, true, cx).on_click(cx.listener(move |this, _, _, cx| this.show_tab(browse, cx)))
        };
        let updates = self.updatable().len();
        let update_all = (updates > 0).then(|| {
            let label = if self.updating { tr!("rs.app.plugins.updating").to_string() } else { format!("{} ({updates})", tr!("rs.app.plugins.update_all")) };
            button("pl-update-all", label, Variant::Primary, true, cx)
                .when(self.busy, |b| b.opacity(0.5))
                .on_click(cx.listener(|this, _, window, cx| this.install_all(this.updatable(), true, window, cx)))
        });
        let installed = format!("{} ({})", tr!("pluginsPanel.installed"), self.list.iter().filter(|p| p.theme == self.themes).count());
        let mut browse = tr!("pluginsPanel.browse_and_update").to_string();
        if updates > 0 {
            browse = format!("{browse} ● {updates}");
        }
        v_flex()
            .gap_3()
            .child(h_flex().gap_2().items_center().child(input(&self.search, cx)).child(right))
            .child(h_flex().gap(px(6.)).child(tab("plugins-installed", installed, false, cx)).child(tab("plugins-browse", browse, true, cx)).child(div().flex_1()).children(update_all))
    }
}

impl Plugins {
    /// The open plugin's page; `None` shows the list (also once the plugin is gone).
    fn page(&mut self, cx: &mut Context<Self>) -> Option<Div> {
        match self.open.clone()? {
            Open::Installed(id) => {
                let list = std::mem::take(&mut self.list);
                let page = list.iter().find(|p| p.id == id).map(|p| self.installed_page(p, cx));
                self.list = list;
                page
            }
            Open::Store(index, id) => {
                let catalogue = self.catalogue.take();
                let page = catalogue.as_ref().and_then(|b| b.entries.iter().find(|e| e.index == index && e.id == id)).map(|e| self.store_page(e, cx));
                self.catalogue = catalogue;
                page
            }
        }
    }
}

impl Render for Plugins {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.make_fields(window, cx);
        let page = self.page(cx);
        // In a list, what failed for a plugin shows on its row.
        let error = self.error.clone().filter(|_| page.is_some() || self.at.is_none());
        let body = page.unwrap_or_else(|| {
            let query = self.search.read(cx).value().trim().to_lowercase();
            let list = if self.browse { self.catalogues(&query, cx) } else { self.installed(&query, cx) };
            v_flex().gap_4().child(self.toolbar(cx)).child(list)
        });
        // A file or a repository has no row yet to say it is being installed.
        let working = self.busy && self.at.is_none() && !self.browse;
        v_flex().gap_4().children(error.map(|e| danger(e, cx))).when(working, |s| s.child(note(tr!("pluginsPanel.working"), cx))).child(body)
    }
}
