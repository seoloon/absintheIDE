//! The window without a project (`Home.tsx`, design jet-01 « Accueil »): the brand and its actions on the left, the
//! recent projects (in folders) and what was detected in the selected one on the right, over a dotted background whose
//! light spot wanders (`WanderingDots.tsx`).
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use absinthe_core::persist::RecentProject;
use absinthe_i18n::tr;
use absinthe_project::detect::ProjectProfile;
use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::shell::Shell;
use crate::style;
use crate::ui::dialog::{self, Prompt};
use crate::ui::menu::{self, Entry};
use crate::ui::{button, icon, kbd, Side, Tipped as _, Variant};
use crate::welcome::mark;
use crate::windows;
use crate::workbench::Workbench;

actions!(home, [OpenFolder, Settings, NewWindow, Forget]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        // Ctrl+O, Ctrl+, and Ctrl+Maj+N come with the shortcuts (`keymap::bind`).
        KeyBinding::new("delete", Forget, Some("AbHomeList")),
    ]);
}

/// `initials`: the first letters of the first two words, else the name's first two.
fn initials(name: &str) -> String {
    let words: Vec<&str> = name.split(|c: char| c.is_whitespace() || "._-".contains(c)).filter(|w| !w.is_empty()).collect();
    let s: String = if words.len() > 1 { words[0].chars().take(1).chain(words[1].chars().take(1)).collect() } else { name.chars().take(2).collect() };
    s.to_uppercase()
}

/// `when`: « ce matin », « aujourd'hui », « hier », the weekday within a week, else the day and month.
fn when(opened_at: u64) -> String {
    use jiff::{tz::TimeZone, Timestamp};
    let tz = TimeZone::system();
    let Ok(opened) = Timestamp::from_second(opened_at as i64) else { return String::new() };
    let opened = opened.to_zoned(tz.clone());
    let now = Timestamp::now().to_zoned(tz);
    let days = (now.date() - opened.date()).get_days();
    if days <= 0 {
        return if opened.hour() < 12 { tr!("home.this_morning").into() } else { tr!("home.today").into() };
    }
    if days == 1 {
        return tr!("history.yesterday").into();
    }
    if days < 7 {
        let names: Vec<&str> = tr!("rs.app.home.weekdays").split(',').collect();
        return names.get(opened.weekday().to_sunday_zero_offset() as usize).copied().unwrap_or_default().to_string();
    }
    let months: Vec<&str> = tr!("rs.app.home.months").split(',').collect();
    tr!("rs.app.home.day_month", day = opened.day(), month = months.get(opened.month() as usize - 1).copied().unwrap_or_default())
}

/// What the home reads of a project without opening it (`home_overview`, `home_detect`).
struct Found {
    profile: ProjectProfile,
    ms: u128,
    /// Asked only when the project has services (`home_detect`).
    docker_running: Option<bool>,
}

pub struct Home {
    shell: Arc<Shell>,
    recent: Vec<RecentProject>,
    filter: Entity<InputState>,
    selected: Option<String>,
    /// Each project's first two technologies (`overview.stack`).
    stacks: HashMap<String, Vec<String>>,
    found: Option<Found>,
    detecting: Option<Task<()>>,
    new_window: bool,
    /// Folders closed by a click on their row.
    /// shortcut: kept for the session; the Tauri app keeps them in its webview storage. Persist with the home's settings.
    closed: Vec<String>,
    dots: Entity<Dots>,
    list_focus: FocusHandle,
    focus: FocusHandle,
    _filter: Subscription,
}

