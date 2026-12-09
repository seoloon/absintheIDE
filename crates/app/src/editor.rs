//! A file's editor: the text is the editor's while typing, the core's document owns it for saving (conflicts, line endings).
use std::path::Path;
use std::sync::Arc;

use absinthe_core::document::{DocId, DocSnapshot};
use gpui_kit::component::dock::{BasePanel, Panel, PanelEvent};
use gpui_kit::component::input::{Editor, EditorState, InputEvent};
use gpui_kit::*;

use crate::shell::Shell;

actions!(editor, [Save]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("ctrl-s", Save, Some("EditorPanel")), KeyBinding::new("cmd-s", Save, Some("EditorPanel"))]);
}

pub struct EditorPanel {
    shell: Arc<Shell>,
    doc: DocId,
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
    pub fn new(shell: Arc<Shell>, path: &Path, snapshot: DocSnapshot, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let language = language_of(path);
        let state = cx.new(|cx| EditorState::new(window, cx).language(language));
        state.update(cx, |s, cx| s.set_value(snapshot.text, window, cx));
        let doc = snapshot.id;
        let change = cx.subscribe(&state, move |this: &mut Self, state, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                let dirty = this.shell.set_text(this.doc, &state.read(cx).value());
                if dirty != this.dirty {
                    this.dirty = dirty;
                    cx.notify();
                }
            }
        });
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        Self { shell, doc, name: name.into(), dirty: snapshot.dirty, state, _change: change }
    }

    fn save(&mut self, _: &Save, _: &mut Window, cx: &mut Context<Self>) {
        let save = self.shell.save(self.doc);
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
}

impl Panel for EditorPanel {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        format!("{}{}", self.name, if self.dirty { " ●" } else { "" })
    }
}
