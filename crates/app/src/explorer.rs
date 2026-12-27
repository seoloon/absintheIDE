//! The project's file tree (« Explorer »): folders load when opened, a click on a file asks the workbench to open it.
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;

use absinthe_core::fs::DirEntry;
use absinthe_git::status::{Change, Status};
use absinthe_core::project::sort_entries;
use gpui_kit::component::dock::{BasePanel, Panel, PanelEvent};
use absinthe_project::detect::ProjectProfile;
use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Icon};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::shell::Project;
use crate::style;
use crate::ui::dialog;
use crate::ui::menu::Entry;
use crate::ui::{button, Tipped as _, Variant};

/// The project's detected profile, once known: shared by a window's explorer and title row.
pub type Profile = Entity<Option<ProjectProfile>>;

/// Shows the editor of a file, the cursor at (line, column) when given.
pub type OpenFile = Rc<dyn Fn(PathBuf, Option<(u32, u32)>, &mut Window, &mut App)>;

pub struct Explorer {
    /// Shown in its group (the activity bar's pressed button).
    pub shown: bool,
    project: Project,
    open_file: OpenFile,
    entries: HashMap<PathBuf, Vec<DirEntry>>,
    open: HashSet<PathBuf>,
    selected: Option<PathBuf>,
    /// `revealFile`: scrolled to once its row is drawn (its folders may still be reading).
    reveal: Option<PathBuf>,
    scroll: ScrollHandle,
    /// « Projet détecté » unfolded: its detail under the chips.
    details: bool,
    profile: Profile,
    /// The row being renamed, and its field (`InlineRenameInput`).
    renaming: Option<(PathBuf, Entity<InputState>)>,
    /// Each changed file's Git change, and what Git ignores, by absolute path.
    git: GitMarks,
    /// Errors of each file, and of everything in each folder (`errorCounts`).
    errors: HashMap<PathBuf, usize>,
    focus: FocusHandle,
    _profile: Subscription,
    _diagnostics: Task<()>,
    _rename: Option<Subscription>,
}

#[derive(Clone, Copy, PartialEq)]
enum Mark {
    /// Added or untracked: the accent.
    Added,
    /// Deleted or conflicted: danger.
    Gone,
    /// Any other change: the second accent.
    Changed,
}

#[derive(Default)]
struct GitMarks {
    changes: HashMap<PathBuf, Mark>,
    /// The work tree, and its ignored paths (`/`-separated, a folder ending with `/`).
    root: PathBuf,
    ignored: HashSet<String>,
}

impl GitMarks {
    fn of(status: &Status, root: PathBuf) -> Self {
        let changes = status
            .entries
            .iter()
            .map(|e| {
                let change = if e.worktree != Change::None { e.worktree } else { e.index };
                let mark = if e.conflict.is_some() || change == Change::Deleted {
                    Mark::Gone
                } else if matches!(change, Change::Added | Change::Untracked) {
                    Mark::Added
                } else {
                    Mark::Changed
                };
                (root.join(e.path.replace('/', std::path::MAIN_SEPARATOR_STR)), mark)
            })
            .collect();
        Self { changes, ignored: status.ignored.iter().cloned().collect(), root }
    }

    /// `ignoredBy`: the path, or a folder holding it, is ignored.
    fn ignored(&self, path: &Path) -> bool {
        let Ok(rel) = path.strip_prefix(&self.root) else { return false };
        let rel = rel.to_string_lossy().replace('\\', "/");
        if self.ignored.is_empty() || rel.is_empty() {
            return false;
        }
        self.ignored.contains(&rel) || self.ignored.contains(&format!("{rel}/")) || rel.match_indices('/').any(|(i, _)| self.ignored.contains(&rel[..=i]))
    }
}

/// A name typed for a new or renamed entry: one or more plain names, never `..` nor an absolute path.
fn plain(name: &str) -> bool {
    !name.is_empty() && Path::new(name).components().all(|c| matches!(c, Component::Normal(_)))
}

impl EventEmitter<PanelEvent> for Explorer {}

