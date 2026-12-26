//! « Dépendances » (side panel): one section per package manager and folder (name, type,
//! requested, installed, latest with a dot coloured by how far it is, problems from the audits); filters and search.
//! Listed when it opens (no network); « Vérifier les mises à jour » asks the registries. Every change is the manager's
//! own command, shown with the files it touches and confirmed, then typed in a visible terminal.
use std::sync::Arc;

use absinthe_i18n::tr;
use absinthe_project::deps::registry::Crates;
use absinthe_project::deps::{self, Action, DepKind, Dependency, Section};
use absinthe_project::detect::PmKind;
use gpui_kit::assets::IconName;
use gpui_kit::component::dock::{BasePanel, Panel, PanelEvent};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::Workbench;
use crate::style;
use crate::ui::dialog::{self, Answer, Confirm, Prompt};
use crate::ui::menu::{self, Entry};
use crate::ui::{icon, icon_button, segment, segmented, Side, Tipped as _};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Filter {
    All,
    Updates,
    Issues,
}

/// `newer`: `a` > `b`, comparing the numbers of `1.2.3` (a prerelease suffix ignored).
fn newer(a: Option<&str>, b: Option<&str>) -> bool {
    let (Some(a), Some(b)) = (a, b) else { return false };
    let n = |v: &str| -> Vec<u64> { v.trim_start_matches(|c: char| !c.is_ascii_digit()).split(['.', '+', '-']).take(3).map(|x| x.parse().unwrap_or(0)).collect() };
    let (x, y) = (n(a), n(b));
    for i in 0..3 {
        let (p, q) = (x.get(i).copied().unwrap_or(0), y.get(i).copied().unwrap_or(0));
        if p != q {
            return p > q;
        }
    }
    false
}

/// `updatesOf`: the updates newer than what is installed, within its requirement and the latest.
fn updates(d: &Dependency) -> (Option<String>, Option<String>) {
    let compatible = d.latest_compatible.clone().filter(|c| newer(Some(c), d.resolved.as_deref()));
    let latest = d.latest.clone().filter(|l| newer(Some(l), d.resolved.as_deref()) && Some(l) != compatible.as_ref());
    (compatible, latest)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Level {
    Major,
    Minor,
    Patch,
}

/// `level`: a new major (or a new minor of `0.x`, breaking as well), a minor, a patch.
fn level(from: &str, to: &str) -> Level {
    let parts = |v: &str| v.trim_start_matches(|c: char| !c.is_ascii_digit()).split('.').map(str::to_string).collect::<Vec<_>>();
    let (a, b) = (parts(from), parts(to));
    let at = |v: &Vec<String>, i: usize| v.get(i).cloned().unwrap_or_default();
    if at(&a, 0) != at(&b, 0) || (at(&a, 0) == "0" && at(&a, 1) != at(&b, 1)) {
        Level::Major
    } else if at(&a, 1) != at(&b, 1) {
        Level::Minor
    } else {
        Level::Patch
    }
}

/// The registry page of a dependency, and its name (`PAGE`, `PAGE_NAME`).
fn page(manager: PmKind, name: &str) -> (Option<String>, &'static str) {
    match manager {
        PmKind::Cargo => (Some(format!("https://crates.io/crates/{name}")), "crates.io"),
        PmKind::Npm | PmKind::Pnpm | PmKind::Yarn | PmKind::Bun => (Some(format!("https://www.npmjs.com/package/{name}")), "npmjs"),
        PmKind::Uv => (Some(format!("https://pypi.org/project/{name}/")), "PyPI"),
        PmKind::Pip => (None, "PyPI"),
        // Never listed: `deps::list` skips a declared manager.
        PmKind::Other => (None, ""),
    }
}

fn kind_label(k: DepKind) -> &'static str {
    match k {
        DepKind::Normal => "",
        DepKind::Dev => "dev",
        DepKind::Build => "build",
        DepKind::Optional => "opt.",
        DepKind::Peer => "peer",
    }
}

fn where_label(s: &Section) -> String {
    let dir = if s.dir.is_empty() { tr!("dependencies.root").to_string() } else { s.dir.clone() };
    format!("{} · {dir}", s.manager.name())
}

/// `name` or `name@version` (`@scope/name@1.2`) as typed in « Ajouter… ».
fn parse_spec(text: &str) -> (String, Option<String>) {
    let t = text.trim();
    match t.rfind('@') {
        Some(at) if at > 0 => (t[..at].to_string(), Some(t[at + 1..].to_string()).filter(|v| !v.is_empty())),
        _ => (t.to_string(), None),
    }
}