impl Home {
    pub fn new(shell: Arc<Shell>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let recent = shell.store.load_recent();
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("home.filter")));
        let sub = cx.subscribe(&filter, |_, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change) {
                cx.notify();
            }
        });
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut this = Self {
            selected: recent.first().map(|r| r.path.clone()),
            shell,
            recent,
            filter,
            stacks: HashMap::new(),
            found: None,
            detecting: None,
            new_window: false,
            closed: Vec::new(),
            dots: cx.new(|_| Dots::new()),
            list_focus: cx.focus_handle(),
            focus,
            _filter: sub,
        };
        this.read_stacks(cx);
        this.detect(cx);
        this
    }

    fn read_stacks(&mut self, cx: &mut Context<Self>) {
        let (fs, paths) = (self.shell.fs.clone(), self.recent.iter().map(|r| r.path.clone()).collect::<Vec<_>>());
        let reading = self.shell.spawn(async move {
            let mut out = HashMap::new();
            for path in paths {
                let root = PathBuf::from(&path);
                if root.is_dir() {
                    let p = absinthe_project::detect::detect(fs.as_ref(), &root).await;
                    out.insert(path, p.technologies.into_iter().filter(|t| t.id != "compose").take(2).map(|t| t.label).collect());
                }
            }
            out
        });
        cx.spawn(async move |this, cx| {
            if let Some(stacks) = reading.await {
                this.update(cx, |this, cx| {
                    this.stacks = stacks;
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    /// The card follows the selection; an older answer never replaces a newer one.
    fn detect(&mut self, cx: &mut Context<Self>) {
        self.found = None;
        let Some(path) = self.selected.clone() else { return };
        let fs = self.shell.fs.clone();
        let reading = self.shell.spawn(async move {
            let root = PathBuf::from(path);
            if !root.is_dir() {
                return None;
            }
            let t = Instant::now();
            let profile = absinthe_project::detect::detect(fs.as_ref(), &root).await;
            let ms = t.elapsed().as_millis();
            let docker_running = if profile.services.is_empty() { None } else { Some(matches!(absinthe_docker::detect::detect(&crate::workbench::docker_env()).await, absinthe_docker::DockerState::Running { .. })) };
            Some(Found { profile, ms, docker_running })
        });
        self.detecting = Some(cx.spawn(async move |this, cx| {
            let found = reading.await.flatten();
            this.update(cx, |this, cx| {
                this.found = found;
                cx.notify();
            })
            .ok();
        }));
    }

    fn select(&mut self, path: String, cx: &mut Context<Self>) {
        if self.selected.as_deref() != Some(path.as_str()) {
            self.selected = Some(path);
            self.detect(cx);
            cx.notify();
        }
    }

    /// Off the list right away; written back if the store refuses.
    fn forget(&mut self, path: &str, cx: &mut Context<Self>) {
        if self.shell.store.forget_recent(path).is_err() {
            return;
        }
        self.recent.retain(|r| r.path != path);
        if self.selected.as_deref() == Some(path) {
            self.selected = None;
            self.detect(cx);
        }
        cx.notify();
    }

    fn file(&mut self, paths: Vec<String>, folder: Option<String>, cx: &mut Context<Self>) {
        let folder = folder.map(|f| f.trim().to_string()).filter(|f| !f.is_empty());
        if self.shell.store.set_recent_folder(&paths, folder.clone()).is_ok() {
            for r in self.recent.iter_mut().filter(|r| paths.contains(&r.path)) {
                r.folder = folder.clone();
            }
            cx.notify();
        }
    }

    fn folders(&self) -> Vec<String> {
        let mut f: Vec<String> = self.recent.iter().filter_map(|r| r.folder.clone()).collect();
        f.sort_by_key(|a| a.to_lowercase());
        f.dedup();
        f
    }

    /// Opens `path` in this window or a new one (« Cette fenêtre / Nouvelle fenêtre »).
    fn open(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        // A remote project: its host is connected first (its questions come as cards).
        let closing = (!self.new_window).then(|| window.window_handle());
        if crate::shell::ssh_alias(&path.display().to_string()).is_some() {
            return crate::home_dialogs::connect_remote(self.shell.clone(), path.display().to_string(), closing, window, cx);
        }
        if !path.is_dir() {
            let _ = dialog::confirm(
                dialog::Confirm {
                    title: tr!("home.cannot_open_the_project").into(),
                    body: Some(tr!("rs.app.projects.the_folder_no_longer_exists").into()),
                    confirm_label: tr!("home.close").into(),
                    primary: true,
                    ..Default::default()
                },
                window,
                cx,
            );
            return;
        }
        windows::open_then_close(&self.shell, path, closing, cx);
    }

    fn open_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let closing = (!self.new_window).then(|| window.window_handle());
        windows::pick_and_open(self.shell.clone(), closing, cx);
    }

    /// Asks a folder's name, then files `paths` in it.
    fn ask_folder(&self, prompt: Prompt, paths: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let answer = dialog::prompt(prompt, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Some(name)) = answer.await {
                this.update(cx, |this, cx| this.file(paths, Some(name), cx)).ok();
            }
        })
        .detach();
    }

    fn project_menu(&self, r: &RecentProject, cx: &mut Context<Self>) -> Vec<Entry> {
        let this = cx.weak_entity();
        let mut into: Vec<Entry> = self
            .folders()
            .into_iter()
            .filter(|f| Some(f) != r.folder.as_ref())
            .map(|f| {
                let (this, path, folder) = (this.clone(), r.path.clone(), f.clone());
                Entry::item(f, move |_, cx| {
                    this.update(cx, |h, cx| h.file(vec![path.clone()], Some(folder.clone()), cx)).ok();
                })
                .icon(IconName::Folder)
            })
            .collect();
        let (t, path) = (this.clone(), r.path.clone());
        into.push(
            Entry::item(tr!("home.new_folder"), move |window, cx| {
                let prompt = Prompt { title: tr!("home.new_folder_title").into(), label: Some(tr!("home.folder_name").into()), confirm_label: tr!("home.create").into(), ..Default::default() };
                t.update(cx, |h, cx| h.ask_folder(prompt, vec![path.clone()], window, cx)).ok();
            })
            .icon(IconName::FolderPlus),
        );
        let mut items = vec![Entry::submenu(tr!("home.move_to_folder"), Some(IconName::FolderInput), into)];
        if r.folder.is_some() {
            let (t, path) = (this.clone(), r.path.clone());
            items.push(Entry::item(tr!("home.remove_from_folder"), move |_, cx| {
                t.update(cx, |h, cx| h.file(vec![path.clone()], None, cx)).ok();
            })
            .icon(IconName::FolderMinus));
        }
        let (t, path) = (this, r.path.clone());
        items.push(Entry::item(tr!("home.remove_from_recent_projects"), move |_, cx| {
            t.update(cx, |h, cx| h.forget(&path, cx)).ok();
        })
        .icon(IconName::X)
        .shortcut(tr!("keys.delete")));
        items
    }

    fn folder_menu(&self, folder: &str, cx: &mut Context<Self>) -> Vec<Entry> {
        let paths: Vec<String> = self.recent.iter().filter(|r| r.folder.as_deref() == Some(folder)).map(|r| r.path.clone()).collect();
        let this = cx.weak_entity();
        let (t, p, f) = (this.clone(), paths.clone(), folder.to_string());
        vec![
            Entry::item(tr!("home.rename_folder"), move |window, cx| {
                let prompt = Prompt { title: tr!("home.rename_folder").into(), label: Some(tr!("home.folder_name").into()), initial: f.clone(), confirm_label: tr!("home.rename").into(), ..Default::default() };
                t.update(cx, |h, cx| h.ask_folder(prompt, p.clone(), window, cx)).ok();
            })
            .icon(IconName::Pencil),
            Entry::item(tr!("home.ungroup"), move |_, cx| {
                this.update(cx, |h, cx| h.file(paths.clone(), None, cx)).ok();
            })
            .icon(IconName::FolderMinus),
        ]
    }

    /// One of the left column's actions: 40 px, its icon, its label, its keys.
    fn action(id: &'static str, name: IconName, accent: bool, label: String, keys: Option<&'static str>, cx: &App) -> Stateful<Div> {
        let theme = cx.theme();
        let hover = theme.list_hover;
        h_flex()
            .id(id)
            .h(px(40.))
            .items_center()
            .gap_3()
            .rounded(px(6.))
            .pl(px(10.))
            .pr_2()
            .text_size(px(13.5))
            .hover(move |s| s.bg(hover))
            .child(icon(name, 16.).flex_shrink_0().text_color(if accent { theme.primary } else { theme.muted_foreground }))
            .child(div().flex_1().child(label))
            .children(keys.map(|k| h_flex().gap(px(3.)).child(kbd(if crate::keymap::MAC { "⌘" } else { "Ctrl" }, cx)).child(kbd(k, cx))))
    }

    fn row(&self, r: &RecentProject, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let on = self.selected.as_deref() == Some(r.path.as_str());
        let windows = crate::workbench::windows_of(&PathBuf::from(&r.path), cx);
        let right = if windows > 0 {
            if windows == 1 { tr!("count.window_one", count = windows) } else { tr!("count.window_other", count = windows) }
        } else {
            when(r.opened_at)
        };
        let stack = self.stacks.get(&r.path).filter(|s| !s.is_empty()).map(|s| s.join(" · "));
        let small = |id: SharedString, name: IconName, right: f32| {
            let (hover, fg) = (theme.list_hover, theme.foreground);
            div()
                .id(id)
                .absolute()
                .right(px(right))
                .top(px(14.))
                .flex()
                .size_6()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .text_color(theme.muted_foreground)
                .invisible()
                .group_hover("home-row", |s| s.visible())
                .hover(move |s| s.bg(hover).text_color(fg))
                .child(icon(name, 14.))
        };
        let (p1, p2, p3, p4) = (r.path.clone(), r.path.clone(), r.path.clone(), r.path.clone());
        let row = r.clone();
        let row2 = r.clone();
        div()
            .group("home-row")
            .relative()
            .flex_shrink_0()
            .when(r.folder.is_some(), |s| s.pl_4())
            .child(
                h_flex()
                    .id(SharedString::from(format!("recent-{}", r.path)))
                    .w_full()
                    .items_center()
                    .gap_3()
                    .rounded(px(10.))
                    .px_3()
                    // 10 px less the border standing in for Tauri's outline (which takes no room).
                    .py(px(9.))
                    .text_size(px(13.))
                    .border_1()
                    .map(|s| if on { s.bg(t.accent_muted).border_color(theme.primary.opacity(0.35)) } else { s.border_color(transparent_black()).hover(|s| s.bg(theme.list_hover)) })
                    .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                        window.focus(&this.list_focus, cx);
                        this.select(p1.clone(), cx);
                        if e.click_count() == 2 {
                            this.open(PathBuf::from(&p1), window, cx);
                        }
                    }))
                    .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                        this.select(p2.clone(), cx);
                        let items = this.project_menu(&row, cx);
                        menu::show(items, e.position, false, window, cx);
                    }))
                    .child(
                        div()
                            .flex()
                            .size_8()
                            .flex_shrink_0()
                            .items_center()
                            .justify_center()
                            .rounded(px(8.))
                            .border_1()
                            .border_color(theme.border)
                            .bg(t.surface_raised)
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(initials(&r.name)),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .line_height(relative(1.25))
                            .map(|s| match crate::shell::ssh_alias(&r.path) {
                                // « Distant » beside a project on an SSH host.
                                Some(_) => s.child(h_flex().gap(px(6.)).min_w_0().child(div().truncate().font_weight(FontWeight::MEDIUM).child(r.name.clone())).child(div().flex_shrink_0().rounded(px(4.)).border_1().border_color(theme.border).px_1().text_size(px(10.)).text_color(theme.muted_foreground).child(tr!("home.remote").to_uppercase()))),
                                None => s.child(div().truncate().font_weight(FontWeight::MEDIUM).child(r.name.clone())),
                            })
                            .child(div().truncate().font_family("JetBrains Mono").text_size(px(11.)).text_color(theme.muted_foreground).child(r.path.clone())),
                    )
                    .children(stack.map(|s| {
                        div()
                            .flex()
                            .h(px(22.))
                            .flex_shrink_0()
                            .items_center()
                            .rounded(px(8.))
                            .border_1()
                            .border_color(theme.border)
                            .bg(t.surface_raised)
                            .px_2()
                            .text_size(px(11.))
                            .text_color(theme.muted_foreground)
                            .child(s)
                    }))
                    .child(
                        div()
                            .min_w(px(72.))
                            .flex_shrink_0()
                            .whitespace_nowrap()
                            .text_right()
                            .text_size(px(12.))
                            .text_color(theme.muted_foreground)
                            .group_hover("home-row", |s| s.invisible())
                            .child(right),
                    ),
            )
            .child(
                small(format!("more-{}", r.path).into(), IconName::Ellipsis, 36.)
                    .tip(Side::Top, tr!("home.actions_for", name = r.name.as_str()), None::<&str>)
                    .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                        this.select(p3.clone(), cx);
                        let items = this.project_menu(&row2, cx);
                        menu::show(items, e.position(), false, window, cx);
                    })),
            )
            .child(
                small(format!("forget-{}", r.path).into(), IconName::X, 10.)
                    .tip(Side::Top, tr!("home.remove_from_recent_projects"), Some("Suppr"))
                    .on_click(cx.listener(move |this, _, _, cx| this.forget(&p4, cx))),
            )
            .into_any_element()
    }

    fn folder_row(&self, folder: &str, count: usize, open: bool, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let (f1, f2, f3) = (folder.to_string(), folder.to_string(), folder.to_string());
        h_flex()
            .group("home-folder")
            .flex_shrink_0()
            .items_center()
            .gap_1()
            .child(
                h_flex()
                    .id(SharedString::from(format!("folder-{folder}")))
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap_2()
                    .rounded(px(6.))
                    .px_3()
                    .py(px(6.))
                    .text_size(px(13.))
                    .font_weight(FontWeight::MEDIUM)
                    .hover(|s| s.bg(theme.list_hover))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(i) = this.closed.iter().position(|c| *c == f1) {
                            this.closed.remove(i);
                        } else {
                            this.closed.push(f1.clone());
                        }
                        cx.notify();
                    }))
                    .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                        let items = this.folder_menu(&f2, cx);
                        menu::show(items, e.position, false, window, cx);
                    }))
                    .child(icon(if open { IconName::ChevronDown } else { IconName::ChevronRight }, 14.).flex_shrink_0().text_color(theme.muted_foreground))
                    .child(icon(IconName::Folder, 14.).flex_shrink_0().text_color(theme.muted_foreground))
                    .child(div().truncate().child(folder.to_string()))
                    .child(div().text_size(px(12.)).font_weight(FontWeight::NORMAL).text_color(theme.muted_foreground).child(count.to_string())),
            )
            .child(
                div()
                    .id(SharedString::from(format!("folder-more-{folder}")))
                    .mr(px(10.))
                    .flex()
                    .size_6()
                    .flex_shrink_0()
                    .items_center()
                    .justify_center()
                    .rounded(px(8.))
                    .text_color(theme.muted_foreground)
                    .invisible()
                    .group_hover("home-folder", |s| s.visible())
                    .hover(|s| s.bg(theme.list_hover).text_color(theme.foreground))
                    .child(icon(IconName::Ellipsis, 14.))
                    .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                        let items = this.folder_menu(&f3, cx);
                        menu::show(items, e.position(), false, window, cx);
                    })),
            )
            .into_any_element()
    }

    /// `DetectionCard`: stack, scripts and services read from the selected project's manifests.
    fn card(&self, name: &str, cx: &App) -> Option<AnyElement> {
        let found = self.found.as_ref()?;
        let theme = cx.theme();
        let t = style::tokens(cx);
        let p = &found.profile;
        let muted = theme.muted_foreground;
        let pm = p.package_managers.iter().find(|m| !matches!(m.kind, absinthe_project::detect::PmKind::Cargo)).or(p.package_managers.first()).map(|m| m.kind.name());
        let stack: Vec<_> = p.technologies.iter().filter(|t| t.id != "compose").collect();
        let rows: Vec<String> = stack
            .chunks(2)
            .take(3)
            .map(|r| r.iter().map(|t| match &t.version { Some(v) if !["next", "react", "rust"].contains(&t.id.as_str()) => format!("{} {v}", t.label), _ => t.label.clone() }).collect::<Vec<_>>().join(" · "))
            .collect();
        let names: Vec<String> = p.scripts.iter().take(8).map(|s| s.label.rsplit(':').next().unwrap_or(&s.label).to_string()).collect();
        let dash = || div().text_color(muted).child("—");
        let head = |s: String| div().text_size(px(11.5)).text_color(muted).child(s);
        let col = || v_flex().min_w_0().flex_1().gap(px(6.));
        Some(
            v_flex()
                .gap(px(14.))
                .rounded(px(10.))
                .border_1()
                .border_color(theme.border)
                .bg(t.surface_raised)
                .p(px(18.))
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(10.))
                        .child(icon(IconName::Search, 16.).text_color(theme.primary))
                        .child(div().flex_1().truncate().font_weight(FontWeight::SEMIBOLD).child(format!("{} {name}", tr!("detectionCard.what_i_detected_in"))))
                        .child(div().text_size(px(12.)).text_color(muted).child(format!("{} {} ms", tr!("detectionCard.analyzed_in"), found.ms))),
                )
                .child(
                    h_flex()
                        .items_start()
                        .gap(px(14.))
                        .text_size(px(12.5))
                        .child(col().child(head(tr!("detectionCard.stack").into())).map(|c| if rows.is_empty() { c.child(dash()) } else { c.children(rows.into_iter().map(|r| div().child(r))) }))
                        .child(col().child(head(match pm { Some(pm) => format!("Scripts ({pm})"), None => "Scripts".into() })).map(|c| {
                            if names.is_empty() { c.child(dash()) } else { c.child(div().font_family("JetBrains Mono").text_size(px(12.)).child(names.join(" · "))) }
                        }))
                        .child(col().child(head("Services".into())).map(|c| {
                            if p.services.is_empty() {
                                c.child(dash())
                            } else {
                                c.children(p.services.iter().take(3).map(|s| div().child(match &s.image { Some(i) => format!("{} ({})", s.name, i.split(':').next().unwrap_or(i)), None => s.name.clone() })))
                            }
                            .when(found.docker_running == Some(false), |c| c.child(div().text_color(t.accent_2).child(tr!("detectionCard.docker_is_not_running"))))
                        })),
                )
                .children(p.warnings.first().map(|w| div().text_size(px(12.)).text_color(t.accent_2).child(w.clone())))
                .into_any_element(),
        )
    }

    /// `Segmented`: « Cette fenêtre / Nouvelle fenêtre ».
    fn segmented(&self, cx: &mut Context<Self>) -> Div {
        let option = |id: &'static str, label: &'static str, value: bool, cx: &mut Context<Self>| {
            crate::ui::segment(id, label, self.new_window == value, cx).on_click(cx.listener(move |this, _, _, cx| {
                this.new_window = value;
                cx.notify();
            }))
        };
        crate::ui::segmented(cx).child(option("this-window", tr!("home.this_window"), false, cx)).child(option("new-window", tr!("home.new_window"), true, cx))
    }
}