impl Explorer {
    pub fn new(project: Project, open_file: OpenFile, profile: Profile, cx: &mut Context<Self>) -> Self {
        let watching = cx.observe(&profile, |_, _, cx| cx.notify());
        let open = HashSet::from([project.root.clone()]);
        let mut changed = project.diagnostics_changed();
        let counting = cx.spawn(async move |this, cx| {
            use futures::StreamExt as _;
            while changed.next().await.is_some() {
                if this.update(cx, |this, cx| this.count(cx)).is_err() {
                    break;
                }
            }
        });
        let mut this = Self {
            project,
            open_file,
            entries: HashMap::new(),
            open,
            selected: None,
            reveal: None,
            scroll: ScrollHandle::new(), details: false,
            profile,
            renaming: None,
            git: GitMarks::default(),
            errors: HashMap::new(),
            focus: cx.focus_handle(),
            _profile: watching,
            _diagnostics: counting,
            _rename: None,
            shown: false,
        };
        let root = this.project.root.clone();
        this.load(root, cx);
        this.count(cx);
        // The workbench gives the next states; the first is read here (the explorer may open after the window's read).
        this.read_git(cx);
        this
    }

    /// Reads Git's state: at the start, and after the tree's own changes (create, rename, trash).
    fn read_git(&mut self, cx: &mut Context<Self>) {
        let reading = self.project.git_status();
        cx.spawn(async move |this, cx| {
            let Some((status, _, root)) = reading.await else { return };
            this.update(cx, |this, cx| this.set_git(Some((status, root)), cx)).ok();
        })
        .detach();
    }

    /// The repository's state changed (`useGit`).
    pub fn set_git(&mut self, git: Option<(Status, PathBuf)>, cx: &mut Context<Self>) {
        self.git = git.map(|(s, root)| GitMarks::of(&s, root)).unwrap_or_default();
        cx.notify();
    }

    /// `errorCounts`: each file's errors, added to every folder up to the root.
    fn count(&mut self, cx: &mut Context<Self>) {
        let mut errors: HashMap<PathBuf, usize> = HashMap::new();
        for p in self.project.problems().into_iter().filter(|p| p.severity == 1) {
            for dir in p.path.ancestors().take_while(|d| d.starts_with(&self.project.root)) {
                *errors.entry(dir.to_path_buf()).or_default() += 1;
            }
        }
        if errors != self.errors {
            self.errors = errors;
            cx.notify();
        }
    }

    /// As its folder's listing says (a remote project's paths are not on this disk).
    fn is_dir(&self, p: &Path) -> bool {
        let name = p.file_name().map(|n| n.to_string_lossy());
        p.parent().and_then(|d| self.entries.get(d)).is_some_and(|list| list.iter().any(|e| e.is_dir && name.as_deref() == Some(e.name.as_str())))
    }

    /// `createTarget`: the selected folder, the selected file's folder, else the root.
    fn target(&self) -> PathBuf {
        match &self.selected {
            Some(p) if self.is_dir(p) => p.clone(),
            Some(p) => p.parent().map_or_else(|| self.project.root.clone(), Path::to_path_buf),
            None => self.project.root.clone(),
        }
    }

