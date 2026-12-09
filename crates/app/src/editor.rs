//! A file's editor: the text is the editor's while typing, the core's document owns it for saving (conflicts, line endings).
use std::path::{Path, PathBuf};

use absinthe_core::document::{DocId, DocSnapshot};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::dock::{BasePanel, Panel, PanelEvent, PanelInfo, PanelState};
use gpui_kit::component::input::{Editor, EditorState, InputEvent};
use gpui_kit::*;

use crate::shell::Project;

actions!(editor, [Save]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("ctrl-s", Save, Some("EditorPanel")), KeyBinding::new("cmd-s", Save, Some("EditorPanel"))]);
}

pub struct EditorPanel {
    project: Project,
    /// `None` while a restored editor waits for its file.
    doc: Option<DocId>,
    path: PathBuf,
    name: SharedString,
    dirty: bool,
    state: Entity<EditorState>,
    _change: Subscription,
}

/// The highlighter's name for a file, when the build has one for it.
fn language_of(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()) {
        Some("rs") => "rust",
        Some("toml") => "toml",
        Some("ts" | "tsx") => "typescript",
        _ => "text",
    }
}

impl EditorPanel {
    pub fn new(project: Project, path: &Path, snapshot: DocSnapshot, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let language = language_of(path);
        let state = cx.new(|cx| EditorState::new(window, cx).language(language));
        state.update(cx, |s, cx| s.set_value(snapshot.text, window, cx));
        let change = cx.subscribe(&state, move |this: &mut Self, state, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                let Some(doc) = this.doc else { return };
                let dirty = this.project.set_text(doc, &state.read(cx).value());
                if dirty != this.dirty {
                    this.dirty = dirty;
                    cx.notify();
                }
            }
        });
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        Self { project, doc: Some(snapshot.id), path: path.to_path_buf(), name: name.into(), dirty: snapshot.dirty, state, _change: change }
    }

    /// An editor of the saved layout: empty until its file is read.
    pub fn restore(project: Project, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let language = language_of(&path);
        let state = cx.new(|cx| EditorState::new(window, cx).language(language));
        let change = cx.subscribe(&state, move |this: &mut Self, state, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                let Some(doc) = this.doc else { return };
                let dirty = this.project.set_text(doc, &state.read(cx).value());
                if dirty != this.dirty {
                    this.dirty = dirty;
                    cx.notify();
                }
            }
        });
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let opening = project.open_doc(path.clone());
        cx.spawn_in(window, async move |this, cx| {
            let snapshot = match opening.await {
                Some(Ok(snapshot)) => snapshot,
                // A file that is gone or no longer text leaves the tab empty, and says why.
                Some(Err(e)) => {
                    this.update_in(cx, |_, window, cx| window.push_notification(Notification::error(e).title(absinthe_i18n::tr!("workbench.cannot_open_the_file")), cx)).ok();
                    return;
                }
                None => return,
            };
            this.update_in(cx, |this, window, cx| {
                this.doc = Some(snapshot.id);
                this.dirty = snapshot.dirty;
                this.state.update(cx, |s, cx| s.set_value(snapshot.text, window, cx));
                // Setting the text is not an edit: the document is as the file is.
                this.dirty = snapshot.dirty;
                cx.notify();
            })
            .ok();
        })
        .detach();
        Self { project, doc: None, path, name: name.into(), dirty: false, state, _change: change }
    }

    fn save(&mut self, _: &Save, _: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc else { return };
        let save = self.project.save(doc);
        cx.spawn(async move |this, cx| {
            if let Some(Ok(true)) = save.await {
                this.update(cx, |this, cx| {
                    this.dirty = false;
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }
}

impl EventEmitter<PanelEvent> for EditorPanel {}

impl Focusable for EditorPanel {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.state.read(cx).focus_handle(cx)
    }
}

impl Render for EditorPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().key_context("EditorPanel").size_full().on_action(cx.listener(Self::save)).child(Editor::new(&self.state).h_full())
    }
}

impl BasePanel for EditorPanel {
    fn panel_name(&self) -> &'static str {
        "editor"
    }

    fn dump(&self, _: &App) -> PanelState {
        PanelState { panel_name: "editor".into(), children: Vec::new(), info: PanelInfo::Panel(serde_json::json!({ "path": self.path })) }
    }
}

impl Panel for EditorPanel {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        format!("{}{}", self.name, if self.dirty { " ●" } else { "" })
    }
}