impl Render for Home {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let muted = theme.muted_foreground;
        // `max-[900px]:`: the two columns one above the other.
        let narrow = window.viewport_size().width < px(900.);
        let left = v_flex()
            .flex_shrink_0()
            .border_color(theme.border)
            .map(|s| if narrow { s.w_full().gap_4().border_b_1().p_6() } else { s.w(px(420.)).gap_7().border_r_1().px_9().py_10() })
            .child(
                v_flex()
                    .gap(px(14.))
                    .when(!narrow, |s| s.child(div().m(px(-6.)).child(mark(px(64.), theme.foreground, theme.primary))))
                    .child(
                        h_flex()
                            .items_end()
                            .gap(px(10.))
                            .child(
                                div()
                                    .relative()
                                    .w(px(118.))
                                    .h(px(38.))
                                    .child(svg().path("brand/wordmark-text.svg").size_full().absolute().text_color(theme.foreground))
                                    .child(svg().path("brand/wordmark-drop.svg").size_full().absolute().text_color(theme.primary)),
                            )
                            .child(div().mb(px(5.)).text_size(px(12.)).line_height(px(16.)).text_color(muted).child(tr!("home.version", version = env!("CARGO_PKG_VERSION")))),
                    )
                    .when(!narrow, |s| s.child(div().text_size(px(14.)).line_height(px(20.)).text_color(muted).child(tr!("home.code_distilled")))),
            )
            .child(
                v_flex()
                    .gap_1()
                    .child(Self::action("open-folder", IconName::FolderOpen, true, tr!("home.open_a_folder").into(), Some("O"), cx).on_click(cx.listener(|this, _, window, cx| this.open_folder(window, cx))))
                    .child(Self::action("clone", IconName::GitBranch, false, tr!("home.clone_a_repository").into(), None, cx).on_click(cx.listener(|this, _, window, cx| {
                        let home = cx.entity().downgrade();
                        crate::home_dialogs::CloneDialog::open(this.shell.clone(), move |path, window, cx| drop(home.update(cx, |h, cx| h.open(path, window, cx))), window, cx)
                    })))
                    .child(Self::action("ssh", IconName::Server, false, tr!("home.connect_over_ssh").into(), None, cx).on_click(cx.listener(|this, _, window, cx| {
                        let home = cx.entity().downgrade();
                        crate::home_dialogs::SshDialog::open(this.shell.clone(), move |uri, window, cx| drop(home.update(cx, |h, cx| h.open(PathBuf::from(uri), window, cx))), window, cx)
                    })))
                    .child(Self::action("settings", IconName::Settings, false, tr!("home.settings").into(), Some(","), cx).on_click(cx.listener(|this, _, window, cx| crate::settings::HomeSettings::open(this.shell.clone(), window, cx)))),
            )
            .when(!narrow, |s| s.child(div().flex_1()))
            .child(
                h_flex().items_center().gap_2().whitespace_nowrap().text_size(px(12.)).text_color(muted).child(div().flex_1()).child(
                    div()
                        .id("by")
                        .rounded(px(6.))
                        .px_1()
                        .hover(|s| s.text_color(theme.foreground).underline())
                        .on_click(|_, _, cx| cx.open_url("https://github.com/seoloon"))
                        .child("by Seoloon"),
                ),
            );