    /// « Nouveau fichier » / « Nouveau dossier » in `dir`: its name asked, then made, the folder opened (and the file).
    fn create_in(&mut self, dir: PathBuf, folder: bool, window: &mut Window, cx: &mut Context<Self>) {
        use absinthe_i18n::tr;
        let asked = dialog::prompt(
            dialog::Prompt {
                title: if folder { tr!("fileTree.new_folder") } else { tr!("fileTree.new_file") }.into(),
                label: Some(tr!("fileTree.name").into()),
                confirm_label: tr!("fileTree.create").into(),
                ..Default::default()
            },
            window,
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Some(name)) = asked.await else { return };
            let target = dir.join(&name);
            let made = this.update(cx, |this, _| plain(&name).then(|| this.project.create(&target, folder))).ok().flatten();
            let done = match made {
                Some(making) => making.await.map(|r| r.map_err(|e| format!("{} : {e}", target.display()))),
                None => Some(Err(absinthe_i18n::tr!("rs.app.projects.name_refused", name = name.clone()))),
            };
            let made = matches!(done, Some(Ok(())));
            this.update_in(cx, |this, window, cx| {
                if let Some(Err(e)) = done {
                    dialog::fail(e, window, cx);
                }
                this.open.insert(dir.clone());
                this.load(dir.clone(), cx);
                this.read_git(cx);
                if !folder && (made || target.is_file()) {
                    (this.open_file.clone())(target.clone(), None, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// « Mettre à la corbeille », after a confirmation.
    fn trash(&mut self, gone: PathBuf, is_dir: bool, window: &mut Window, cx: &mut Context<Self>) {
        use absinthe_i18n::tr;
        let name = gone.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let asked = dialog::confirm(
            dialog::Confirm {
                title: tr!("fileTree.move_to_the_trash", value = name),
                body: is_dir.then(|| tr!("fileTree.the_folder_and_everything_in").to_string()),
                confirm_label: tr!("fileTree.move_to_trash").to_string(),
                ..Default::default()
            },
            window,
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if asked.await != Ok(dialog::Answer::Yes) {
                return;
            }
            let Some(trashing) = this.update(cx, |t, _| t.project.trash(&gone)).ok() else { return };
            let done = trashing.await;
            this.update_in(cx, |t, window, cx| {
                if let Some(Err(e)) = done {
                    dialog::fail(format!("{} : {e}", gone.display()), window, cx);
                }
                if let Some(parent) = gone.parent() {
                    t.load(parent.to_path_buf(), cx);
                }
                t.read_git(cx);
            })
            .ok();
        })
        .detach();
    }

    /// The rows in display order, the root first: (path, is a folder).
    fn visible(&self) -> Vec<(PathBuf, bool)> {
        let root = self.project.root.clone();
        let mut out = vec![(root.clone(), true)];
        if self.open.contains(&root) {
            out.extend(self.rows().into_iter().map(|(p, e, _)| (p, e.is_dir)));
        }
        out
    }

    /// The tree's keys, on the selected row (the root when none is shown).
    fn key(&mut self, key: Key, window: &mut Window, cx: &mut Context<Self>) {
        if self.renaming.is_some() {
            return;
        }
        let rows = self.visible();
        let i = self.selected.as_ref().and_then(|s| rows.iter().position(|(p, _)| p == s)).unwrap_or(0);
        let (path, is_dir) = rows[i].clone();
        let root = self.project.root.clone();
        let open = is_dir && self.open.contains(&path);
        let go = |this: &mut Self, to: Option<&(PathBuf, bool)>| {
            if let Some((p, _)) = to {
                this.selected = Some(p.clone());
            }
        };
        match key {
            Key::Down => go(self, rows.get(i + 1)),
            Key::Up => go(self, i.checked_sub(1).and_then(|j| rows.get(j))),
            Key::First => go(self, rows.first()),
            Key::Last => go(self, rows.last()),
            Key::Right if is_dir && !open => self.toggle(path, cx),
            Key::Right if open => go(self, rows.get(i + 1)),
            Key::Left if open => self.toggle(path, cx),
            Key::Left if path != root => self.selected = path.parent().map(Path::to_path_buf),
            Key::Enter if is_dir => self.toggle(path, cx),
            Key::Enter => (self.open_file.clone())(path, None, window, cx),
            Key::Rename if path != root => self.start_rename(path, window, cx),
            Key::Trash if path != root => self.trash(path, is_dir, window, cx),
            _ => {}
        }
        cx.notify();
    }

    /// « Renommer »: the row's name becomes a field, its text selected; Enter renames, Escape or leaving cancels.
    fn start_rename(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let input = cx.new(|cx| InputState::new(window, cx).default_value(name));
        // After the menu that asked for it has closed (it gives the focus back as it goes).
        let field = input.clone();
        window.defer(cx, move |window, cx| {
            field.update(cx, |i, cx| {
                i.focus(window, cx);
                i.select_all(window, cx);
            })
        });
        self._rename = Some(cx.subscribe_in(&input, window, |this, input, e: &InputEvent, window, cx| match e {
            InputEvent::PressEnter { .. } => {
                let next = input.read(cx).value().trim().to_string();
                this.finish_rename(Some(next), window, cx);
            }
            InputEvent::Blur => this.finish_rename(None, window, cx),
            _ => {}
        }));
        self.renaming = Some((path, input));
        cx.notify();
    }

    fn finish_rename(&mut self, next: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let Some((path, _)) = self.renaming.take() else { return };
        self._rename = None;
        window.focus(&self.focus, cx);
        cx.notify();
        let (Some(next), Some(parent)) = (next, path.parent().map(Path::to_path_buf)) else { return };
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if next.is_empty() || next == name {
            return;
        }
        if !plain(&next) || next.contains(['/', '\\']) {
            dialog::fail(absinthe_i18n::tr!("rs.app.projects.name_refused", name = next), window, cx);
            return;
        }
        let to = parent.join(&next);
        let renaming = self.project.rename(&path, &to);
        cx.spawn_in(window, async move |this, cx| {
            let done = renaming.await;
            this.update_in(cx, |this, window, cx| {
                if let Some(Err(e)) = done {
                    dialog::fail(e, window, cx);
                } else {
                    this.selected = Some(to.clone());
                }
                this.load(parent.clone(), cx);
                this.read_git(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Changes made outside (the watcher): the folders already read that hold a changed path are read again; the open
    /// ones stay open.
    pub fn files_changed(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        let dirs: HashSet<PathBuf> = paths.iter().filter_map(|p| p.parent()).filter(|d| self.entries.contains_key(*d)).map(Path::to_path_buf).collect();
        for dir in dirs {
            self.load(dir, cx);
        }
    }

    fn load(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        let read = self.project.read_dir(&dir);
        cx.spawn(async move |this, cx| {
            if let Some(Ok(mut list)) = read.await {
                // Git's own folder (a file in a worktree): not part of the project.
                list.retain(|e| e.name != ".git");
                sort_entries(&mut list);
                this.update(cx, |this, cx| {
                    this.entries.insert(dir, list);
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    /// `revealFile`: its folders opened, the file selected and scrolled to.
    pub fn reveal(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let root = self.project.root.clone();
        if !path.starts_with(&root) {
            return;
        }
        for dir in path.ancestors().skip(1).take_while(|d| d.starts_with(&root)) {
            if self.open.insert(dir.to_path_buf()) && !self.entries.contains_key(dir) {
                self.load(dir.to_path_buf(), cx);
            }
        }
        self.selected = Some(path.clone());
        self.reveal = Some(path);
        cx.notify();
    }

    fn toggle(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        if !self.open.remove(&dir) {
            self.open.insert(dir.clone());
            if !self.entries.contains_key(&dir) {
                self.load(dir, cx);
            }
        }
        cx.notify();
    }

    /// The visible rows, depth first: (path, entry, depth).
    fn rows(&self) -> Vec<(PathBuf, DirEntry, usize)> {
        fn walk(this: &Explorer, dir: &PathBuf, depth: usize, out: &mut Vec<(PathBuf, DirEntry, usize)>) {
            for e in this.entries.get(dir).into_iter().flatten() {
                let path = dir.join(&e.name);
                out.push((path.clone(), e.clone(), depth));
                if e.is_dir && this.open.contains(&path) {
                    walk(this, &path, depth + 1, out);
                }
            }
        }
        let mut out = Vec::new();
        walk(self, &self.project.root, 0, &mut out);
        out
    }
}

actions!(explorer, [Down, Up, First, Last, Expand, Collapse, Activate, Rename, Trash]);

#[derive(Clone, Copy)]
enum Key {
    Down,
    Up,
    First,
    Last,
    Right,
    Left,
    Enter,
    Rename,
    Trash,
}

pub fn bind_keys(cx: &mut App) {
    let c = Some("AbExplorer");
    cx.bind_keys([
        KeyBinding::new("down", Down, c),
        KeyBinding::new("up", Up, c),
        KeyBinding::new("home", First, c),
        KeyBinding::new("end", Last, c),
        KeyBinding::new("right", Expand, c),
        KeyBinding::new("left", Collapse, c),
        KeyBinding::new("enter", Activate, c),
        KeyBinding::new("f2", Rename, c),
        KeyBinding::new("delete", Trash, c),
    ]);
}

impl Focusable for Explorer {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Explorer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let root = self.project.root.clone();
        let mut rows = vec![(root.clone(), DirEntry { name: self.project.name.clone(), is_dir: true, is_symlink: false }, 0, true)];
        if self.open.contains(&root) {
            rows.extend(self.rows().into_iter().map(|(p, e, d)| (p, e, d + 1, false)));
        }
        if let Some(i) = self.reveal.as_ref().and_then(|r| rows.iter().position(|(p, ..)| p == r)) {
            self.scroll.scroll_to_item(i);
            self.reveal = None;
        }
        let rows = rows.into_iter().enumerate().map(|(i, (path, entry, depth, bold))| {
            let open = entry.is_dir && self.open.contains(&path);
            let selected = self.selected.as_ref() == Some(&path);
            let lead = if entry.is_dir {
                Icon::new(if open { IconName::ChevronDown } else { IconName::ChevronRight }).size(px(14.)).text_color(theme.muted_foreground).into_any_element()
            } else {
                div().w(px(14.)).flex_shrink_0().into_any_element()
            };
            let kind = if bold {
                None
            } else if entry.is_dir {
                Some(Icon::new(IconName::Folder).size(px(14.)).text_color(theme.muted_foreground).into_any_element())
            } else {
                Some(match style::file_type(&entry.name, &t, theme.muted_foreground, theme.primary) {
                    Some((label, color)) => style::badge(label, color, 14.).into_any_element(),
                    None => Icon::new(IconName::File).size(px(14.)).text_color(theme.muted_foreground).into_any_element(),
                })
            };
            // Errors of the file, or of everything in the folder; not on the project row.
            let n = if bold { 0 } else { self.errors.get(&path).copied().unwrap_or(0) };
            let ignored = !bold && self.git.ignored(&path);
            let color = if n > 0 && !entry.is_dir {
                Some(theme.danger)
            } else if ignored {
                Some(t.git_ignored)
            } else if entry.is_dir {
                None
            } else {
                self.git.changes.get(&path).map(|m| match m {
                    Mark::Added => theme.primary,
                    Mark::Gone => theme.danger,
                    Mark::Changed => t.accent_2,
                })
            };
            let name = match &self.renaming {
                Some((p, input)) if *p == path => h_flex()
                    .min_w_0()
                    .flex_1()
                    .rounded(px(4.))
                    .border_1()
                    .border_color(theme.primary)
                    .bg(theme.title_bar)
                    .px_2()
                    .text_size(px(14.))
                    .child(Input::new(input).appearance(false).px_0().py_0().h(px(22.)))
                    .into_any_element(),
                _ => div().min_w_0().truncate().when(bold, |s| s.font_weight(FontWeight::SEMIBOLD)).when_some(color, |s, c| s.text_color(c)).child(entry.name.clone()).into_any_element(),
            };
            let row = h_flex()
                .id(("row", i))
                .flex_shrink_0()
                .h(px(26.))
                .pl(px(8. + 14. * depth as f32))
                .pr(px(10.))
                .gap(px(6.))
                .items_center()
                .rounded(px(6.))
                .text_size(px(12.5))
                .when(entry.name.starts_with('.'), |s| s.text_color(theme.muted_foreground))
                .map(|s| if selected { s.bg(t.accent_muted) } else { s.hover(|s| s.bg(theme.list_hover)) })
                .child(lead)
                .children(kind)
                .child(name)
                .when(n > 0, |s| s.child(div().ml_auto().flex_shrink_0().pl(px(6.)).text_size(px(11.)).text_color(theme.danger).when(!entry.is_dir, |s| s.font_family("JetBrains Mono")).child(n.to_string())))
                .on_mouse_down(MouseButton::Right, cx.listener({
                    let (path, is_dir) = (path.clone(), entry.is_dir);
                    move |this, e: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.selected = Some(path.clone());
                        cx.notify();
                        let items = this.row_menu(&path, is_dir, cx.weak_entity(), window, cx);
                        crate::ui::menu::show(items, e.position, false, window, cx);
                    }
                }))
                .on_click(cx.listener(move |this, _, window, cx| {
                    window.focus(&this.focus, cx);
                    this.selected = Some(path.clone());
                    if entry.is_dir {
                        this.toggle(path.clone(), cx);
                    } else {
                        cx.notify();
                        (this.open_file.clone())(path.clone(), None, window, cx);
                    }
                }));
            if ignored { row.tip(crate::ui::Side::Bottom, absinthe_i18n::tr!("fileTree.ignored_by_git"), None::<&str>).into_any_element() } else { row.into_any_element() }
        });
        let tool = |id: &'static str, icon: IconName, label: &str| {
            let label: SharedString = label.to_string().into();
            div()
                .id(id)
                .size_4()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .text_color(theme.muted_foreground)
                .hover(|s| s.text_color(theme.foreground))
                .tip(crate::ui::Side::Top, label.clone(), None::<&str>)
                .child(Icon::new(icon).size_4())
        };
        let heading = |text: &str| div().text_size(px(11.)).font_weight(FontWeight::MEDIUM).text_color(theme.muted_foreground).child(text.to_uppercase());
        let chips = chips(self.profile.read(cx).as_ref(), &t, &theme);
        v_flex()
            .size_full()
            .bg(theme.background)
            .key_context("AbExplorer")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &Down, window, cx| this.key(Key::Down, window, cx)))
            .on_action(cx.listener(|this, _: &Up, window, cx| this.key(Key::Up, window, cx)))
            .on_action(cx.listener(|this, _: &First, window, cx| this.key(Key::First, window, cx)))
            .on_action(cx.listener(|this, _: &Last, window, cx| this.key(Key::Last, window, cx)))
            .on_action(cx.listener(|this, _: &Expand, window, cx| this.key(Key::Right, window, cx)))
            .on_action(cx.listener(|this, _: &Collapse, window, cx| this.key(Key::Left, window, cx)))
            .on_action(cx.listener(|this, _: &Activate, window, cx| this.key(Key::Enter, window, cx)))
            .on_action(cx.listener(|this, _: &Rename, window, cx| this.key(Key::Rename, window, cx)))
            .on_action(cx.listener(|this, _: &Trash, window, cx| this.key(Key::Trash, window, cx)))
            .child(
                gpui_kit::component::dock::header_drag(h_flex()
                    .id("explorer-heading")
                    .h_9()
                    .flex_shrink_0()
                    .items_center()
                    .gap_2()
                    .pl(px(14.))
                    .pr(px(10.))
                    .child(div().flex_1().min_w_0().truncate().child(heading(absinthe_i18n::tr!("fileTree.explorer"))))
                    .child(tool("new-file", IconName::FilePlus, absinthe_i18n::tr!("fileTree.new_file")).on_click(cx.listener(|this, _, window, cx| this.create_in(this.target(), false, window, cx))))
                    .child(tool("new-folder", IconName::FolderPlus, absinthe_i18n::tr!("fileTree.new_folder")).on_click(cx.listener(|this, _, window, cx| this.create_in(this.target(), true, window, cx))))
                    .child(tool("collapse-all", IconName::ChevronsDownUp, absinthe_i18n::tr!("fileTree.collapse_all")).on_click(cx.listener(|this, _, _, cx| {
                        this.open.retain(|p| *p == this.project.root);
                        cx.notify();
                    }))),
                cx.entity_id(),
                cx),
            )
            .child(v_flex().id("explorer").flex_1().min_h_0().px_2().pb_2().overflow_y_scroll().track_scroll(&self.scroll).children(rows))
            .when(!chips.is_empty(), |s| s.child(self.detected(chips, cx)))
    }
}

impl Explorer {
    /// « Projet détecté » (`DetectedProject`): the chips, and how many things to check; a click on them unfolds the detail:
    /// technologies, package managers, Compose services, scripts (a click runs one), recommended tools (« Installer… »)
    /// and warnings.
    // shortcut: the old interface's right-click menus (copy, open the manifest, save as a configuration) are not here; the
    // scripts also run from the title bar's run menu.
    fn detected(&self, chips: Vec<(String, Hsla)>, cx: &mut Context<Self>) -> impl IntoElement {
        use absinthe_i18n::tr;
        let (theme, t) = (cx.theme().clone(), style::tokens(cx));
        let profile = self.profile.read(cx).clone();
        let issues = profile.as_ref().map_or(0, |p| p.recommended_tools.iter().filter(|t| !t.present).count() + p.warnings.len());
        let heading = |text: &str| div().text_size(px(11.)).font_weight(FontWeight::MEDIUM).text_color(theme.muted_foreground).child(text.to_uppercase());
        let muted = |text: String| div().min_w_0().truncate().font_family("JetBrains Mono").text_size(px(11.5)).text_color(theme.muted_foreground).child(text);
        let section = |title: &str, rows: Vec<AnyElement>| v_flex().gap_1().child(heading(title)).children(rows);
        let hover = theme.list_hover;
        let details = profile.filter(|_| self.details).map(|p| {
            let summary = p.technologies.iter().map(|t| t.version.as_ref().map_or_else(|| t.label.clone(), |v| format!("{} {v}", t.label))).collect::<Vec<_>>().join(" · ");
            let managers = p.package_managers.iter().map(|m| {
                let at = if m.dir.is_empty() { tr!("detectedProject.root").to_string() } else { m.dir.clone() };
                h_flex().gap_2().child(m.name.clone()).child(muted(m.lockfile.as_ref().map_or(at.clone(), |l| format!("{at} · {l}")))).into_any_element()
            });
            let services = p.services.iter().map(|s| h_flex().gap_2().child(s.name.clone()).child(muted(s.image.clone().unwrap_or_else(|| tr!("detectedProject.built_locally").into()))).into_any_element());
            let scripts = p.scripts.iter().map(|s| {
                let id = s.id.clone();
                h_flex()
                    .id(SharedString::from(format!("detected-script-{}", s.id)))
                    .gap_2()
                    .items_center()
                    .rounded(px(6.))
                    .px_1()
                    .mx(px(-4.))
                    .hover(move |r| r.bg(hover))
                    .tip(crate::ui::Side::Right, s.command.clone(), None::<&str>)
                    .child(Icon::new(IconName::Play).size(px(12.)).text_color(theme.primary))
                    .child(div().flex_1().min_w_0().truncate().child(s.label.clone()))
                    .when(!s.cwd.is_empty(), |r| r.child(muted(s.cwd.clone())))
                    .on_click(move |_, window, cx| {
                        let wb = crate::workbench::of_window(window, cx);
                        drop(wb.update(cx, |w, cx| w.run_task(Some(id.clone()), window, cx)));
                    })
                    .into_any_element()
            });
            let tools = p.recommended_tools.iter().map(|tool| {
                let state = if tool.present { tr!("detectedProject.present") } else { tr!("detectedProject.missing") };
                let mark = if tool.present { Icon::new(IconName::Check).text_color(theme.primary) } else { Icon::new(IconName::TriangleAlert).text_color(t.accent_2) };
                let install = tool.install.clone().filter(|_| !tool.present).map(|line| {
                    let (label, typed) = (tool.label.clone(), line.clone());
                    h_flex()
                        .gap_2()
                        .pl_6()
                        .items_center()
                        .child(muted(line).flex_1())
                        .child(button(SharedString::from(format!("detected-install-{}", tool.id)), tr!("detectedProject.install_3"), Variant::Secondary, true, cx).h_6().px_2().on_click(move |_, window, cx| {
                            let wb = crate::workbench::of_window(window, cx);
                            drop(wb.update(cx, |w, cx| w.install_tool(&label, typed.clone(), window, cx)));
                        }))
                });
                v_flex()
                    .gap_1()
                    .child(h_flex().gap_2().items_center().child(mark.size(px(14.))).child(div().flex_1().child(tool.label.clone())).child(div().text_size(px(11.5)).text_color(theme.muted_foreground).child(state)))
                    .children(install)
                    .into_any_element()
            });
            let warnings = p.warnings.iter().map(|w| h_flex().gap_2().items_start().text_color(t.accent_2).child(Icon::new(IconName::TriangleAlert).size(px(14.)).flex_shrink_0()).child(w.clone()).into_any_element());
            v_flex()
                .id("detected-details")
                .max_h(px(280.))
                .overflow_y_scroll()
                .gap_3()
                .pt_1()
                .text_size(px(12.5))
                .child(section(tr!("detectedProject.technologies"), vec![div().child(if summary.is_empty() { "—".to_string() } else { summary }).into_any_element()]))
                .when(!p.package_managers.is_empty(), |d| d.child(section(tr!("detectedProject.managers"), managers.collect())))
                .when(!p.services.is_empty(), |d| d.child(section(tr!("detectedProject.services"), services.collect())))
                .when(!p.scripts.is_empty(), |d| d.child(section(tr!("detectedProject.scripts"), scripts.collect())))
                .when(!p.recommended_tools.is_empty(), |d| d.child(section(tr!("detectedProject.recommended_tools"), tools.collect())))
                .when(!p.warnings.is_empty(), |d| d.child(section(tr!("detectedProject.warnings"), warnings.collect())))
        });
        v_flex()
            .flex_shrink_0()
            .gap_2()
            .border_t_1()
            .border_color(theme.border)
            .px_3()
            .pb_3()
            .pt(px(10.))
            .child(
                h_flex()
                    .items_center()
                    .child(div().flex_1().child(heading(tr!("detectedProject.detected_project"))))
                    .when(issues > 0, |h| {
                        h.child(h_flex().id("detected-issues").gap_1().items_center().text_size(px(11.)).text_color(t.accent_2).tip(crate::ui::Side::Top, absinthe_i18n::trn!("detectedProject.items_to_check_one", "detectedProject.items_to_check_other", issues), None::<&str>).child(Icon::new(IconName::TriangleAlert).size(px(12.))).child(issues.to_string()))
                    }),
            )
            .child(
                h_flex()
                    .id("detected-chips")
                    .flex_wrap()
                    .gap(px(6.))
                    .p_1()
                    .m(px(-4.))
                    .rounded(px(6.))
                    .hover(move |s| s.bg(hover))
                    .tip(crate::ui::Side::Top, tr!("detectedProject.detected_project_details"), None::<&str>)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.details = !this.details;
                        cx.notify();
                    }))
                    .children(chips.into_iter().map(|(label, color)| {
                        h_flex()
                            .h(px(22.))
                            .gap(px(5.))
                            .px_2()
                            .items_center()
                            .rounded(px(6.))
                            .border_1()
                            .border_color(theme.border)
                            .bg(t.surface_raised)
                            .text_size(px(11.))
                            .text_color(theme.muted_foreground)
                            .child(div().size(px(6.)).rounded_full().bg(color))
                            .child(label)
                    })),
            )
            .children(details)
    }

    /// The right click on a row: create, compare (a file), copy the path, show it in Windows' explorer,
    /// a terminal, rename and move to the trash.
    fn row_menu(&self, path: &std::path::Path, is_dir: bool, this: WeakEntity<Self>, window: &Window, cx: &App) -> Vec<Entry> {
        use absinthe_i18n::tr;
        let root = self.project.root.clone();
        let dir = if is_dir { path.to_path_buf() } else { path.parent().map_or_else(|| root.clone(), Path::to_path_buf) };
        let create = |folder: bool| {
            let (this, dir) = (this.clone(), dir.clone());
            move |window: &mut Window, cx: &mut App| drop(this.update(cx, |t, cx| t.create_in(dir.clone(), folder, window, cx)))
        };
        let mut items = vec![
            Entry::item(tr!("fileTree.new_file_2"), create(false)).icon(IconName::FilePlus),
            Entry::item(tr!("fileTree.new_folder_2"), create(true)).icon(IconName::FolderPlus),
        ];
        if !is_dir {
            items.push(Entry::Separator);
            items.push(crate::workbench::compare_menu(path.to_path_buf(), window, cx));
            items.push(crate::workbench::history_entry(path.to_path_buf(), window, cx));
        }
        items.push(Entry::Separator);
        let text = path.display().to_string();
        items.push(Entry::item(tr!("fileTree.copy_path"), move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(text.clone()))).icon(IconName::Copy));
        if path != root {
            let rel = path.strip_prefix(&root).unwrap_or(path).display().to_string();
            items.push(Entry::item(tr!("fileTree.copy_relative_path"), move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(rel.clone()))).icon(IconName::Copy));
        }
        let shown = path.to_path_buf();
        items.push(Entry::item(crate::editor::reveal_label(), move |_, cx| cx.reveal_path(&shown)).icon(IconName::FolderOpen));
        let wb = crate::workbench::of_window(window, cx);
        let here = dir.clone();
        items.push(Entry::item(tr!("fileTree.open_a_terminal_here"), move |window, cx| drop(wb.update(cx, |w, cx| w.terminal_in(&here, window, cx)))).icon(IconName::SquareTerminal));
        if path != root {
            items.push(Entry::Separator);
            let (renamed, by) = (path.to_path_buf(), this.clone());
            items.push(Entry::item(tr!("fileTree.rename"), move |window, cx| drop(by.update(cx, |t, cx| t.start_rename(renamed.clone(), window, cx)))).icon(IconName::Pencil));
            let gone = path.to_path_buf();
            items.push(
                Entry::item(tr!("fileTree.move_to_trash"), move |window, cx| drop(this.update(cx, |t, cx| t.trash(gone.clone(), is_dir, window, cx))))
                .svg("brand/trash-2.svg")
                .danger(),
            );
        }
        items.extend(crate::workbench::plugin_menu("explorer", path, is_dir, None, window, cx));
        items
    }
}

/// The chips of « Projet détecté »: each technology, then the root's package
/// managers other than Cargo.
fn chips(profile: Option<&ProjectProfile>, t: &style::Tokens, theme: &gpui_kit::component::Theme) -> Vec<(String, Hsla)> {
    let Some(profile) = profile else { return Vec::new() };
    let has = |id: &str| profile.technologies.iter().any(|t| t.id == id);
    let mut out: Vec<(String, Hsla, String)> = Vec::new();
    for tech in &profile.technologies {
        if (tech.id == "vite" && has("react")) || tech.id == "tailwind" {
            continue;
        }
        let label = match (&tech.version, tech.id.as_str()) {
            (_, "react") if has("vite") => "React · Vite".to_string(),
            (Some(v), _) => format!("{} {v}", tech.label),
            (None, _) => tech.label.clone(),
        };
        let declared = tech.color.as_deref().and_then(|c| gpui::Rgba::try_from(c).ok());
        let color: Hsla = declared.map(Hsla::from).unwrap_or_else(|| match tech.id.as_str() {
            "rust" => rgb(0xf97316).into(),
            "tauri" => rgb(0xfacc15).into(),
            "next" => theme.foreground,
            "slint" => rgb(0x2379f4).into(),
            "python" => rgb(0x3b82f6).into(),
            "compose" => rgb(0x1d63ed).into(),
            _ => t.syntax_type,
        });
        out.push((label, color, tech.id.clone()));
    }
    for m in &profile.package_managers {
        let kind = m.name.clone();
        if kind != "cargo" && m.dir.is_empty() && !out.iter().any(|c| c.2 == kind) {
            out.push((kind.clone(), theme.muted_foreground, kind));
        }
    }
    out.into_iter().map(|(l, c, _)| (l, c)).collect()
}

impl BasePanel for Explorer {
    fn panel_name(&self) -> &'static str {
        "explorer"
    }

    fn set_active(&mut self, active: bool, _: &mut Window, cx: &mut Context<Self>) {
        self.shown = active;
        cx.notify();
    }
}

impl Panel for Explorer {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        absinthe_i18n::tr!("fileTree.explorer")
    }

    /// The explorer draws its own heading, the dock draws none.
    fn title_bar(&self, _: &App) -> bool {
        false
    }
}