/// The line of the manifest that names `key` (0-based): `key = …` / `[….dependencies.key]` in a Cargo.toml, `"key":` in a
/// package.json, the quoted name in a pyproject.toml.
// shortcut: a plain search of the key's line (no table check, as `dependencyKeyAt` does), until the manifests are parsed here.
fn key_line(text: &str, manifest: &str, key: &str) -> Option<u32> {
    let toml = manifest.ends_with("Cargo.toml");
    let json = manifest.ends_with("package.json");
    text.lines()
        .position(|l| {
            let t = l.trim_start();
            if toml {
                t.strip_prefix(key).is_some_and(|r| r.trim_start().starts_with('=') || r.starts_with('.')) || t.ends_with(&format!(".{key}]"))
            } else if json {
                t.starts_with(&format!("\"{key}\""))
            } else {
                t.to_lowercase().contains(&format!("\"{}", key.to_lowercase())) || t.to_lowercase().contains(&format!("'{}", key.to_lowercase()))
            }
        })
        .map(|i| i as u32)
}

pub struct DepsPanel {
    wb: WeakEntity<Workbench>,
    me: WeakEntity<Self>,
    sections: Vec<Section>,
    checked: deps::Checked,
    crates: Arc<Crates>,
    loading: bool,
    failure: Option<String>,
    /// « Vérifier les mises à jour » under way (dropped by « Annuler la vérification »).
    checking: Option<Task<()>>,
    checked_once: bool,
    filter: Filter,
    query: Entity<InputState>,
    pub shown: bool,
    focus: FocusHandle,
    scroll: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<PanelEvent> for DepsPanel {}

impl DepsPanel {
    pub fn new(wb: WeakEntity<Workbench>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("dependenciesPanel.search_a_dependency")));
        let subscriptions = vec![cx.subscribe(&query, |_, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change) {
                cx.notify();
            }
        })];
        let me = cx.weak_entity();
        // The workbench is being updated while it makes the panel: listed after.
        let first = me.clone();
        cx.defer(move |cx| drop(first.update(cx, |this, cx| this.load(cx))));
        Self {
            wb,
            me,
            sections: Vec::new(),
            checked: Default::default(),
            crates: Arc::new(Crates::default()),
            loading: true,
            failure: None,
            checking: None,
            checked_once: false,
            filter: Filter::All,
            query,
            shown: false,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            _subscriptions: subscriptions,
        }
    }

    fn project(&self, cx: &App) -> Option<crate::shell::Project> {
        self.wb.upgrade().map(|w| w.read(cx).project.clone())
    }

    fn blocked(&self, cx: &App) -> bool {
        self.wb.upgrade().is_some_and(|w| w.read(cx).restricted)
    }

    /// Lists the dependencies (no network), with what the last check found.
    fn load(&mut self, cx: &mut Context<Self>) {
        self.loading = true;
        cx.notify();
        self.relist(cx);
    }

    /// Listed again without the loading state: a manifest or a lockfile changed (`deps::on_changes`).
    pub(super) fn relist(&mut self, cx: &mut Context<Self>) {
        let Some(project) = self.project(cx) else { return };
        let listing = project.deps_list();
        cx.spawn(async move |this, cx| {
            let found = listing.await;
            this.update(cx, |this, cx| {
                this.loading = false;
                match found {
                    Ok(mut sections) => {
                        deps::apply(&mut sections, &this.checked, &this.crates);
                        this.sections = sections;
                        this.failure = None;
                    }
                    Err(e) => this.failure = Some(e),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn check(&mut self, cx: &mut Context<Self>) {
        let Some(project) = self.project(cx) else { return };
        let (listing, crates) = (project.deps_list(), self.crates.clone());
        self.checking = Some(cx.spawn(async move |this, cx| {
            let Ok(sections) = listing.await else {
                this.update(cx, |this, cx| {
                    this.checking = None;
                    cx.notify();
                })
                .ok();
                return;
            };
            let checked = project.deps_check(sections.clone(), crates).await;
            this.update(cx, |this, cx| {
                this.checking = None;
                this.checked_once = true;
                this.checked = checked.unwrap_or_default();
                let mut sections = sections;
                deps::apply(&mut sections, &this.checked, &this.crates);
                this.sections = sections;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// « Annuler la vérification ».
    // shortcut: the result is dropped, the registry requests and the audit processes already started run to their end,
    // until one is long enough to be missed.
    fn cancel(&mut self, cx: &mut Context<Self>) {
        self.checking = None;
        cx.notify();
    }

    /// `runDepAction`: the exact command and the files it changes, confirmed, then typed in a new terminal of the
    /// section's folder.
    fn run(&self, section: &Section, action: Action, window: &mut Window, cx: &mut App) {
        let cmd = match deps::command(&action, section) {
            Ok(c) => c,
            Err(e) => return dialog::fail(e, window, cx),
        };
        let title = match &action {
            Action::Add { name, .. } => tr!("dependenciesPanel.add", name = name.as_str()),
            Action::Update { name, to, .. } => tr!("dependenciesPanel.update_to", name = name.as_str(), to = to.as_str()),
            Action::Remove { name, .. } => tr!("dependenciesPanel.remove", name = name.as_str()),
        };
        let folder = if cmd.cwd.is_empty() { tr!("dependenciesPanel.project_root").to_string() } else { cmd.cwd.clone() };
        let body = tr!("dependenciesPanel.typed_in_folder", folder = folder.as_str()).to_string();
        let mut note = format!("{} {} : {}.", tr!("dependenciesPanel.files_changed_by"), section.manager.name(), cmd.touches.join(", "));
        if let Some(n) = &cmd.note {
            note.push_str(&format!("\n\n{n}"));
        }
        let remove = matches!(action, Action::Remove { .. });
        let confirm_label = if remove { tr!("dependenciesPanel.remove_2") } else { tr!("dependenciesPanel.run") };
        let asked = dialog::confirm(Confirm { title, body: Some(body), code: Some(cmd.line.clone()), note: Some(note), confirm_label: confirm_label.into(), primary: !remove, ..Default::default() }, window, cx);
        let wb = self.wb.clone();
        window
            .spawn(cx, async move |cx| {
                if asked.await == Ok(Answer::Yes) {
                    wb.update_in(cx, |w, window, cx| {
                        let cwd = w.project.root.join(&cmd.cwd);
                        w.typed_terminal(&cwd, cmd.line.clone(), window, cx)
                    })
                    .ok();
                }
            })
            .detach();
    }

    fn add(&self, section: Section, dev: bool, window: &mut Window, cx: &mut App) {
        let title = format!("{} ({})", if dev { tr!("dependenciesPanel.add_a_development_dependency") } else { tr!("dependenciesPanel.add_a_dependency") }, where_label(&section));
        let prompt = Prompt { title, label: Some(tr!("dependenciesPanel.package_name_or_name_version").into()), confirm_label: tr!("dependenciesPanel.continue").into(), ..Default::default() };
        let answer = dialog::prompt(prompt, window, cx);
        let me = self.me.clone();
        window
            .spawn(cx, async move |cx| {
                let Ok(Some(text)) = answer.await else { return };
                if text.trim().is_empty() {
                    return;
                }
                let (name, version) = parse_spec(&text);
                me.update_in(cx, |p, window, cx| p.run(&section, Action::Add { name, version, dev }, window, cx)).ok();
            })
            .detach();
    }

    /// « Ajouter à … » / « (développement) », for each section a manager can add to.
    fn add_entries(&self, sections: &[Section]) -> Vec<Entry> {
        let mut out = Vec::new();
        for (i, s) in sections.iter().filter(|s| s.manager != PmKind::Pip && s.missing.is_none()).enumerate() {
            if i > 0 {
                out.push(Entry::Separator);
            }
            let w = where_label(s);
            for dev in [false, true] {
                let (me, s) = (self.me.clone(), s.clone());
                let label = if dev { tr!("dependenciesPanel.add_to_development", value = w.as_str()) } else { tr!("dependenciesPanel.add_to", value = w.as_str()) };
                out.push(Entry::item(label, move |window, cx| drop(me.update(cx, |p, cx| p.add(s.clone(), dev, window, cx)))).icon(IconName::Plus));
            }
        }
        out
    }

    /// « Vérifier les mises à jour » (or « Annuler… ») and « Actualiser ».
    fn panel_items(&self, blocked: bool) -> Vec<Entry> {
        let me = self.me.clone();
        let me2 = self.me.clone();
        let first = if self.checking.is_some() {
            Entry::item(tr!("dependenciesPanel.cancel_check"), move |_, cx| drop(me.update(cx, |p, cx| p.cancel(cx)))).icon(IconName::CircleX)
        } else {
            Entry::item(tr!("dependenciesPanel.check_for_updates"), move |_, cx| drop(me.update(cx, |p, cx| p.check(cx)))).icon(IconName::CloudDownload).disabled(blocked)
        };
        vec![first, Entry::item(tr!("dependenciesPanel.refresh"), move |_, cx| drop(me2.update(cx, |p, cx| p.load(cx)))).icon(IconName::RefreshCw).disabled(blocked)]
    }

    fn show_in_manifest(&self, d: &Dependency, s: &Section, window: &mut Window, cx: &mut App) {
        let Some(project) = self.project(cx) else { return };
        let path = project.root.join(&s.manifest);
        let key = d.rename.clone().unwrap_or_else(|| d.name.clone());
        let line = std::fs::read_to_string(&path).ok().and_then(|t| key_line(&t, &s.manifest, &key));
        self.wb.update(cx, |w, cx| w.open(path, line.map(|l| (l, 0)), window, cx)).ok();
    }

    fn row_menu(&self, d: &Dependency, s: &Section, blocked: bool) -> Vec<Entry> {
        let (compatible, latest) = updates(d);
        let update = |to: Option<String>| {
            let (me, s, name, kind) = (self.me.clone(), s.clone(), d.name.clone(), d.kind);
            move |window: &mut Window, cx: &mut App| {
                if let Some(to) = to.clone() {
                    drop(me.update(cx, |p, cx| p.run(&s, Action::Update { name: name.clone(), to, table: Some(kind) }, window, cx)));
                }
            }
        };
        let mut items = vec![
            Entry::item(compatible.as_ref().map_or_else(|| tr!("dependenciesPanel.update_compatible").to_string(), |c| tr!("dependenciesPanel.update_to_compatible", compatible = c.as_str()).to_string()), update(compatible.clone()))
                .icon(IconName::CircleArrowUp)
                .disabled(compatible.is_none()),
            Entry::item(latest.as_ref().map_or_else(|| tr!("dependenciesPanel.update_latest").to_string(), |l| tr!("dependenciesPanel.update_to_latest", latest = l.as_str()).to_string()), update(latest.clone()))
                .icon(IconName::CircleArrowUp)
                .disabled(latest.is_none()),
            {
                let (me, s, name, kind) = (self.me.clone(), s.clone(), d.name.clone(), d.kind);
                Entry::item(tr!("dependenciesPanel.remove_3"), move |window, cx| drop(me.update(cx, |p, cx| p.run(&s, Action::Remove { name: name.clone(), table: Some(kind) }, window, cx)))).svg("brand/trash-2.svg")
            },
            Entry::Separator,
        ];
        let (url, site) = page(d.manager, &d.name);
        let url = url.filter(|_| d.registry);
        items.push(Entry::item(tr!("dependenciesPanel.open_page", value = site), {
            let url = url.clone();
            move |_, cx| {
                if let Some(u) = &url {
                    cx.open_url(u);
                }
            }
        })
        .icon(IconName::ExternalLink)
        .disabled(url.is_none()));
        for issue in d.issues.iter().filter(|i| i.url.is_some()).take(5) {
            let url = issue.url.clone().unwrap_or_default();
            items.push(Entry::item(tr!("dependenciesPanel.open_advisory", id = issue.id.as_str()), move |_, cx| cx.open_url(&url)).icon(IconName::ExternalLink));
        }
        let name = d.name.clone();
        items.push(Entry::item(tr!("dependenciesPanel.copy_name"), move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(name.clone()))).icon(IconName::Copy));
        let (me, dep, sec) = (self.me.clone(), d.clone(), s.clone());
        items.push(Entry::item(tr!("dependenciesPanel.show_in_manifest"), move |window, cx| drop(me.update(cx, |p, cx| p.show_in_manifest(&dep, &sec, window, cx)))).icon(IconName::FileCode));
        items.push(Entry::Separator);
        items.extend(self.panel_items(blocked));
        items
    }

    /// The tool a section's manager needs, installed by its command typed in a terminal (confirmed).
    fn install(&self, s: &Section, window: &mut Window, cx: &mut App) {
        let Some(t) = s.missing.clone() else { return };
        let Some(line) = t.install.clone() else { return };
        let body = format!("{}\n\n{line}\n\n{}", tr!("dependenciesPanel.this_command_will_be_typed_2"), tr!("dependenciesPanel.it_installs_the_tool_on"));
        let asked = dialog::confirm(Confirm { title: tr!("dependenciesPanel.install", label = t.label.as_str()), body: Some(body), confirm_label: tr!("dependenciesPanel.install_2").into(), primary: true, ..Default::default() }, window, cx);
        let wb = self.wb.clone();
        window
            .spawn(cx, async move |cx| {
                if asked.await == Ok(Answer::Yes) {
                    wb.update_in(cx, |w, window, cx| {
                        let root = w.project.root.clone();
                        w.typed_terminal(&root, line.clone(), window, cx)
                    })
                    .ok();
                }
            })
            .detach();
    }
}

impl Focusable for DepsPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BasePanel for DepsPanel {
    fn panel_name(&self) -> &'static str {
        "dependencies"
    }

    fn set_active(&mut self, active: bool, _: &mut Window, cx: &mut Context<Self>) {
        self.shown = active;
        cx.notify();
    }
}

impl Panel for DepsPanel {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        h_flex().gap_2().child(icon(IconName::Package, 14.).flex_shrink_0()).child(tr!("dependenciesPanel.dependencies"))
    }

    fn title_bar(&self, _: &App) -> bool {
        false
    }
}

/// The columns (`grid-cols-[minmax(0,1fr)_32px_56px_52px_60px_14px]`, 4 px apart).
const COLUMNS: [f32; 5] = [32., 56., 52., 60., 14.];

impl Render for DepsPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let muted = theme.muted_foreground;
        let blocked = self.blocked(cx);
        let restricted_label = tr!("projectStore.trust_the_project_to_run").to_string();
        let tool = |id: &'static str, name: IconName, label: String, cx: &App| {
            icon_button(id, name, 24., 14., cx).tip(Side::Bottom, if blocked { restricted_label.clone() } else { label }, None::<&str>).when(blocked, |b| b.opacity(0.4))
        };

        let heading = h_flex()
            .id("deps-heading")
            .h_9()
            .flex_shrink_0()
            .items_center()
            .gap_2()
            .pl(px(14.))
            .pr(px(10.))
            .text_size(px(11.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(muted)
            .child(div().flex_1().truncate().child(tr!("dependenciesPanel.dependencies").to_uppercase()))
            .map(|s| {
                if self.checking.is_some() {
                    s.child(
                        icon_button("deps-cancel", IconName::X, 24., 14., cx)
                            .map(|b| b.child(icon(IconName::LoaderCircle, 14.).with_animation("deps-spin", Animation::new(std::time::Duration::from_secs(1)).repeat(), |i, d| i.transform(Transformation::rotate(percentage(d))))))
                            .tip(Side::Bottom, tr!("dependenciesPanel.cancel_check"), None::<&str>)
                            .on_click(cx.listener(|this, _, _, cx| this.cancel(cx))),
                    )
                } else {
                    s.child(tool("deps-check", IconName::CloudDownload, tr!("dependenciesPanel.check_for_updates_network").into(), cx).when(!blocked, |b| b.on_click(cx.listener(|this, _, _, cx| this.check(cx)))))
                }
            })
            .child({
                let me = self.me.clone();
                tool("deps-add", IconName::Plus, tr!("dependenciesPanel.add_2").into(), cx).when(!blocked, |b| {
                    b.on_click(move |e, window, cx| {
                        let Some(items) = me.upgrade().map(|p| { let p = p.read(cx); p.add_entries(&p.sections) }) else { return };
                        menu::show(items, e.position(), false, window, cx);
                    })
                })
            })
            .child(tool("deps-refresh", IconName::RefreshCw, tr!("dependenciesPanel.refresh").into(), cx).when(!blocked, |b| b.on_click(cx.listener(|this, _, _, cx| this.load(cx)))));

        let all: Vec<&Dependency> = self.sections.iter().flat_map(|s| s.deps.iter()).collect();
        let n_updates = all.iter().filter(|d| { let (c, l) = updates(d); c.is_some() || l.is_some() }).count();
        let n_problems = all.iter().filter(|d| !d.issues.is_empty()).count();
        let count = |n: usize| if n > 0 { format!(" ({n})") } else { String::new() };
        let filter = |id: &'static str, label: String, f: Filter, cx: &mut Context<Self>| {
            segment(id, label, self.filter == f, cx).on_click(cx.listener(move |this, _, _, cx| {
                this.filter = f;
                cx.notify();
            }))
        };
        let focused = self.query.read(cx).focus_handle(cx).is_focused(window);
        let tools = v_flex()
            .gap(px(6.))
            .px_3()
            .pb_2()
            .child(
                segmented(cx)
                    .flex_nowrap()
                    .child(filter("deps-all", tr!("dependenciesPanel.all").into(), Filter::All, cx))
                    .child(filter("deps-updates", tr!("dependenciesPanel.to_update", value = count(n_updates)), Filter::Updates, cx))
                    .child(filter("deps-issues", tr!("dependenciesPanel.problems", value = count(n_problems)), Filter::Issues, cx)),
            )
            .child(
                h_flex()
                    .h(px(30.))
                    .items_center()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(if focused { theme.primary } else { theme.border })
                    .bg(t.surface_raised)
                    .px(px(10.))
                    .text_size(px(12.5))
                    .child(Input::new(&self.query).appearance(false).px_0().py_0().h(px(28.)).flex_1().text_size(px(12.5))),
            )
            .when(!self.checked_once && self.checking.is_none() && !self.sections.is_empty(), |s| s.child(div().text_size(px(11.5)).text_color(muted).child(tr!("dependenciesPanel.latest_versions_and_problems_check"))));

        // `visibleSections`: dependencies kept by the filter and the search; a section with something to say stays.
        let q = self.query.read(cx).value().trim().to_lowercase();
        let keep = |d: &Dependency| {
            let by_filter = match self.filter {
                Filter::All => true,
                Filter::Updates => newer(d.latest.as_deref(), d.resolved.as_deref()) || newer(d.latest_compatible.as_deref(), d.resolved.as_deref()),
                Filter::Issues => !d.issues.is_empty(),
            };
            by_filter && (q.is_empty() || d.name.to_lowercase().contains(&q))
        };
        let shown: Vec<Section> = self
            .sections
            .iter()
            .map(|s| Section { deps: s.deps.iter().filter(|d| keep(d)).cloned().collect(), ..s.clone() })
            .filter(|s| !s.deps.is_empty() || s.error.is_some() || s.missing.is_some() || s.note.is_some() || (self.filter == Filter::All && q.is_empty()))
            .collect();

        let mut body: Vec<AnyElement> = Vec::new();
        let note = |text: String, color: Hsla| div().px_2().py_1().text_size(px(12.5)).text_color(color).child(text).into_any_element();
        if let Some(f) = &self.failure {
            body.push(note(f.clone(), theme.danger));
        }
        if self.loading && self.sections.is_empty() {
            body.push(note(tr!("dependenciesPanel.reading_dependencies").into(), muted));
        }
        if !self.loading && self.failure.is_none() && self.sections.is_empty() {
            body.push(note(tr!("dependenciesPanel.no_package_manager_detected_cargo").into(), muted));
        }
        let checked_once = self.checked_once;
        for (si, s) in shown.iter().enumerate() {
            let full = self.sections.iter().find(|x| x.manager == s.manager && x.dir == s.dir).cloned().unwrap_or_else(|| s.clone());
            let header_menu = {
                let (me, wb, sec) = (self.me.clone(), self.wb.clone(), full.clone());
                move |e: &MouseDownEvent, window: &mut Window, cx: &mut App| {
                    let Some(p) = me.upgrade() else { return };
                    let root = wb.upgrade().map(|w| w.read(cx).project.root.clone()).unwrap_or_default();
                    let mut items = Vec::new();
                    let open = |file: String| {
                        let (wb, path) = (wb.clone(), root.join(&file));
                        move |window: &mut Window, cx: &mut App| drop(wb.update(cx, |w, cx| w.open(path.clone(), None, window, cx)))
                    };
                    items.push(Entry::item(tr!("dependenciesPanel.open", manifest = sec.manifest.as_str()), open(sec.manifest.clone())).icon(IconName::FileCode));
                    if let Some(lock) = &sec.lockfile {
                        items.push(Entry::item(tr!("dependenciesPanel.open_2", lockfile = lock.as_str()), open(lock.clone())).icon(IconName::FileLock));
                    }
                    items.push(Entry::Separator);
                    let p = p.read(cx);
                    items.extend(p.add_entries(std::slice::from_ref(&sec)));
                    items.push(Entry::Separator);
                    items.extend(p.panel_items(blocked));
                    menu::show(items, e.position, false, window, cx);
                    cx.stop_propagation();
                }
            };
            let mut group = v_flex().mb_2().child(
                h_flex()
                    .id(SharedString::from(format!("deps-section-{si}")))
                    .h(px(26.))
                    .items_center()
                    .gap_2()
                    .px_2()
                    .text_size(px(12.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .on_mouse_down(MouseButton::Right, header_menu)
                    .child(div().truncate().child(where_label(s)))
                    .child(div().text_size(px(11.)).font_weight(FontWeight::NORMAL).text_color(muted).child(s.deps.len().to_string())),
            );
            if let Some(m) = &s.missing {
                let (me, sec) = (self.me.clone(), full.clone());
                group = group.child(
                    v_flex()
                        .mx_1()
                        .mb_1()
                        .gap(px(6.))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(t.accent_2.opacity(0.45))
                        .bg(t.accent_2_muted)
                        .px(px(10.))
                        .py_2()
                        .text_size(px(12.))
                        .child(div().text_color(t.accent_2).child(format!("{} {}", m.label, tr!("dependenciesPanel.is_not_on_the_path"))))
                        .when(m.install.is_some(), |c| {
                            c.child(
                                div()
                                    .id(SharedString::from(format!("deps-install-{si}")))
                                    .rounded(px(6.))
                                    .border_1()
                                    .border_color(theme.border)
                                    .bg(theme.background)
                                    .px_2()
                                    .py(px(2.))
                                    .text_size(px(12.))
                                    .hover(|s| s.bg(theme.list_hover))
                                    .child(tr!("dependenciesPanel.install_3"))
                                    .on_click(move |_, window, cx| drop(me.update(cx, |p, cx| p.install(&sec, window, cx)))),
                            )
                        }),
                );
            }
            if let Some(e) = &s.error {
                group = group.child(div().mx_1().mb_1().rounded(px(8.)).border_1().border_color(theme.danger.opacity(0.45)).bg(theme.danger.opacity(0.1)).px(px(10.)).py_2().text_size(px(12.)).text_color(theme.danger).child(e.clone()));
            }
            if let Some(n) = &s.note {
                group = group.child(div().mx_1().mb_1().px(px(6.)).text_size(px(11.5)).text_color(muted).child(n.clone()));
            }
            if !s.deps.is_empty() {
                let heads = [tr!("dependenciesPanel.requested").to_string(), tr!("dependenciesPanel.installed").into(), tr!("dependenciesPanel.latest").into()];
                group = group.child(
                    h_flex()
                        .gap_1()
                        .px_2()
                        .text_size(px(11.))
                        .text_color(muted)
                        .child(div().flex_1().min_w_0().truncate().child(tr!("dependenciesPanel.name")))
                        .child(div().w(px(COLUMNS[0])).truncate().child("Type"))
                        .children(heads.into_iter().zip(&COLUMNS[1..4]).map(|(h, w)| div().w(px(*w)).flex_shrink_0().truncate().child(h)))
                        .child(div().w(px(COLUMNS[4])).flex_shrink_0().child("!")),
                );
            }
            for (di, d) in s.deps.iter().enumerate() {
                let (compatible, latest) = updates(d);
                let next = latest.clone().or(compatible.clone());
                let lvl = next.as_deref().zip(d.resolved.as_deref()).map(|(n, r)| level(r, n));
                let dot = lvl.map(|l| match l {
                    Level::Major => theme.danger,
                    Level::Minor => t.accent_2,
                    Level::Patch => theme.primary,
                });
                let severity = d.issues.iter().map(|i| i.severity.to_lowercase()).collect::<Vec<_>>();
                let issue_color = if severity.iter().any(|x| ["critical", "high", "vulnerability"].contains(&x.as_str())) {
                    theme.danger
                } else if severity.iter().any(|x| ["moderate", "medium"].contains(&x.as_str())) {
                    t.accent_2
                } else {
                    muted
                };
                let tip = format!(
                    "{}{}{}{}",
                    d.rename.as_ref().map(|r| format!("{r} → ")).unwrap_or_default(),
                    d.name,
                    if d.inherited { tr!("dependenciesPanel.inherited_from_the_workspace").to_string() } else { String::new() },
                    d.target.as_ref().map(|t| format!(" · {t}")).unwrap_or_default()
                );
                let hover = theme.list_hover;
                let mono = |w: f32| div().w(px(w)).flex_shrink_0().truncate().font_family("JetBrains Mono").text_size(px(11.5));
                let (me, me_m, dep, dep_m, sec, sec_m) = (self.me.clone(), self.me.clone(), d.clone(), d.clone(), full.clone(), full.clone());
                group = group.child(
                    h_flex()
                        .id(SharedString::from(format!("deps-{si}-{di}")))
                        .h(px(26.))
                        .gap_1()
                        .items_center()
                        .rounded(px(6.))
                        .px_2()
                        .text_size(px(12.5))
                        .hover(move |s| s.bg(hover))
                        .tip(Side::Right, tip, None::<&str>)
                        .child(div().flex_1().min_w_0().truncate().child(d.rename.clone().unwrap_or_else(|| d.name.clone())))
                        .child(div().w(px(COLUMNS[0])).flex_shrink_0().truncate().text_size(px(11.)).text_color(muted).child(kind_label(d.kind)))
                        .child(mono(COLUMNS[1]).text_color(muted).child(if d.requirement.is_empty() { "—".to_string() } else { d.requirement.clone() }))
                        .child(mono(COLUMNS[2]).child(d.resolved.clone().unwrap_or_else(|| "—".into())))
                        .child(
                            h_flex()
                                .w(px(COLUMNS[3]))
                                .flex_shrink_0()
                                .min_w_0()
                                .items_center()
                                .gap_1()
                                .font_family("JetBrains Mono")
                                .text_size(px(11.5))
                                .children(dot.map(|c| div().size(px(6.)).flex_shrink_0().rounded_full().bg(c)))
                                .child(div().min_w_0().truncate().child(d.latest.clone().unwrap_or_else(|| if checked_once { "—".into() } else { String::new() }))),
                        )
                        .child(div().w(px(COLUMNS[4])).flex_shrink_0().text_center().text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).text_color(issue_color).child(if d.issues.is_empty() { String::new() } else { d.issues.len().to_string() }))
                        .on_click(move |_, window, cx| drop(me.update(cx, |p, cx| p.show_in_manifest(&dep, &sec, window, cx))))
                        .on_mouse_down(MouseButton::Right, move |e, window, cx| {
                            let Some(items) = me_m.upgrade().map(|p| p.read(cx).row_menu(&dep_m, &sec_m, blocked)) else { return };
                            menu::show(items, e.position, false, window, cx);
                            cx.stop_propagation();
                        }),
                );
            }
            body.push(group.into_any_element());
        }

        let list_menu = {
            let me = self.me.clone();
            move |e: &MouseDownEvent, window: &mut Window, cx: &mut App| {
                let Some(items) = me.upgrade().map(|p| {
                    let p = p.read(cx);
                    let mut items = p.panel_items(blocked);
                    items.push(Entry::Separator);
                    items.extend(p.add_entries(&p.sections));
                    items
                }) else {
                    return;
                };
                menu::show(items, e.position, false, window, cx);
            }
        };
        let list = div()
            .relative()
            .flex_1()
            .min_h_0()
            .child(v_flex().id("deps-list").size_full().overflow_y_scroll().track_scroll(&self.scroll).px_2().pb_2().on_mouse_down(MouseButton::Right, list_menu).children(body))
            .child(gpui_kit::component::scroll::Scrollbar::vertical(&self.scroll));
        v_flex().size_full().bg(theme.background).track_focus(&self.focus).child(gpui_kit::component::dock::header_drag(heading, cx.entity_id(), cx)).child(tools).child(list)
    }
}

#[cfg(test)]
mod tests {
    use super::{level, newer, parse_spec, Level};

    #[test]
    fn versions_compare_and_specs_split() {
        assert!(newer(Some("1.10.0"), Some("1.9.3")));
        assert!(!newer(Some("1.0.0"), Some("1.0.0-beta")));
        assert!(!newer(None, Some("1.0.0")));
        assert_eq!(level("0.3.1", "0.4.0"), Level::Major);
        assert_eq!(level("1.3.1", "1.4.0"), Level::Minor);
        assert_eq!(level("1.3.1", "1.3.2"), Level::Patch);
        assert_eq!(parse_spec("@scope/name@1.2"), ("@scope/name".into(), Some("1.2".into())));
        assert_eq!(parse_spec("serde"), ("serde".into(), None));
    }
}