        let text = self.filter.read(cx).value().trim().to_lowercase();
        let shown: Vec<RecentProject> = if text.is_empty() {
            self.recent.clone()
        } else {
            self.recent.iter().filter(|r| [r.name.as_str(), r.path.as_str(), r.folder.as_deref().unwrap_or("")].iter().any(|s| s.to_lowercase().contains(&text))).cloned().collect()
        };
        let mut list: Vec<AnyElement> = Vec::new();
        if shown.is_empty() {
            let msg = if self.recent.is_empty() { tr!("home.no_recent_project_open_a") } else { tr!("home.no_matching_project") };
            list.push(div().p_3().text_size(px(13.)).text_color(muted).child(msg).into_any_element());
        }
        // Folders first, then the loose projects. A filter opens every folder.
        let folders = self.folders();
        for folder in folders.iter().map(Some).chain([None]) {
            let inside: Vec<&RecentProject> = shown.iter().filter(|r| r.folder.as_ref() == folder).collect();
            if inside.is_empty() {
                continue;
            }
            let open = folder.is_none_or(|f| !text.is_empty() || !self.closed.contains(f));
            if let Some(f) = folder {
                list.push(self.folder_row(f, inside.len(), open, cx));
            }
            if open {
                for r in inside {
                    list.push(self.row(r, cx));
                }
            }
        }
        let selected_name = self.selected.as_ref().and_then(|s| self.recent.iter().find(|r| &r.path == s)).map(|r| r.name.clone());
        let has_selection = self.selected.is_some();
        let right = v_flex()
            .flex_1()
            .min_w_0()
            .when(narrow, |s| s.min_h(px(440.)).flex_shrink_0())
            .gap_4()
            .p_7()
            .child(
                h_flex()
                    .items_center()
                    .gap(px(10.))
                    .child(div().flex_1().text_size(px(11.)).font_weight(FontWeight::MEDIUM).text_color(muted).child(tr!("home.recent_projects").to_uppercase()))
                    .child(
                        h_flex()
                            .h(px(30.))
                            .w(px(220.))
                            .min_w_0()
                            .flex_shrink(1.)
                            .items_center()
                            .gap_2()
                            .rounded(px(8.))
                            .border_1()
                            .border_color(if self.filter.read(cx).focus_handle(cx).is_focused(window) { theme.primary } else { theme.border })
                            .bg(t.surface_raised)
                            .px(px(10.))
                            .text_size(px(12.))
                            .text_color(muted)
                            .child(icon(IconName::Search, 14.).flex_shrink_0())
                            .child(div().flex_1().min_w_0().text_color(theme.foreground).child(Input::new(&self.filter).appearance(false).px_0().h(px(28.)).text_size(px(12.)))),
                    ),
            )
            .child(
                v_flex()
                    .id("recent")
                    .key_context("AbHomeList")
                    .track_focus(&self.list_focus)
                    .on_action(cx.listener(|this, _: &Forget, _, cx| {
                        if let Some(p) = this.selected.clone() {
                            this.forget(&p, cx);
                        }
                    }))
                    .flex_1()
                    .min_h_0()
                    .gap(px(2.))
                    .overflow_y_scroll()
                    .children(list),
            )
            .children(selected_name.and_then(|n| self.card(&n, cx)))
            .child(
                h_flex()
                    .items_center()
                    .gap_3()
                    .child(div().flex_1())
                    .child(self.segmented(cx))
                    .child(
                        button("open-project", tr!("home.open_project"), Variant::Primary, true, cx)
                            .when(!has_selection, |b| b.opacity(0.5))
                            .when(has_selection, |b| {
                                b.on_click(cx.listener(|this, _, window, cx| {
                                    if let Some(p) = this.selected.clone() {
                                        this.open(PathBuf::from(p), window, cx);
                                    }
                                }))
                            }),
                    ),
            );

