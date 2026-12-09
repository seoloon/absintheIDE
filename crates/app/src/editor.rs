//! A file's editor: the text is the editor's while typing, the core's document owns it for saving (conflicts, line endings).
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use absinthe_core::document::{DocId, DocSnapshot};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::dock::{BasePanel, Panel, PanelEvent, PanelInfo, PanelState};
use gpui_kit::base::input::{Diagnostic, DiagnosticSeverity};
use gpui_kit::component::input::{Editor, EditorState, GutterStyle, InputEvent, Position};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::servers::{Servers, SharedDoc};
use crate::shell::Project;

actions!(editor, [Save]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("ctrl-s", Save, Some("EditorPanel")), KeyBinding::new("cmd-s", Save, Some("EditorPanel"))]);
}

pub struct EditorPanel {
    project: Project,
    /// `None` while a restored editor waits for its file.
    doc: Option<DocId>,
    shared_doc: SharedDoc,
    path: PathBuf,
    name: SharedString,
    dirty: bool,
    state: Entity<EditorState>,
    _change: Subscription,
    /// Shows the servers' diagnostics of this file as they come.
    _diagnostics: Option<Task<()>>,
    /// The core gets the text once typing pauses (copying a 10 MB text per keystroke cost ~15 ms).
    syncing: Option<Task<()>>,
    /// "LF" or "CRLF", as the file is written (the status bar).
    line_ending: &'static str,
}

/// LSP `Diagnostic[]` as the editor's diagnostics.
fn diagnostics_from(list: &[serde_json::Value]) -> Vec<Diagnostic> {
    let pos = |v: &serde_json::Value| Position::new(v["line"].as_u64().unwrap_or(0) as u32, v["character"].as_u64().unwrap_or(0) as u32);
    list.iter()
        .filter_map(|d| {
            let range = d.get("range")?;
            let mut out = Diagnostic::new(pos(&range["start"])..pos(&range["end"]), d.get("message")?.as_str()?.to_string());
            out.severity = match d.get("severity").and_then(serde_json::Value::as_u64) {
                Some(1) => DiagnosticSeverity::Error,
                Some(2) => DiagnosticSeverity::Warning,
                Some(4) => DiagnosticSeverity::Hint,
                _ => DiagnosticSeverity::Info,
            };
            out.source = d.get("source").and_then(|s| s.as_str()).map(|s| s.to_string().into());
            out.code = d.get("code").map(|c| c.as_str().map_or_else(|| c.to_string(), str::to_string).into());
            Some(out)
        })
        .collect()
}

/// The editor asks the servers of its file for completion, hover and the definition under the pointer.
fn attach_servers(state: &Entity<EditorState>, project: &Project, path: &Path, doc: &SharedDoc, cx: &mut Context<EditorPanel>) {
    let servers = Rc::new(Servers { project: project.clone(), path: path.to_path_buf(), doc: doc.clone() });
    state.update(cx, |s, _| {
        let lsp = s.lsp_mut();
        lsp.completion_provider = Some(servers.clone());
        lsp.hover_provider = Some(servers.clone());
        lsp.definition_provider = Some(servers);
    });
}

/// Past this size a file is shown without highlighting: the syntax tree of a 10 MB file took ~350 MB (measured, 100 000 lines).
/// shortcut: a fixed size, the tree is built for the whole file; highlight the visible part only if large files must be colored.
const HIGHLIGHT_LIMIT: u64 = 2 * 1024 * 1024;

/// The highlighter's name for a file of `size` bytes, when the build has one for it.
fn language_of(path: &Path, size: u64) -> &'static str {
    if size > HIGHLIGHT_LIMIT {
        return "text";
    }
    match path.extension().and_then(|e| e.to_str()) {
        Some("rs") => "rust",
        Some("toml") => "toml",
        Some("ts" | "tsx") => "typescript",
        _ => "text",
    }
}

