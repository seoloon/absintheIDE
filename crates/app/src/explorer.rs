//! The project's file tree (« Explorer »): folders load when opened, a click on a file asks the workbench to open it.
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;

use absinthe_core::fs::DirEntry;
use absinthe_core::project::sort_entries;
use gpui_kit::component::dock::{BasePanel, Panel, PanelEvent};
use absinthe_project::detect::ProjectProfile;
use gpui_kit::assets::IconName;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Icon};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::shell::Project;
use crate::style;
use crate::ui::menu::Entry;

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
    profile: Profile,
    focus: FocusHandle,
    _profile: Subscription,
}

impl EventEmitter<PanelEvent> for Explorer {}

impl Explorer {
    pub fn new(project: Project, open_file: OpenFile, profile: Profile, cx: &mut Context<Self>) -> Self {
        let watching = cx.observe(&profile, |_, _, cx| cx.notify());
        let open = HashSet::from([project.root.clone()]);
        let mut this = Self { project, open_file, entries: HashMap::new(), open, selected: None, profile, focus: cx.focus_handle(), _profile: watching, shown: false };
        let root = this.project.root.clone();
        this.load(root, cx);
        this
    }

    fn load(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        let read = self.project.read_dir(&dir);
        cx.spawn(async move |this, cx| {
            if let Some(Ok(mut list)) = read.await {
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
                    Some((label, color)) => div().w(px(14.)).flex_shrink_0().text_center().font_family("JetBrains Mono").text_size(px(10.)).font_weight(FontWeight::SEMIBOLD).text_color(color).child(label).into_any_element(),
                    None => Icon::new(IconName::File).size(px(14.)).text_color(theme.muted_foreground).into_any_element(),
                })
            };
            h_flex()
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
                .child(div().min_w_0().truncate().when(bold, |s| s.font_weight(FontWeight::SEMIBOLD)).child(entry.name.clone()))
                .on_mouse_down(MouseButton::Right, cx.listener({
                    let (path, is_dir) = (path.clone(), entry.is_dir);
                    move |this, e: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.selected = Some(path.clone());
                        cx.notify();
                        let items = this.row_menu(&path, is_dir, cx.weak_entity());
                        crate::ui::menu::show(items, e.position, false, window, cx);
                    }
                }))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.selected = Some(path.clone());
                    if entry.is_dir {
                        this.toggle(path.clone(), cx);
                    } else {
                        cx.notify();
                        (this.open_file.clone())(path.clone(), None, window, cx);
                    }
                }))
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
                .tooltip(move |window, cx| Tooltip::new(label.clone()).build(window, cx))
                .child(Icon::new(icon).size_4())
        };
        let heading = |text: &str| div().text_size(px(11.)).font_weight(FontWeight::MEDIUM).text_color(theme.muted_foreground).child(text.to_uppercase());
        let chips = chips(self.profile.read(cx).as_ref(), &t, &theme);
        v_flex()
            .size_full()
            .bg(theme.background)
            .child(
                h_flex()
                    .h_9()
                    .flex_shrink_0()
                    .items_center()
                    .gap_2()
                    .pl(px(14.))
                    .pr(px(10.))
                    .child(div().flex_1().min_w_0().truncate().child(heading(absinthe_i18n::tr!("fileTree.explorer"))))
                    .child(tool("new-file", IconName::FilePlus, absinthe_i18n::tr!("fileTree.new_file")))
                    .child(tool("new-folder", IconName::FolderPlus, absinthe_i18n::tr!("fileTree.new_folder")))
                    .child(tool("collapse-all", IconName::ChevronsDownUp, absinthe_i18n::tr!("fileTree.collapse_all")).on_click(cx.listener(|this, _, _, cx| {
                        this.open.retain(|p| *p == this.project.root);
                        cx.notify();
                    }))),
            )
            .child(v_flex().id("explorer").flex_1().min_h_0().px_2().pb_2().overflow_y_scroll().children(rows))
            .when(!chips.is_empty(), |s| {
                s.child(
                    v_flex()
                        .flex_shrink_0()
                        .gap_2()
                        .border_t_1()
                        .border_color(theme.border)
                        .px_3()
                        .pb_3()
                        .pt(px(10.))
                        .child(heading(absinthe_i18n::tr!("detectedProject.detected_project")))
                        .child(h_flex().flex_wrap().gap(px(6.)).children(chips.into_iter().map(|(label, color)| {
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
                        }))),
                )
            })
    }
}