        div()
            .id("home")
            .key_context("AbHome")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &OpenFolder, window, cx| this.open_folder(window, cx)))
            .on_action(cx.listener(|this, _: &NewWindow, _, cx| windows::open_home(this.shell.clone(), cx)))
            .on_action(cx.listener(|this, _: &Settings, window, cx| crate::settings::HomeSettings::open(this.shell.clone(), window, cx)))
            .on_action(|_: &crate::help::ShowHelp, window, cx| crate::help::open(window, cx))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .line_height(relative(1.5))
            .text_size(px(14.))
            .text_color(theme.foreground)
            .bg(theme.title_bar)
            .child(self.dots.clone())
            // Window controls float over the page: the card stays centred in the window.
            .child(
                h_flex()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(50.))
                    .items_center()
                    .px_3()
                    .pt(px(10.))
                    .map(Workbench::drags_window)
                    .child(div().flex_1())
                    .child(Workbench::window_controls(window, cx)),
            )
            .child(
                div().flex().flex_1().min_h_0().items_center().justify_center().map(|s| if narrow { s.px_4().pb_4().pt(px(56.)) } else { s.p_10() }).child(
                    div()
                        .id("home-card")
                        .flex()
                        .occlude()
                        .w_full()
                        .max_w(px(1040.))
                        .max_h_full()
                        // One above the other in a short window, the projects are below: the card scrolls (Tauri cuts them).
                        .map(|s| if narrow { s.h_full().flex_col().overflow_y_scroll() } else { s.min_h(px(600.).min(window.viewport_size().height - px(80.))).overflow_hidden() })
                        .rounded(px(14.))
                        .border_1()
                        .border_color(theme.border)
                        .bg(theme.background)
                        .shadow(t.shadow_float())
                        .child(left)
                        .child(right),
                ),
            )
            .children(menu::overlay(window, cx))
            .children(crate::ui::modal::overlay(window, cx))
            .children(dialog::overlay(window, cx))
    }
}