/// The editor as CodeMirror is set up in the Tauri app: no wrapping, no folding arrows, no indent guides.
fn code_state(language: &'static str, window: &mut Window, cx: &mut Context<EditorState>) -> EditorState {
    EditorState::new(window, cx).language(language).soft_wrap(false).folding(false).indent_guides(false).active_line_only_when_focused(false).scroll_beyond_last_line(Some(0)).searchable(true)
}

/// `languageName`: the language's name for the status bar.
fn language_name(path: &Path) -> String {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_lowercase();
    let name = match ext.as_str() {
        "rs" => "Rust",
        "ts" => "TypeScript",
        "tsx" => "TypeScript JSX",
        "js" | "mjs" | "cjs" => "JavaScript",
        "jsx" => "JavaScript JSX",
        "json" => "JSON",
        "css" => "CSS",
        "html" | "htm" => "HTML",
        "md" | "markdown" => "Markdown",
        "yaml" | "yml" => "YAML",
        "toml" => "TOML",
        "slint" => "Slint",
        _ => return absinthe_i18n::tr!("languages.plain_text").to_string(),
    };
    name.to_string()
}

impl EditorPanel {
    pub fn new(project: Project, path: &Path, snapshot: DocSnapshot, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let language = language_of(path, snapshot.text.len() as u64);
        let state = cx.new(|cx| code_state(language, window, cx));
        state.update(cx, |s, cx| s.set_value(snapshot.text, window, cx));
        let change = cx.subscribe(&state, |this: &mut Self, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                this.sync_soon(cx);
            }
        });
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let shared_doc: SharedDoc = Rc::new(Cell::new(Some(snapshot.id)));
        attach_servers(&state, &project, path, &shared_doc, cx);
        let mut this = Self { project, doc: Some(snapshot.id), shared_doc, path: path.to_path_buf(), name: name.into(), dirty: snapshot.dirty, state, _change: change, _diagnostics: None, syncing: None, line_ending: snapshot.line_ending };
        this.follow_diagnostics(cx);
        this
    }

    /// The editor's text becomes the core document's after a pause in typing (the servers and the search read the core).
    fn sync_soon(&mut self, cx: &mut Context<Self>) {
        self.syncing = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(120)).await;
            this.update(cx, |this, cx| this.sync_now(cx)).ok();
        }));
    }

    /// The core document is made the editor's text now (before saving); the tab shows whether it differs from the file.
    fn sync_now(&mut self, cx: &mut Context<Self>) {
        self.syncing = None;
        let Some(doc) = self.doc else { return };
        let value = self.state.read(cx).value();
        let dirty = self.project.set_text(doc, &value);
        if dirty != self.dirty {
            self.dirty = dirty;
            cx.notify();
        }
    }

    /// Puts the cursor at `line`, `column` (0-based, as the servers say them) and focuses the editor.
    /// What the status bar shows of this editor (`setEditorStatus`): line and column (1-based), indentation, line
    /// ending, language.
    pub fn status(&self, cx: &App) -> (u32, u32, String, &'static str, String) {
        let at = self.state.read(cx).cursor_position();
        // shortcut: the GPUI editor indents with its default (2 spaces), as CodeMirror's default unit does.
        let indent = absinthe_i18n::tr!("editorPanel.spaces", length = 2);
        (at.line + 1, at.character + 1, indent, self.line_ending, language_name(&self.path))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn goto(&mut self, line: u32, column: u32, window: &mut Window, cx: &mut Context<Self>) {
        self.state.update(cx, |s, cx| s.set_cursor_position(Position::new(line, column), window, cx));
    }

    fn follow_diagnostics(&mut self, cx: &mut Context<Self>) {
        let mut changed = self.project.diagnostics_changed();
        self._diagnostics = Some(cx.spawn(async move |this, cx| {
            use futures::StreamExt as _;
            while changed.next().await.is_some() {
                if this.update(cx, |this, cx| this.show_diagnostics(cx)).is_err() {
                    break;
                }
            }
        }));
    }

    /// The servers' diagnostics of the file, drawn in the editor (UTF-16 positions: the editor's own).
    fn show_diagnostics(&mut self, cx: &mut Context<Self>) {
        let found = diagnostics_from(&self.project.diagnostics_of(&self.path));
        self.state.update(cx, |s, cx| {
            let text = s.text().clone();
            if let Some(set) = s.diagnostics_mut() {
                set.reset(&text);
                set.extend(found);
            }
            cx.notify();
        });
    }

    /// An editor of the saved layout: empty until its file is read.
    pub fn restore(project: Project, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let language = language_of(&path, std::fs::metadata(&path).map_or(0, |m| m.len()));
        let state = cx.new(|cx| code_state(language, window, cx));
        let change = cx.subscribe(&state, |this: &mut Self, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                this.sync_soon(cx);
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
                this.shared_doc.set(Some(snapshot.id));
                this.dirty = snapshot.dirty;
                this.line_ending = snapshot.line_ending;
                this.state.update(cx, |s, cx| s.set_value(snapshot.text, window, cx));
                // Setting the text is not an edit: the document is as the file is.
                this.dirty = snapshot.dirty;
                cx.notify();
            })
            .ok();
        })
        .detach();
        let shared_doc: SharedDoc = Rc::new(Cell::new(None));
        attach_servers(&state, &project, &path, &shared_doc, cx);
        let mut this = Self { project, doc: None, shared_doc, path, name: name.into(), dirty: false, state, _change: change, _diagnostics: None, syncing: None, line_ending: "LF" };
        this.follow_diagnostics(cx);
        this
    }

    fn save(&mut self, _: &Save, _: &mut Window, cx: &mut Context<Self>) {
        self.sync_now(cx);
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
        let theme = cx.theme();
        // `PathCrumbs`: the path under the project root, above the code (32 px, 12 px muted, the file name in text color).
        let rel = self.path.strip_prefix(&self.project.root).unwrap_or(&self.path);
        let parts: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
        let last = parts.len().saturating_sub(1);
        let crumbs = h_flex()
            .h_8()
            .min_w_0()
            .flex_shrink_0()
            .gap_1()
            .px_4()
            .overflow_hidden()
            .text_xs()
            .line_height(px(16.))
            .text_color(theme.muted_foreground)
            .children(parts.into_iter().enumerate().map(|(i, p)| {
                h_flex()
                    .gap_1()
                    .when(i == last, |s| s.text_color(theme.foreground))
                    .when(i > 0, |s| s.child(crate::ui::icon(gpui_kit::assets::IconName::ChevronRight, 12.).flex_shrink_0()))
                    .child(div().truncate().child(p))
            }));
        v_flex()
            .key_context("EditorPanel")
            .size_full()
            .on_action(cx.listener(Self::save))
            .child(crumbs)
            // cmTheme: 12.5 px on 21 px rows (`--absinthe-code-line`); numbers 12 px left, 16 px right, 44 px at least.
            .child(
                Editor::new(&self.state)
                    .appearance(false)
                    .flex_1()
                    .min_h_0()
                    .text_size(px(12.5))
                    .line_height(px(21.))
                    .gutter_style(GutterStyle::default().with_gap(px(27.)).with_line_number_leading(px(41.), px(57.))),
            )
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
    /// `Tab.tsx`: the file-type badge (18 px, mono 10 px semibold, its color), then the name; the unsaved dot is the
    /// dock's (`dirty`).
    fn title(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (theme, t) = (cx.theme(), crate::style::tokens(cx));
        h_flex()
            .gap_2()
            .min_w_0()
            .children(crate::style::file_type(&self.name, &t, theme.muted_foreground, theme.primary).map(|(label, color)| {
                crate::style::badge(label, color, 18.)
            }))
            .child(div().truncate().child(self.name.clone()))
    }

    fn dirty(&self, _: &App) -> bool {
        self.dirty
    }
}