impl Explorer {
    /// The right click on a row (`FileTree.tsx`): create, compare (a file), copy the path, show it in Windows' explorer,
    /// a terminal, rename and move to the trash.
    fn row_menu(&self, path: &std::path::Path, is_dir: bool, this: WeakEntity<Self>) -> Vec<Entry> {
        use absinthe_i18n::tr;
        let root = self.project.root.clone();
        // shortcut: creating, renaming and the trash need the tree's inline name field and the confirmation dialog, ported
        // next; the comparisons open Git's panels (step 3).
        let mut items = vec![
            Entry::item(tr!("fileTree.new_file_2"), |_, _| {}).icon(IconName::FilePlus),
            Entry::item(tr!("fileTree.new_folder_2"), |_, _| {}).icon(IconName::FolderPlus),
        ];
        if !is_dir {
            items.push(Entry::Separator);
            items.push(Entry::submenu(
                tr!("compare.compare_with"),
                Some(IconName::GitCompareArrows),
                vec![
                    Entry::item("HEAD", |_, _| {}).icon(IconName::GitCommitHorizontal),
                    Entry::item(tr!("compare.a_branch_or_a_commit"), |_, _| {}).icon(IconName::GitBranch),
                    Entry::Separator,
                    Entry::item(tr!("compare.a_file"), |_, _| {}).icon(IconName::FileText),
                    Entry::item(tr!("compare.the_clipboard"), |_, _| {}).icon(IconName::Clipboard),
                ],
            ));
            items.push(Entry::item(tr!("compare.file_history"), |_, _| {}).svg("brand/history.svg"));
        }
        items.push(Entry::Separator);
        let text = path.display().to_string();
        items.push(Entry::item(tr!("fileTree.copy_path"), move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(text.clone()))).icon(IconName::Copy));
        if path != root {
            let rel = path.strip_prefix(&root).unwrap_or(path).display().to_string();
            items.push(Entry::item(tr!("fileTree.copy_relative_path"), move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(rel.clone()))).icon(IconName::Copy));
        }
        let shown = path.to_path_buf();
        items.push(Entry::item(tr!("core.show_in_file_explorer"), move |_, cx| cx.reveal_path(&shown)).icon(IconName::FolderOpen));
        // shortcut: the terminal starts in the project's root, not in this folder, until `TerminalPanel::open` takes a cwd.
        items.push(Entry::item(tr!("fileTree.open_a_terminal_here"), |window, cx| window.dispatch_action(Box::new(crate::workbench::NewTerminal), cx)).icon(IconName::SquareTerminal));
        if path != root {
            items.push(Entry::Separator);
            items.push(Entry::item(tr!("fileTree.rename"), |_, _| {}).icon(IconName::Pencil));
            let gone = path.to_path_buf();
            items.push(
                Entry::item(tr!("fileTree.move_to_trash"), move |window, cx| {
                    let name = gone.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    let asked = crate::ui::dialog::confirm(
                        crate::ui::dialog::Confirm {
                            title: tr!("fileTree.move_to_the_trash", value = name),
                            body: is_dir.then(|| tr!("fileTree.the_folder_and_everything_in").to_string()),
                            confirm_label: tr!("fileTree.move_to_trash").to_string(),
                            ..Default::default()
                        },
                        window,
                        cx,
                    );
                    let (this, gone) = (this.clone(), gone.clone());
                    window.spawn(cx, async move |cx| {
                        if asked.await != Ok(crate::ui::dialog::Answer::Yes) {
                            return;
                        }
                        let Some(trashing) = this.update(cx, |t, _| t.project.trash(&gone)).ok() else { return };
                        let done = trashing.await;
                        this.update_in(cx, |t, window, cx| {
                            if let Some(Err(e)) = done {
                                crate::ui::dialog::fail(format!("{} : {e}", gone.display()), window, cx);
                            }
                            if let Some(parent) = gone.parent() {
                                t.load(parent.to_path_buf(), cx);
                            }
                        })
                        .ok();
                    })
                    .detach();
                })
                .svg("brand/trash-2.svg")
                .danger(),
            );
        }
        items
    }
}

/// The chips of « Projet détecté » (`chips` in `ui/src/project/runConfigs.ts`): each technology, then the root's package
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
        let color: Hsla = match tech.id.as_str() {
            "rust" => rgb(0xf97316).into(),
            "tauri" => rgb(0xfacc15).into(),
            "next" => theme.foreground,
            "slint" => rgb(0x2379f4).into(),
            "python" => rgb(0x3b82f6).into(),
            "compose" => rgb(0x1d63ed).into(),
            _ => t.syntax_type,
        };
        out.push((label, color, tech.id.clone()));
    }
    for m in &profile.package_managers {
        let kind = serde_json::to_value(m.kind).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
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

    /// The explorer draws its own heading (`FileTree.tsx`), the dock draws none.
    fn title_bar(&self, _: &App) -> bool {
        false
    }
}