/// cscl-ui `Backdrop variant="dots"`: a dot every 24 px (the text colour at 15 %), and the same dots at 40 % under a
/// 460 px light spot that travels to a random place every few seconds (`WanderingDots`).
pub struct Dots {
    from: (f32, f32),
    to: (f32, f32),
    start: Instant,
    duration: Duration,
    /// When the next trip starts (a pause of up to 1.5 s after each).
    next: Instant,
    seed: u64,
}

impl Dots {
    fn new() -> Self {
        let now = Instant::now();
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64) | 1;
        let mut d = Self { from: (0.15, 0.25), to: (0.15, 0.25), start: now, duration: Duration::ZERO, next: now, seed };
        d.trip(now);
        d
    }

    fn random(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        (self.seed % 10_000) as f32 / 10_000.
    }

    /// The next trip: a random place, 3.5 to 7.5 s away, then a pause.
    fn trip(&mut self, now: Instant) {
        self.from = self.to;
        self.to = ((self.random() * 100.).round() / 100., (self.random() * 100.).round() / 100.);
        self.start = now;
        self.duration = Duration::from_secs_f32(3.5 + self.random() * 4.);
        self.next = now + self.duration + Duration::from_secs_f32(self.random() * 1.5);
    }

    /// Where the spot is (fractions of the free room, as `mask-position`): `cubic-bezier(0.65, 0, 0.35, 1)`.
    fn spot(&self, now: Instant) -> (f32, f32) {
        let x = ((now - self.start).as_secs_f32() / self.duration.as_secs_f32().max(0.001)).min(1.);
        let e = bezier(0.65, 0.35, x);
        (self.from.0 + (self.to.0 - self.from.0) * e, self.from.1 + (self.to.1 - self.from.1) * e)
    }
}

