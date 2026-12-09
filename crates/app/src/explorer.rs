//! The project's file tree (« Explorer »): folders load when opened, a click on a file asks the workbench to open it.
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;

use absinthe_core::fs::DirEntry;
use absinthe_core::project::sort_entries;
use gpui_kit::component::dock::{BasePanel, Panel, PanelEvent};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::*;

use crate::shell::Project;

/// Shows the editor of a file, the cursor at (line, column) when given.
pub type OpenFile = Rc<dyn Fn(PathBuf, Option<(u32, u32)>, &mut Window, &mut App)>;

pub struct Explorer {
    project: Project,
    open_file: OpenFile,
    entries: HashMap<PathBuf, Vec<DirEntry>>,
    open: HashSet<PathBuf>,
    focus: FocusHandle,
}

impl EventEmitter<PanelEvent> for Explorer {}

impl Explorer {
    pub fn new(project: Project, open_file: OpenFile, cx: &mut Context<Self>) -> Self {
        let mut this = Self { project, open_file, entries: HashMap::new(), open: HashSet::new(), focus: cx.focus_handle() };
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
        let hover = cx.theme().list_hover;
        let rows = self.rows().into_iter().enumerate().map(|(i, (path, entry, depth))| {
            let mark = if entry.is_dir { if self.open.contains(&path) { "▾ " } else { "▸ " } } else { "  " };
            h_flex()
                .id(("row", i))
                .pl(px(8. + 14. * depth as f32))
                .h(px(24.))
                .items_center()
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .child(format!("{mark}{}", entry.name))
                .on_click(cx.listener(move |this, _, window, cx| {
                    if entry.is_dir {
                        this.toggle(path.clone(), cx);
                    } else {
                        (this.open_file.clone())(path.clone(), None, window, cx);
                    }
                }))
        });
        v_flex().id("explorer").size_full().overflow_y_scroll().children(rows)
    }
}

impl BasePanel for Explorer {
    fn panel_name(&self) -> &'static str {
        "explorer"
    }
}

impl Panel for Explorer {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        absinthe_i18n::tr!("fileTree.explorer")
    }
}