/// The y of the CSS `cubic-bezier(x1, 0, x2, 1)` at `x`.
fn bezier(x1: f32, x2: f32, x: f32) -> f32 {
    let curve = |t: f32, a: f32, b: f32| 3. * a * t * (1. - t).powi(2) + 3. * b * t * t * (1. - t) + t.powi(3);
    let (mut lo, mut hi) = (0f32, 1f32);
    for _ in 0..24 {
        let mid = (lo + hi) / 2.;
        if curve(mid, x1, x2) < x { lo = mid } else { hi = mid }
    }
    curve((lo + hi) / 2., 0., 1.)
}

impl Render for Dots {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        if now >= self.next {
            self.trip(now);
        }
        let spot = self.spot(now);
        // Moving: every frame; pausing: once the next trip starts.
        if now < self.start + self.duration {
            window.request_animation_frame();
        } else {
            let wait = self.next - now;
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                this.update(cx, |_, cx| cx.notify()).ok();
            })
            .detach();
        }
        let color = cx.theme().foreground;
        canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                const STEP: f32 = 24.;
                const SPOT: f32 = 460.;
                // `radial-gradient(circle at center, #000 0, transparent 70%)` in a 460 px square: to 70 % of the corner.
                let reach = SPOT / 2. * std::f32::consts::SQRT_2 * 0.7;
                let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                let center = (w / 2., h / 2.);
                let light = ((w - SPOT) * spot.0 + SPOT / 2., (h - SPOT) * spot.1 + SPOT / 2.);
                let first = |c: f32| c - (c / STEP).floor() * STEP;
                let mut y = first(center.1);
                while y < h {
                    let mut x = first(center.0);
                    while x < w {
                        let d = ((x - light.0).powi(2) + (y - light.1).powi(2)).sqrt();
                        let lit = 0.40 * (1. - d / reach).max(0.);
                        let alpha = 0.15 + lit * (1. - 0.15);
                        let at = bounds.origin + point(px(x - 1.3), px(y - 1.3));
                        window.paint_quad(fill(Bounds::new(at, size(px(2.6), px(2.6))), color.opacity(alpha)).corner_radii(px(1.3)));
                        x += STEP;
                    }
                    y += STEP;
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn initials_take_two_words_or_two_letters() {
        assert_eq!(super::initials("AbsintheIDE"), "AB");
        assert_eq!(super::initials("my-app"), "MA");
        assert_eq!(super::initials("core"), "CO");
    }

    #[test]
    fn the_easing_keeps_its_ends() {
        assert!(super::bezier(0.65, 0.35, 0.).abs() < 1e-3);
        assert!((super::bezier(0.65, 0.35, 1.) - 1.).abs() < 1e-3);
        assert!((super::bezier(0.65, 0.35, 0.5) - 0.5).abs() < 1e-2);
    }
}
