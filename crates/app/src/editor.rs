//! A file's editor: the text is the editor's while typing, the core's document owns it for saving (conflicts, line endings).
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use absinthe_core::document::{DocId, DocSnapshot};
use gpui_kit::component::dock::{BasePanel, Panel, PanelEvent, PanelInfo, PanelState};
use gpui_kit::base::input::{Diagnostic, DiagnosticSeverity};
use gpui_kit::component::input::{Editor, EditorState, GutterStyle, InputEvent, Position};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use gpui_kit::assets::IconName;

use crate::conflicts::{self, Conflicts, Keep};
use crate::servers::{Servers, SharedDoc};
use crate::shell::Project;

/// The group of « Formater à l'enregistrement » a file belongs to (`settings::general`).
fn format_group(path: &Path) -> Option<&'static str> {
    Some(match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "rs" => "rust",
        "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "mts" | "cts" => "typescript",
        "css" | "scss" | "less" => "css",
        "html" | "htm" => "html",
        "json" | "jsonc" | "json5" => "json",
        "toml" => "toml",
        "slint" => "slint",
        _ => return None,
    })
}

actions!(editor, [Save, ToggleComment, FormatDocument, RenameSymbol, FindReferences, ToggleBreakpoint, SlintPreview, SignatureHelp]);

/// The width of the gutter's icons column: 0.8 of the 21 px row (gpui-base): a 16 px breakpoints column.
/// Quiet time after the last change before the file is written.
pub(crate) const AUTOSAVE_AFTER: std::time::Duration = std::time::Duration::from_millis(500);
const GUTTER_ICONS: f32 = 21. * 0.8;

/// « Afficher dans l'Explorateur », « dans le Finder ».
pub fn reveal_label() -> &'static str {
    if cfg!(target_os = "macos") { absinthe_i18n::tr!("core.reveal_in_finder") } else { absinthe_i18n::tr!("core.show_in_file_explorer") }
}

pub fn bind_keys(cx: &mut App) {
    // The editor's shortcuts (save, language, breakpoint, comment) come with the others (`keymap::bind`); macOS's Cmd+S too.
    cx.bind_keys([KeyBinding::new("cmd-s", Save, Some("EditorPanel"))]);
}

/// The line comment of the file's language; none for a language without one.
fn line_comment(path: &Path) -> Option<&'static str> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "rs" | "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "jsonc" | "c" | "h" | "cc" | "cpp" | "hpp" | "cs" | "java" | "kt" | "go" | "swift" | "dart" | "scss" | "less" | "slint" | "php" | "zig" => Some("//"),
        "toml" | "py" | "yaml" | "yml" | "sh" | "bash" | "zsh" | "fish" | "ps1" | "psm1" | "rb" | "r" | "pl" | "nix" | "dockerfile" | "mk" | "cmake" => Some("#"),
        "sql" | "lua" | "hs" => Some("--"),
        "ini" | "asm" => Some(";"),
        _ => crate::plugins::plugin_lang(path)?.comment,
    }
}

/// `toggleLineComment` on the lines `sel` touches (a selection ending at a line's start leaves that line out): when every
/// non-blank one is commented, the comments (and one space after) go; otherwise `token ` is put at their smallest indent.
/// Answers the byte range replaced and its new text.
fn toggle_comment(text: &str, sel: std::ops::Range<usize>, token: &str) -> (std::ops::Range<usize>, String) {
    let start = text[..sel.start].rfind('\n').map_or(0, |i| i + 1);
    let mut end = sel.end;
    if end > sel.start && end > start && text.as_bytes()[end - 1] == b'\n' {
        end -= 1;
    }
    let end = text[end..].find('\n').map_or(text.len(), |i| end + i);
    let end = if text[..end].ends_with('\r') { end - 1 } else { end };
    let block = &text[start..end];
    let lines: Vec<&str> = block.split('\n').collect();
    let indent = |l: &str| l.len() - l.trim_start().len();
    let filled = || lines.iter().filter(|l| !l.trim().is_empty());
    let commented = filled().all(|l| l.trim_start().starts_with(token));
    let at = filled().map(|l| indent(l)).min().unwrap_or(0);
    let out: Vec<String> = lines
        .iter()
        .map(|l| {
            if l.trim().is_empty() {
                return l.to_string();
            }
            if commented {
                let i = indent(l);
                let rest = &l[i + token.len()..];
                format!("{}{}", &l[..i], rest.strip_prefix(' ').unwrap_or(rest))
            } else {
                format!("{}{token} {}", &l[..at], &l[at..])
            }
        })
        .collect();
    (start..end, out.join("\n"))
}

/// `ABSINTHE_TYPING_PROBE=<file>`: the measure of ADR 0006 (typing p95 < 16 ms at 100 000 lines), taken in the app:
/// `key <ms>` from a key's arrival to the paint of the frame that shows it, `sync <ms>` for each hand-over of the text
/// to the core (it runs on the UI thread, between keys).
fn typing_probe() -> Option<&'static Path> {
    static PROBE: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    PROBE.get_or_init(|| std::env::var_os("ABSINTHE_TYPING_PROBE").map(PathBuf::from)).as_deref()
}

fn probe_write(what: &str, since: std::time::Instant) {
    use std::io::Write as _;
    let ms = since.elapsed().as_secs_f64() * 1000.;
    if let Some(mut f) = typing_probe().and_then(|p| std::fs::OpenOptions::new().create(true).append(true).open(p).ok()) {
        let _ = writeln!(f, "{what} {ms:.3}");
    }
}

/// A snippet being filled in: its tab stops (byte ranges), and the one the cursor is at.
struct Active {
    stops: Vec<std::ops::Range<usize>>,
    at: usize,
}

/// The snippets of the completion list, the one inserted last, and the text's length before the last change.
struct Snip {
    offered: Rc<std::cell::RefCell<Vec<crate::servers::Offered>>>,
    active: Option<Active>,
    len: usize,
}

pub struct EditorPanel {
    project: Project,
    /// `None` while a restored editor waits for its file.
    doc: Option<DocId>,
    shared_doc: SharedDoc,
    path: PathBuf,
    name: SharedString,
    dirty: bool,
    /// The file changed on disk while the text had unsaved changes: the banner asks which version to keep.
    conflict: bool,
    state: Entity<EditorState>,
    /// The merge conflicts git left in the text (`conflict` is the file's own, with the disk).
    merge: Rc<Conflicts>,
    _change: Subscription,
    /// Shows the servers' diagnostics of this file as they come.
    _diagnostics: Option<Task<()>>,
    /// The core gets the text once typing pauses (copying a 10 MB text per keystroke cost ~15 ms).
    syncing: Option<Task<()>>,
    /// The pending automatic save; typing again drops it.
    autosave: Option<Task<()>>,
    /// "LF" or "CRLF", as the file is written (the status bar).
    line_ending: &'static str,
    /// Maj+F12's list under the code (`referencesPanel`), the selected row.
    references: Option<Vec<RefFile>>,
    ref_selected: usize,
    ref_focus: FocusHandle,
    ref_scroll: ScrollHandle,
    /// The gutter follows the project's debugging (breakpoints, the line where the program stopped).
    _debug: Subscription,
    /// Where the signature help was asked (`Servers::signature`).
    signature: Rc<Cell<Option<usize>>>,
    /// The tab stops of the snippet just inserted.
    snip: Snip,
    /// The arrival of the key not painted yet (`typing_probe`).
    key_at: Rc<Cell<Option<std::time::Instant>>>,
}

/// The gutter's breakpoints and current line (`breakpointsGutter`), redrawn as the project's debugging changes.
fn debug_marks(state: &Entity<EditorState>, project: &Project, path: &Path, cx: &mut Context<EditorPanel>) -> Subscription {
    let (view, marks) = crate::debug::marks(project, path, cx);
    state.update(cx, |s, cx| drop(s.create_line_decorations_collection(marks, cx)));
    let state = state.downgrade();
    cx.observe(&view, move |_, _, cx| drop(state.update(cx, |_, cx| cx.notify())))
}

/// The text's merge conflicts, drawn in the editor.
fn merge_marks(state: &Entity<EditorState>, cx: &mut Context<EditorPanel>) -> Rc<Conflicts> {
    let marks = Rc::new(Conflicts::default());
    state.update(cx, |s, cx| {
        marks.read(&s.value());
        drop(s.create_line_decorations_collection(marks.clone(), cx));
        s.set_spacer_provider(Some(marks.clone()), cx);
    });
    marks
}

/// `editCondition`: the expression that makes the breakpoint at `line` stop, asked then applied.
fn edit_condition(project: Project, path: PathBuf, line: u32, current: Option<String>, window: &mut Window, cx: &mut App) {
    use absinthe_i18n::tr;
    let opts = crate::ui::dialog::Prompt {
        title: if current.is_some() { tr!("editorPanel.breakpoint_condition") } else { tr!("editorPanel.conditional_breakpoint") }.into(),
        body: Some(tr!("editorPanel.line_the_program_stops_when", line = line)),
        label: Some("Expression".into()),
        initial: current.unwrap_or_default(),
        confirm_label: tr!("editorPanel.apply").into(),
        ..Default::default()
    };
    let asked = crate::ui::dialog::prompt(opts, window, cx);
    cx.spawn(async move |_| {
        if let Ok(Some(condition)) = asked.await {
            if condition.trim().is_empty() {
                return;
            }
            let mut list: Vec<absinthe_dap::Breakpoint> = project.breakpoints_of(&path).into_iter().filter(|b| b.line != line).collect();
            list.push(absinthe_dap::Breakpoint { line, condition: Some(condition) });
            project.set_breakpoints(&path, list);
        }
    })
    .detach();
}

/// `breakpointMenu`: right click in the breakpoints' column.
fn breakpoint_menu(project: &Project, path: &Path, line: u32) -> Vec<crate::ui::menu::Entry> {
    use crate::ui::menu::Entry;
    use absinthe_i18n::tr;
    let bp = project.breakpoints_of(path).into_iter().find(|b| b.line == line);
    let (p, f) = (project.clone(), path.to_path_buf());
    let toggle = move |_: &mut Window, _: &mut App| crate::debug::toggle(&p, &f, line);
    let (p, f, cond) = (project.clone(), path.to_path_buf(), bp.as_ref().and_then(|b| b.condition.clone()));
    let edit = move |window: &mut Window, cx: &mut App| edit_condition(p.clone(), f.clone(), line, cond.clone(), window, cx);
    let key = crate::keymap::label("toggleBreakpoint");
    match bp {
        Some(bp) => {
            let mut items = vec![
                Entry::item(tr!("editorPanel.remove_breakpoint"), toggle).icon(IconName::CircleDot).shortcut(key),
                Entry::item(tr!("editorPanel.edit_condition"), edit).svg("icons/pen-line.svg"),
            ];
            if bp.condition.is_some() {
                let (p, f) = (project.clone(), path.to_path_buf());
                items.push(
                    Entry::item(tr!("editorPanel.remove_condition"), move |_, _| {
                        let list = p.breakpoints_of(&f).into_iter().map(|b| if b.line == line { absinthe_dap::Breakpoint { line, condition: None } } else { b }).collect();
                        p.set_breakpoints(&f, list);
                    })
                    .svg("icons/circle-minus.svg"),
                );
            }
            items
        }
        None => vec![
            Entry::item(tr!("editorPanel.add_breakpoint"), toggle).icon(IconName::CircleDot).shortcut(key),
            Entry::item(tr!("editorPanel.add_conditional_breakpoint"), edit).svg("icons/circle-dot-dashed.svg"),
        ],
    }
}

/// One file of the references: its name under the folder they share, each place with the text of its line.
struct RefFile {
    path: PathBuf,
    name: String,
    refs: Vec<(lsp_types::Range, String)>,
}

/// The identifier around byte `offset` of `text` (what F2 offers to rename).
fn word_at(text: &str, offset: usize) -> String {
    let is_word = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    let offset = offset.min(text.len());
    let start = text[..offset].char_indices().rev().take_while(|(_, c)| is_word(*c)).last().map_or(offset, |(i, _)| i);
    let end = text[offset..].char_indices().find(|(_, c)| !is_word(*c)).map_or(text.len(), |(i, _)| offset + i);
    text[start..end].to_string()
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
fn attach_servers(state: &Entity<EditorState>, project: &Project, path: &Path, doc: &SharedDoc, cx: &mut Context<EditorPanel>) -> (Rc<Cell<Option<usize>>>, Rc<std::cell::RefCell<Vec<crate::servers::Offered>>>) {
    let signature = Rc::new(Cell::new(None));
    let offered = Rc::new(std::cell::RefCell::new(Vec::new()));
    let servers = Rc::new(Servers { project: project.clone(), path: path.to_path_buf(), doc: doc.clone(), signature: signature.clone(), offered: offered.clone() });
    state.update(cx, |s, _| {
        let lsp = s.lsp_mut();
        lsp.completion_provider = Some(servers.clone());
        lsp.hover_provider = Some(servers.clone());
        lsp.definition_provider = Some(servers.clone());
        lsp.code_action_providers = vec![servers.clone()];
        // A definition in another file opens it there (the editor itself only moves within its own text).
        let own = servers.path.clone();
        lsp.show_document = Some(Rc::new(move |params: &lsp_types::ShowDocumentParams, window: &mut Window, cx: &mut App| {
            let Some(path) = absinthe_lsp::uri::uri_to_path(params.uri.as_str()) else { return false };
            if path == own || params.external == Some(true) {
                return false;
            }
            let at = params.selection.map(|r| (r.start.line, r.start.character));
            crate::workbench::of_window(window, cx).update(cx, |w, cx| w.open(path, at, window, cx)).is_ok()
        }));
    });
    (signature, offered)
}

/// Past this size a file is shown without highlighting: the syntax tree of a 10 MB file took ~350 MB (measured, 100 000 lines).
/// shortcut: a fixed size, the tree is built for the whole file; highlight the visible part only if large files must be colored.
const HIGHLIGHT_LIMIT: u64 = 2 * 1024 * 1024;

/// The highlighter's name for a file of `size` bytes, when the build has one for it.
pub(crate) fn language_of(path: &Path, size: u64) -> &'static str {
    if size > HIGHLIGHT_LIMIT {
        return "text";
    }
    // The grammar of the file's language.
    // A `.env` has no extension, or is one; the shell's grammar colors the `KEY=value` lines, and the ignore files' patterns.
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_ascii_lowercase();
    if name.starts_with(".env") || matches!(name.as_str(), ".gitignore" | ".gitattributes" | ".dockerignore" | "dockerfile") {
        return "bash";
    }
    match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("env" | "sh" | "bash" | "zsh") => "bash",
        Some("ps1" | "psm1" | "psd1") => "powershell",
        Some("py") => "python",
        Some("go") => "go",
        Some("diff" | "patch") => "diff",
        Some("rs") => "rust",
        Some("toml") => "toml",
        Some("ts") => "typescript",
        Some("tsx") => "tsx",
        Some("js" | "mjs" | "cjs" | "jsx") => "javascript",
        Some("json" | "jsonc") => "json",
        Some("css") => "css",
        Some("html" | "htm") => "html",
        Some("md" | "markdown") => "markdown",
        Some("yaml" | "yml") => "yaml",
        // A plugin's language: the grammar it names, when the build has it.
        _ => crate::plugins::plugin_lang(path).and_then(|l| l.mode).unwrap_or("text"),
    }
}

/// The editor's set-up: no wrapping, no folding arrows, no indent guides.
pub(crate) fn code_state(language: &'static str, window: &mut Window, cx: &mut Context<EditorState>) -> EditorState {
    EditorState::new(window, cx).language(language).soft_wrap(false).folding(false).indent_guides(false).active_line_only_when_focused(false).scroll_beyond_last_line(Some(0)).searchable(true)
}

/// `code_state` for the file `path`: the indentation its plugin language asks for.
fn file_state(language: &'static str, path: &Path, window: &mut Window, cx: &mut Context<EditorState>) -> EditorState {
    let state = code_state(language, window, cx);
    match crate::plugins::plugin_lang(path).and_then(|l| l.indent) {
        Some((tab_size, hard_tabs)) => state.tab_size(gpui_kit::base::input::TabSize { tab_size, hard_tabs }),
        None => state,
    }
}

/// `languageName`: the language's name for the status bar.
pub(crate) fn language_name(path: &Path) -> String {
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
        "sh" | "bash" | "zsh" => "Shell",
        "ps1" | "psm1" | "psd1" => "PowerShell",
        "py" => "Python",
        "go" => "Go",
        "env" => "Env",
        "diff" | "patch" => "Diff",
        _ => return crate::plugins::plugin_lang(path).map_or_else(|| absinthe_i18n::tr!("languages.plain_text").to_string(), |l| l.name.clone()),
    };
    name.to_string()
}

pub fn is_slint(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("slint"))
}

/// « Aperçu Slint » (`preview`) and « Valider (cargo check) » (the Cargo panel), in the editor's and the group's menus.
pub fn slint_entries(ready: bool, restricted: bool, preview: impl Fn(&mut Window, &mut App) + 'static, window: &Window, cx: &App) -> Vec<crate::ui::menu::Entry> {
    use crate::ui::menu::Entry;
    use absinthe_i18n::tr;
    let wb = crate::workbench::of_window(window, cx);
    let check = tr!("editorPanel.validate_cargo_check");
    vec![
        Entry::item(tr!("editorPanel.slint_preview"), preview).icon(IconName::Eye).shortcut(crate::keymap::label("preview")).disabled(!ready),
        Entry::item(if restricted { tr!("projectStore.restricted_label", label = check) } else { check.into() }, move |window, cx| drop(wb.update(cx, |w, cx| w.run_cargo("check", window, cx))))
            .icon(IconName::Wrench)
            .disabled(restricted),
    ]
}

impl EditorPanel {
    /// The editor's menu: clipboard, comment, breakpoint, language, Slint, Git, paths, reveal.
    fn menu_items(&self, window: &Window, cx: &App) -> Vec<crate::ui::menu::Entry> {
        use crate::keymap;
        use crate::ui::menu::Entry;
        use absinthe_i18n::tr;
        use gpui_kit::component::input as gi;
        let focus = self.state.read(cx).focus_handle(cx);
        let line = self.state.read(cx).cursor_position().line + 1;
        let selected = !self.state.read(cx).selected_value().is_empty();
        let act = |a: Box<dyn Action>| {
            let f = focus.clone();
            move |window: &mut Window, cx: &mut App| {
                window.focus(&f, cx);
                f.dispatch_action(a.boxed_clone().as_ref(), window, cx);
            }
        };
        let has_bp = self.project.breakpoints_of(&self.path).iter().any(|b| b.line == line);
        let (project, path) = (self.project.clone(), self.path.clone());
        let mut items = vec![
            Entry::item(tr!("editorPanel.cut"), act(Box::new(gi::Cut))).svg("icons/scissors.svg").shortcut(keymap::label("cut")).disabled(!selected),
            Entry::item(tr!("editorPanel.copy"), act(Box::new(gi::Copy))).icon(IconName::Copy).shortcut(keymap::label("copy")).disabled(!selected),
            Entry::item(tr!("editorPanel.paste"), act(Box::new(gi::Paste))).svg("icons/clipboard-paste.svg").shortcut(keymap::label("paste")),
            Entry::item(tr!("editorPanel.select_all"), act(Box::new(gi::SelectAll))).svg("icons/text-cursor-input.svg").shortcut(keymap::label("selectAll")),
            Entry::item(tr!("editorPanel.comment_line"), act(Box::new(ToggleComment))).icon(IconName::MessageSquareCode).shortcut(keymap::label("toggleComment")),
            Entry::item(if has_bp { tr!("editorPanel.remove_breakpoint") } else { tr!("editorPanel.add_breakpoint") }, move |_, _| crate::debug::toggle(&project, &path, line))
                .icon(IconName::CircleDot)
                .shortcut(keymap::label("toggleBreakpoint")),
            Entry::Separator,
        ];
        // Alt+Entrée: the quick actions also without a language server.
        let lsp = |id: &'static str, icon: IconName, a: Box<dyn Action>| Entry::item(keymap::title(id), act(a)).icon(icon).shortcut(keymap::label(id));
        items.push(lsp("quickFix", IconName::Wand, Box::new(gi::ToggleCodeActions)));
        if !self.project.servers().is_empty() {
            items.push(lsp("rename", IconName::Pencil, Box::new(RenameSymbol)));
            items.push(lsp("definition", IconName::Crosshair, Box::new(gi::GoToDefinition)));
            items.push(lsp("references", IconName::Link, Box::new(FindReferences)));
            items.push(lsp("format", IconName::TextAlignStart, Box::new(FormatDocument)));
        }
        if is_slint(&self.path) {
            items.push(Entry::Separator);
            items.extend(slint_entries(self.has_servers(), !self.project.is_trusted(), act(Box::new(SlintPreview)), window, cx));
        }
        items.push(Entry::Separator);
        items.push(crate::workbench::compare_head_entry(self.path.clone(), window, cx));
        items.push(crate::workbench::history_entry(self.path.clone(), window, cx));
        items.push(Entry::Separator);
        let rel = self.path.strip_prefix(&self.project.root).map(|r| r.to_string_lossy().replace('\\', "/")).unwrap_or_else(|_| self.path.display().to_string());
        let copy = |text: String| move |_: &mut Window, cx: &mut App| cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
        items.push(Entry::item(tr!("editorPanel.copy_path"), copy(self.path.display().to_string())).icon(IconName::Copy));
        items.push(Entry::item(tr!("editorPanel.copy_relative_path"), copy(rel.clone())).icon(IconName::Copy));
        items.push(Entry::item(tr!("editorPanel.copy_path_line"), copy(format!("{rel}:{line}"))).icon(IconName::Copy));
        items.push(Entry::Separator);
        let (wb, f) = (crate::workbench::of_window(window, cx), self.path.clone());
        items.push(Entry::item(tr!("editorPanel.reveal_in_the_ide_explorer"), move |window, cx| drop(wb.update(cx, |w, cx| w.reveal_file(f.clone(), window, cx)))).icon(IconName::ListTree));
        let f = self.path.clone();
        items.push(Entry::item(reveal_label(), move |_, cx| cx.reveal_path(&f)).icon(IconName::FolderOpen));
        let selection = Some(self.state.read(cx).selected_value().to_string()).filter(|s| !s.is_empty());
        items.extend(crate::workbench::plugin_menu("editor", &self.path, false, selection, window, cx));
        items
    }

    pub fn new(project: Project, path: &Path, snapshot: DocSnapshot, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let language = language_of(path, snapshot.text.len() as u64);
        let snapshot_len = snapshot.text.len();
        let state = cx.new(|cx| file_state(language, path, window, cx));
        state.update(cx, |s, cx| s.set_value(snapshot.text, window, cx));
        let change = cx.subscribe_in(&state, window, |this: &mut Self, _, ev: &InputEvent, window, cx| {
            if matches!(ev, InputEvent::Change) {
                this.snippet_changed(cx);
                // With conflicts, their rows follow each key; without, a new one is seen once typing pauses (`sync_now`).
                if !this.merge.is_empty() {
                    let text = this.state.read(cx).value();
                    this.read_merge(&text, cx);
                }
                this.sync_soon(window, cx);
                this.signature_on_typing(window, cx);
                crate::workbench::plugin_document_event("document-changed", &this.path, window, cx);
            }
        });
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let shared_doc: SharedDoc = Rc::new(Cell::new(Some(snapshot.id)));
        let (signature, offered) = attach_servers(&state, &project, path, &shared_doc, cx);
        let debug = debug_marks(&state, &project, path, cx);
        let merge = merge_marks(&state, cx);
        let mut this = Self { project, doc: Some(snapshot.id), shared_doc, path: path.to_path_buf(), name: name.into(), dirty: snapshot.dirty, conflict: snapshot.conflict, state, merge, _change: change, _diagnostics: None, syncing: None, autosave: None, line_ending: snapshot.line_ending, references: None, ref_selected: 0, ref_focus: cx.focus_handle(), ref_scroll: ScrollHandle::new(), _debug: debug, signature, snip: Snip { offered, active: None, len: snapshot_len }, key_at: Rc::default() };
        this.follow_diagnostics(cx);
        this
    }

    /// After each change: a snippet's tab stops follow the typing; a snippet of the completion list just inserted starts one.
    fn snippet_changed(&mut self, cx: &mut Context<Self>) {
        let (text, cursor) = {
            let s = self.state.read(cx);
            (s.text().clone(), s.cursor())
        };
        let delta = text.len() as isize - self.snip.len as isize;
        self.snip.len = text.len();
        if let Some(a) = &mut self.snip.active {
            // The typing is in the current stop: it grows or shrinks, the later ones move with it.
            let r = a.stops[a.at].clone();
            let end = (r.end as isize + delta).max(r.start as isize) as usize;
            if cursor < r.start || cursor > end {
                self.snip.active = None;
            } else {
                a.stops[a.at] = r.start..end;
                for s in &mut a.stops[a.at + 1..] {
                    *s = (s.start as isize + delta).max(0) as usize..(s.end as isize + delta).max(0) as usize;
                }
            }
            return;
        }
        let hit = {
            let offered = self.snip.offered.borrow();
            offered.iter().find(|o| o.grows == delta && cursor >= o.expansion.text.len() && text.slice(cursor - o.expansion.text.len()..cursor) == o.expansion.text).map(|o| (o.expansion.clone(), cursor - o.expansion.text.len()))
        };
        let Some((e, start)) = hit else { return };
        self.snip.offered.borrow_mut().clear();
        let stops: Vec<_> = e.stops.iter().map(|r| r.start + start..r.end + start).collect();
        let first = stops[0].clone();
        if stops.len() > 1 {
            self.snip.active = Some(Active { stops, at: 0 });
        }
        self.state.update(cx, |s, cx| s.set_selected_range(first, cx));
    }

    /// Tab in a snippet: the next stop; the last one (`$0`) ends it.
    fn snippet_next(&mut self, cx: &mut Context<Self>) {
        let Some(a) = &mut self.snip.active else { return };
        a.at += 1;
        let r = a.stops[a.at].clone();
        if a.at + 1 >= a.stops.len() {
            self.snip.active = None;
        }
        self.state.update(cx, |s, cx| s.set_selected_range(r, cx));
    }

    /// The editor's text becomes the core document's after a pause in typing (the servers and the search read the core).
    /// The file is written too, once typing pauses a little longer: nothing to press.
    fn sync_soon(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.autosave = None;
        self.syncing = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(120)).await;
            this.update_in(cx, |this, window, cx| {
                this.sync_now(cx);
                this.autosave_soon(window, cx);
            })
            .ok();
        }));
    }

    fn autosave_soon(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.autosave = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(AUTOSAVE_AFTER).await;
            this.update_in(cx, |this, window, cx| {
                // A file changed on disk meanwhile waits for the banner's answer.
                if this.dirty && !this.conflict {
                    // Not formatted: the code would move under the cursor while typing.
                    this.write(window, cx);
                }
            })
            .ok();
        }));
    }

    /// The core document is made the editor's text now (before saving); the tab shows whether it differs from the file.
    pub(crate) fn sync_now(&mut self, cx: &mut Context<Self>) {
        self.syncing = None;
        let Some(doc) = self.doc else { return };
        let started = std::time::Instant::now();
        let value = self.state.read(cx).value();
        self.read_merge(&value, cx);
        let dirty = self.project.set_text(doc, &value);
        if typing_probe().is_some() {
            probe_write("sync", started);
        }
        if dirty != self.dirty {
            self.dirty = dirty;
            cx.notify();
        }
    }

    fn read_merge(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.merge.read(text) {
            self.state.update(cx, |s, cx| s.refresh_spacers(cx));
            cx.notify();
        }
    }

    /// « Garder la nôtre / la leur / les deux »: the conflict starting at `from` replaced, one edit (Ctrl+Z undoes it,
    /// Ctrl+S writes it).
    fn keep(&mut self, from: usize, keep: Keep, window: &mut Window, cx: &mut Context<Self>) {
        let Some((range, text)) = conflicts::resolution(&self.state.read(cx).value(), from, keep) else { return };
        self.state.update(cx, |s, cx| {
            s.set_selected_range(range, cx);
            s.replace(text, window, cx);
            s.set_selected_range(from..from, cx);
        });
        window.focus(&self.state.read(cx).focus_handle(cx), cx);
    }

    /// Puts the cursor at `line`, `column` (0-based, as the servers say them) and focuses the editor.
    /// What the status bar shows of this editor (`setEditorStatus`): line and column (1-based), indentation, line
    /// ending, language.
    pub fn status(&self, cx: &App) -> (u32, u32, String, &'static str, String) {
        let at = self.state.read(cx).cursor_position();
        // shortcut: the editor indents with its default (2 spaces) unless a plugin's language says otherwise, whatever the file uses.
        let indent = match crate::plugins::plugin_lang(&self.path).and_then(|l| l.indent) {
            Some((n, true)) => absinthe_i18n::tr!("editorPanel.tabs", length = n),
            Some((n, false)) => absinthe_i18n::tr!("editorPanel.spaces", length = n),
            None => absinthe_i18n::tr!("editorPanel.spaces", length = 2),
        };
        (at.line + 1, at.character + 1, indent, self.line_ending, language_name(&self.path))
    }

    /// Changes not written to the file (typed changes not yet given to the core count).
    pub fn unsaved(&self) -> bool {
        self.dirty || self.syncing.is_some()
    }

    /// Where the selection is (the cursor when empty), in bytes: what tells the plugins it moved, without copying it.
    pub fn selection_mark(&self, cx: &App) -> std::ops::Range<usize> {
        self.state.read(cx).selected_range()
    }

    /// The selected text, when there is some (what a plugin's command is given).
    pub fn selection(&self, cx: &App) -> Option<String> {
        Some(self.state.read(cx).selected_value().to_string()).filter(|s| !s.is_empty())
    }

    /// The text as the editor has it (unsaved changes included).
    pub fn text(&self, cx: &App) -> String {
        self.state.read(cx).value().to_string()
    }

    pub fn name(&self) -> SharedString {
        self.name.clone()
    }

    /// The editor itself (a diff of this file shows the same text).
    pub(crate) fn state(&self) -> &Entity<EditorState> {
        &self.state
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
        let state = cx.new(|cx| file_state(language, &path, window, cx));
        let change = cx.subscribe_in(&state, window, |this: &mut Self, _, ev: &InputEvent, window, cx| {
            if matches!(ev, InputEvent::Change) {
                this.snippet_changed(cx);
                // With conflicts, their rows follow each key; without, a new one is seen once typing pauses (`sync_now`).
                if !this.merge.is_empty() {
                    let text = this.state.read(cx).value();
                    this.read_merge(&text, cx);
                }
                this.sync_soon(window, cx);
                this.signature_on_typing(window, cx);
                crate::workbench::plugin_document_event("document-changed", &this.path, window, cx);
            }
        });
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let opening = project.open_doc(path.clone());
        cx.spawn_in(window, async move |this, cx| {
            let snapshot = match opening.await {
                Some(Ok(snapshot)) => snapshot,
                // A file that is gone or no longer text leaves the tab empty, and says why.
                Some(Err(e)) => {
                    this.update_in(cx, |_, window, cx| {
                        if let Some(wb) = crate::workbench::of_window(window, cx).upgrade() {
                            wb.update(cx, |w, cx| w.notify(crate::workbench::Level::Error, absinthe_i18n::tr!("workbench.cannot_open_the_file"), e, window, cx));
                        }
                    })
                    .ok();
                    return;
                }
                None => return,
            };
            this.update_in(cx, |this, window, cx| {
                this.doc = Some(snapshot.id);
                this.shared_doc.set(Some(snapshot.id));
                this.dirty = snapshot.dirty;
                this.conflict = snapshot.conflict;
                this.line_ending = snapshot.line_ending;
                this.state.update(cx, |s, cx| s.set_value(snapshot.text, window, cx));
                let text = this.state.read(cx).value();
                this.read_merge(&text, cx);
                // Setting the text is not an edit: the document is as the file is.
                this.dirty = snapshot.dirty;
                cx.notify();
            })
            .ok();
        })
        .detach();
        let shared_doc: SharedDoc = Rc::new(Cell::new(None));
        let (signature, offered) = attach_servers(&state, &project, &path, &shared_doc, cx);
        let debug = debug_marks(&state, &project, &path, cx);
        let merge = merge_marks(&state, cx);
        let mut this = Self { project, doc: None, shared_doc, path, name: name.into(), dirty: false, conflict: false, state, merge, _change: change, _diagnostics: None, syncing: None, autosave: None, line_ending: "LF", references: None, ref_selected: 0, ref_focus: cx.focus_handle(), ref_scroll: ScrollHandle::new(), _debug: debug, signature, snip: Snip { offered, active: None, len: 0 }, key_at: Rc::default() };
        this.follow_diagnostics(cx);
        this
    }

    fn toggle_comment(&mut self, _: &ToggleComment, window: &mut Window, cx: &mut Context<Self>) {
        let Some(token) = line_comment(&self.path) else { return };
        self.state.update(cx, |s, cx| {
            let (range, text) = toggle_comment(&s.value(), s.selected_range(), token);
            let start = range.start;
            s.set_selected_range(range, cx);
            s.replace(text.clone(), window, cx);
            s.set_selected_range(start..start + text.len(), cx);
        });
    }

    /// Ctrl+S: formats first when « Formater à l'enregistrement » has the file's language, then writes.
    fn save(&mut self, _: &Save, window: &mut Window, cx: &mut Context<Self>) {
        let on = crate::settings::current(self.project.shell(), cx).format_on_save;
        if !format_group(&self.path).is_some_and(|group| on.iter().any(|g| g == group)) {
            return self.write(window, cx);
        }
        let formatting = self.formatting(window, cx);
        cx.spawn_in(window, async move |this, cx| {
            formatting.await;
            this.update_in(cx, |this, window, cx| this.write(window, cx)).ok();
        })
        .detach();
    }

    fn write(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let saving = self.save_now(cx);
        let path = self.path.clone();
        cx.spawn_in(window, async move |_, cx| {
            if saving.await {
                cx.update(|window, cx| crate::workbench::plugin_document_event("document-saved", &path, window, cx)).ok();
            }
        })
        .detach();
    }

    /// Saves the text (synced to its document first): whether it went through.
    pub fn save_now(&mut self, cx: &mut Context<Self>) -> Task<bool> {
        self.sync_now(cx);
        let Some(doc) = self.doc else { return Task::ready(false) };
        let save = self.project.save(doc);
        cx.spawn(async move |this, cx| {
            let ok = matches!(save.await, Some(Ok(true)));
            // Refused: the file changed meanwhile, the banner says so.
            this.update(cx, |this, cx| {
                if ok {
                    this.dirty = false;
                }
                this.read_conflict(cx);
                cx.notify();
            })
            .ok();
            ok
        })
    }

    fn read_conflict(&mut self, cx: &mut Context<Self>) {
        let conflict = self.doc.and_then(|d| self.project.doc_snapshot(d)).is_some_and(|s| s.conflict);
        if conflict != self.conflict {
            self.conflict = conflict;
            cx.notify();
        }
    }

    /// Its file changed on disk (the watcher), the core's document already told (`Project::disk_changes`): a text
    /// reloaded there is shown (one edit, the cursor kept), unless keys typed meanwhile are not in the document yet.
    pub(crate) fn from_disk(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(snap) = self.doc.and_then(|d| self.project.doc_snapshot(d)) else { return };
        if !snap.dirty && !snap.conflict && self.syncing.is_none() {
            crate::workbench::diff_panel::put(&self.state, &snap.text, window, cx);
            self.dirty = false;
        }
        self.line_ending = snap.line_ending;
        self.conflict = snap.conflict;
        cx.notify();
    }

    /// « Garder ma version » / « Recharger depuis le disque ».
    fn resolve(&mut self, keep_mine: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_now(cx);
        let Some(doc) = self.doc else { return };
        let resolving = self.project.resolve_conflict(doc, keep_mine);
        cx.spawn_in(window, async move |this, cx| {
            let done = resolving.await;
            this.update_in(cx, |this, window, cx| {
                match done {
                    Err(e) => crate::ui::dialog::fail(e, window, cx),
                    Ok(()) if keep_mine => {}
                    Ok(()) => this.from_disk(window, cx),
                }
                this.read_conflict(cx);
                if let Some(s) = this.doc.and_then(|d| this.project.doc_snapshot(d)) {
                    this.dirty = s.dirty;
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// A server's edits of this file, applied as the user's own (Ctrl+Z undoes them).
    /// `text` at the cursor, in place of the selection, as if typed.
    pub fn insert_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.state.update(cx, |s, cx| {
            s.replace(text.to_string(), window, cx);
            s.focus(window, cx);
        });
        self.sync_soon(window, cx);
    }

    pub fn apply_lsp_edits(&mut self, edits: &[lsp_types::TextEdit], window: &mut Window, cx: &mut Context<Self>) {
        let edits = crate::lsp_actions::from_the_end(edits);
        self.state.update(cx, |s, cx| s.apply_lsp_edits(&edits, window, cx));
        self.sync_soon(window, cx);
    }

    /// The text the servers must know before a request, and where the cursor is (LSP position).
    fn ask_params(&mut self, cx: &mut Context<Self>) -> Option<(absinthe_core::document::DocId, serde_json::Value, String, usize)> {
        self.sync_now(cx);
        let doc = self.doc?;
        let s = self.state.read(cx);
        let (text, offset) = (s.value().to_string(), s.cursor());
        let at = s.cursor_position();
        let params = serde_json::json!({ "textDocument": { "uri": absinthe_lsp::uri::path_to_uri(&self.path) }, "position": { "line": at.line, "character": at.character } });
        Some((doc, params, text, offset))
    }

    /// Maj+Alt+F: the formatting of the whole file (`Project::format`), unless the text changed meanwhile.
    // shortcut: a server's failure is not said, until editors have a report line.
    fn format(&mut self, _: &FormatDocument, window: &mut Window, cx: &mut Context<Self>) {
        self.formatting(window, cx).detach();
    }

    fn formatting(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Task<()> {
        let Some((doc, mut params, text, _)) = self.ask_params(cx) else { return Task::ready(()) };
        params["options"] = serde_json::json!({ "tabSize": 2, "insertSpaces": true });
        params.as_object_mut().map(|p| p.remove("position"));
        let asked = self.project.format(doc, &self.path, text.clone(), params);
        cx.spawn_in(window, async move |this, cx| {
            let edits: Vec<lsp_types::TextEdit> = asked.await.into_iter().find_map(|a| serde_json::from_value(a).ok()).unwrap_or_default();
            this.update_in(cx, |this, window, cx| {
                if !edits.is_empty() && this.state.read(cx).value() == text {
                    this.apply_lsp_edits(&edits, window, cx);
                }
            })
            .ok();
        })
    }

    /// F2: the new name asked, the server's edit counted and confirmed, then applied to every file.
    fn rename(&mut self, _: &RenameSymbol, window: &mut Window, cx: &mut Context<Self>) {
        use absinthe_i18n::tr;
        use crate::ui::dialog::{self, Answer, Confirm, Prompt};
        let Some((doc, params, text, offset)) = self.ask_params(cx) else { return };
        let current = word_at(&text, offset);
        if current.is_empty() {
            return dialog::fail(tr!("rename.no_symbol_to_rename_here"), window, cx);
        }
        let asked = dialog::prompt(Prompt { title: tr!("rename.rename").into(), label: Some(tr!("rename.new_name").into()), initial: current.clone(), confirm_label: tr!("rename.rename").into(), ..Default::default() }, window, cx);
        let (project, wb) = (self.project.clone(), crate::workbench::of_window(window, cx));
        window
            .spawn(cx, async move |cx| {
                let Ok(Some(name)) = asked.await else { return };
                let name = name.trim().to_string();
                if name.is_empty() || name == current {
                    return;
                }
                let mut params = params;
                params["newName"] = serde_json::Value::String(name.clone());
                let edit = project.ask(doc, "textDocument/rename", params).await.into_iter().find(|a| !a.is_null());
                let Some(edit) = edit else {
                    cx.update(|window, cx| dialog::fail(format!("{} : {}", tr!("rename.cannot_rename"), tr!("rename.the_server_has_nothing_to")), window, cx)).ok();
                    return;
                };
                let confirmed = cx.update(|window, cx| {
                    let body = tr!("rename.files_that_are_not_open", value = crate::lsp_actions::summary(&edit));
                    dialog::confirm(Confirm { title: tr!("rename.rename_to", current = current.as_str(), name = name.as_str()), body: Some(body), confirm_label: tr!("rename.rename").into(), primary: true, ..Default::default() }, window, cx)
                });
                let Ok(confirmed) = confirmed else { return };
                if confirmed.await == Ok(Answer::Yes) {
                    cx.update(|window, cx| crate::lsp_actions::apply_workspace_edit(&wb, &edit, window, cx)).ok();
                }
            })
            .detach();
    }

    /// Maj+F12 (`findReferences`): every reference of the symbol at the cursor, by file, under the code.
    /// `showSignatureHelp`: the signature of the call around the cursor, in the hover's popover.
    fn signature_help(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let offset = self.state.read(cx).cursor();
        self.signature.set(Some(offset));
        self.state.update(cx, |s, cx| s.show_hover(window, cx));
    }

    /// What opens the signature: `(` and `,` typed in a document a server knows open the signature.
    fn signature_on_typing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let s = self.state.read(cx);
        let offset = s.cursor();
        let typed = offset > 0 && matches!(s.text().slice(offset - 1..offset).to_string().as_str(), "(" | ",");
        if typed && self.has_servers() {
            // After the edit's own follow-ups (the closing `)` the editor adds is a second edit, which closes the popover).
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(std::time::Duration::from_millis(30)).await;
                this.update_in(cx, |this, window, cx| this.signature_help(window, cx)).ok();
            })
            .detach();
        }
    }

    /// The document's language server is there (Slint's preview needs it).
    pub fn has_servers(&self) -> bool {
        self.doc.or(self.shared_doc.get()).is_some_and(|d| self.project.doc_has_servers(d))
    }

    /// `showSlintPreview`: slint-lsp opens its preview window on the document.
    fn slint_preview(&mut self, _: &SlintPreview, window: &mut Window, cx: &mut Context<Self>) {
        use absinthe_i18n::tr;
        let Some(doc) = self.doc.or(self.shared_doc.get()).filter(|d| self.project.doc_has_servers(*d)) else {
            return crate::ui::dialog::fail(tr!("editorPanel.slint_preview_unavailable_no_slint"), window, cx);
        };
        let asked = self.project.ask(doc, "workspace/executeCommand", serde_json::json!({ "command": "slint/showPreview", "arguments": [absinthe_lsp::uri::path_to_uri(&self.path), ""] }));
        cx.spawn_in(window, async move |_, cx| {
            if asked.await.is_empty() {
                cx.update(|window, cx| crate::ui::dialog::fail(tr!("extensions.cannot_preview_slint"), window, cx)).ok();
            }
        })
        .detach();
    }

    fn find_references(&mut self, _: &FindReferences, window: &mut Window, cx: &mut Context<Self>) {
        let Some((doc, mut params, _, _)) = self.ask_params(cx) else { return };
        params["context"] = serde_json::json!({ "includeDeclaration": true });
        let asked = self.project.ask(doc, "textDocument/references", params);
        let (project, wb) = (self.project.clone(), crate::workbench::of_window(window, cx));
        cx.spawn_in(window, async move |this, cx| {
            let locations: Vec<lsp_types::Location> = asked.await.into_iter().find_map(|a| serde_json::from_value(a).ok()).unwrap_or_default();
            let mut by_path: Vec<(PathBuf, Vec<lsp_types::Range>)> = Vec::new();
            for l in locations {
                let Some(p) = absinthe_lsp::uri::uri_to_path(l.uri.as_str()) else { continue };
                match by_path.iter_mut().find(|(q, _)| *q == p) {
                    Some((_, r)) => r.push(l.range),
                    None => by_path.push((p, vec![l.range])),
                }
            }
            // Names under the folder every file shares (the file name alone when there is one file).
            let common = by_path.iter().map(|(p, _)| p.parent().map(Path::to_path_buf).unwrap_or_default()).reduce(|a, b| a.ancestors().find(|x| b.starts_with(x)).map(Path::to_path_buf).unwrap_or_default());
            let mut files = Vec::new();
            for (path, mut ranges) in by_path {
                ranges.sort_by_key(|r| (r.start.line, r.start.character));
                let open = cx.update(|_, cx| wb.upgrade().and_then(|w| w.read(cx).editor_text(&path, cx))).ok().flatten();
                let text = match open {
                    Some(t) => t,
                    None => project.read_text(path.clone()).await.unwrap_or_default(),
                };
                let lines: Vec<&str> = text.split('\n').collect();
                let refs = ranges.into_iter().map(|r| (r, lines.get(r.start.line as usize).map_or(String::new(), |l| l.trim_end_matches('\r').to_string()))).collect();
                let name = common.as_ref().and_then(|c| path.strip_prefix(c).ok()).map_or_else(|| path.display().to_string(), |p| p.display().to_string());
                files.push(RefFile { path, name, refs });
            }
            this.update_in(cx, |this, window, cx| {
                this.references = Some(files);
                this.ref_selected = 0;
                let h = this.ref_focus.clone();
                window.focus(&h, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The reference `i` (in the list's order) shown: in this editor, or its file opened there.
    fn go_reference(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((path, r)) = self.references.as_ref().and_then(|f| f.iter().flat_map(|f| f.refs.iter().map(move |(r, _)| (f.path.clone(), *r))).nth(i)) else { return };
        self.ref_selected = i;
        if path == self.path {
            self.goto(r.start.line, r.start.character, window, cx);
            let h = self.state.read(cx).focus_handle(cx);
            window.focus(&h, cx);
        } else {
            crate::workbench::of_window(window, cx).update(cx, |w, cx| w.open(path, Some((r.start.line, r.start.character)), window, cx)).ok();
        }
        cx.notify();
    }

    /// The references' list (`cm-lsp-reference-panel`): mono, 120 px at most, the file names bold, the line numbers
    /// dimmed, the selected row tinted; arrows, Entrée and Échap.
    fn references_panel(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let files = self.references.as_ref()?;
        let theme = cx.theme();
        let t = crate::style::tokens(cx);
        let total: usize = files.iter().map(|f| f.refs.len()).sum();
        let mut rows: Vec<AnyElement> = Vec::new();
        if files.is_empty() {
            rows.push(div().child(absinthe_i18n::tr!("references.no_reference_found")).into_any_element());
        }
        let mut i = 0;
        for f in files {
            rows.push(div().font_weight(FontWeight::BOLD).child(f.name.clone()).into_any_element());
            for (r, text) in &f.refs {
                let at = |c: u32| crate::lsp_actions::offset_at(text, 0, c);
                let (s, e) = (at(r.start.character), if r.end.line == r.start.line { at(r.end.character) } else { text.len() });
                let before: String = text[..s].chars().rev().take(50).collect::<Vec<_>>().into_iter().rev().collect::<String>().trim_start().to_string();
                let after: String = text[e.max(s)..].chars().take(100).collect();
                let n = i;
                rows.push(
                    h_flex()
                        .id(("ref", i))
                        .whitespace_nowrap()
                        .when(i == self.ref_selected, |s| s.bg(t.accent_muted))
                        .child(div().opacity(0.7).child(format!("{:>6}", format!("{}: ", r.start.line + 1))))
                        .child(before)
                        .child(div().font_weight(FontWeight::BOLD).child(text[s..e.max(s)].to_string()))
                        .child(after)
                        .on_click(cx.listener(move |this, _, window, cx| this.go_reference(n, window, cx)))
                        .into_any_element(),
                );
                i += 1;
            }
        }
        Some(
            div()
                .id("references")
                .track_focus(&self.ref_focus)
                .flex_shrink_0()
                .max_h(px(120.))
                .overflow_y_scroll()
                .track_scroll(&self.ref_scroll)
                .border_t_1()
                .border_color(theme.border)
                .bg(t.surface_raised)
                .px(px(6.))
                .py(px(3.))
                .font_family("JetBrains Mono")
                .text_size(px(12.5))
                .text_color(theme.foreground)
                .on_key_down(cx.listener(move |this, e: &KeyDownEvent, window, cx| {
                    match e.keystroke.key.as_str() {
                        "escape" => {
                            this.references = None;
                            let h = this.state.read(cx).focus_handle(cx);
                            window.focus(&h, cx);
                        }
                        "down" if total > 0 => this.ref_selected = (this.ref_selected + 1) % total,
                        "up" if total > 0 => this.ref_selected = (this.ref_selected + total - 1) % total,
                        "enter" => this.go_reference(this.ref_selected, window, cx),
                        _ => return,
                    }
                    cx.stop_propagation();
                    cx.notify();
                }))
                .children(rows),
        )
    }

    /// The whole text replaced by `text`, one edit the editor can undo (a diff's « Rejeter le bloc »).
    pub fn set_text(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        self.state.update(cx, |s, cx| {
            let end = s.value().len();
            s.set_selected_range(0..end, cx);
            s.replace(text, window, cx);
        });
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
        let references = self.references_panel(cx);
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
            .on_action(cx.listener(Self::toggle_comment))
            .on_action(cx.listener(Self::format))
            .on_action(cx.listener(Self::rename))
            .on_action(cx.listener(Self::find_references))
            .on_action(cx.listener(Self::slint_preview))
            .on_action(cx.listener(|this, _: &SignatureHelp, window, cx| this.signature_help(window, cx)))
            .on_action(cx.listener(|this, _: &ToggleBreakpoint, _, cx| {
                let line = this.state.read(cx).cursor_position().line + 1;
                crate::debug::toggle(&this.project, &this.path, line);
            }))
            // A click in the breakpoints' column (the gutter's outer 17 px) adds or removes the line's breakpoint.
            .capture_any_mouse_down(cx.listener(|this, e: &MouseDownEvent, window, cx| {
                if e.button != MouseButton::Left && e.button != MouseButton::Right {
                    return;
                }
                let s = this.state.read(cx);
                let left = s.input_bounds().origin.x;
                if s.line_number_width() > px(0.) && e.position.x >= left && e.position.x < left + px(GUTTER_ICONS) && s.input_bounds().contains(&e.position) {
                    let (offset, _) = s.index_for_mouse_position(e.position);
                    let line = gpui_kit::base::input::RopeExt::offset_to_point(s.text(), offset).row as u32 + 1;
                    if e.button == MouseButton::Left {
                        crate::debug::toggle(&this.project, &this.path, line);
                    } else {
                        crate::ui::menu::show(breakpoint_menu(&this.project, &this.path, line), e.position, false, window, cx);
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                }
            }))
            .capture_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                if this.snip.active.is_none() {
                    return;
                }
                let k = &e.keystroke;
                if k.key == "tab" && !k.modifiers.shift && !k.modifiers.control && !k.modifiers.alt {
                    this.snippet_next(cx);
                    window.prevent_default();
                    cx.stop_propagation();
                } else if k.key == "escape" {
                    this.snip.active = None;
                }
            }))
            .when(typing_probe().is_some(), |d| {
                let key_at = self.key_at.clone();
                d.capture_key_down(cx.listener(move |_, _: &KeyDownEvent, _, cx| {
                    key_at.set(Some(std::time::Instant::now()));
                    cx.notify();
                }))
            })
            .when(self.conflict, |s| {
                use crate::ui::{button, Variant};
                use absinthe_i18n::tr;
                s.child(
                    div().m_2().flex_shrink_0().child(
                        crate::ui::banner(tr!("editorPanel.the_file_changed_on_disk"), cx).child(
                            h_flex()
                                .gap_2()
                                .child(button("keep-mine", tr!("editorPanel.keep_my_version"), Variant::Secondary, true, cx).on_click(cx.listener(|this, _, window, cx| this.resolve(true, window, cx))))
                                .child(button("reload-disk", tr!("editorPanel.reload_from_disk"), Variant::Secondary, true, cx).on_click(cx.listener(|this, _, window, cx| this.resolve(false, window, cx)))),
                        ),
                    ),
                )
            })
            .child(crumbs)
            // cmTheme: 12.5 px on 21 px rows (`--absinthe-code-line`); numbers 12 px left, 16 px right, 44 px at least.
            .child(div().relative().flex().flex_col().flex_1().min_h_0().overflow_hidden().child(
                Editor::new(&self.state)
                    // The editor's menu, drawn by the app instead of gpui-base's.
                    .context_menu({
                        let me = cx.weak_entity();
                        move |empty, window, cx| {
                            if let Some(p) = me.upgrade() {
                                let items = p.read(cx).menu_items(window, cx);
                                crate::ui::menu::show(items, window.mouse_position(), false, window, cx);
                            }
                            empty
                        }
                    })
                    .appearance(false)
                    .flex_1()
                    .min_h_0()
                    .text_size(px(12.5))
                    .line_height(px(21.))
                    .gutter_style(GutterStyle::default().with_gap(px(27.)).with_line_number_leading(px(41. - GUTTER_ICONS), px(57. - GUTTER_ICONS))),
            )
            .when(!self.merge.is_empty(), |d| {
                let me = cx.weak_entity();
                d.child(conflicts::actions(&self.merge, &self.state, move |from, which, window, cx| drop(me.update(cx, |p, cx| p.keep(from, which, window, cx)))))
            }))
            .children(references)
            // Painted after the editor: the frame that shows the key is drawn.
            .when(typing_probe().is_some(), |d| {
                let key_at = self.key_at.clone();
                d.child(canvas(|_, _, _| (), move |_, _, _, _| {
                    if let Some(at) = key_at.take() {
                        probe_write("key", at);
                    }
                }).size_0())
            })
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
    /// The file-type badge (18 px, mono 10 px semibold, its color), then the name; the unsaved dot is the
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

#[cfg(test)]
mod tests {
    // Not `super::*`: it brings GPUI's own `test` attribute.
    use super::toggle_comment;

    #[test]
    fn lines_are_commented_at_their_smallest_indent_then_uncommented() {
        let text = "fn a() {\r\n    let x = 1;\r\n\r\n  y();\r\n}";
        // From inside line 2 to the start of line 5: lines 2 to 4.
        let sel = text.find("x").unwrap()..text.find("}").unwrap();
        let (range, out) = toggle_comment(text, sel, "//");
        assert_eq!(out, "  //   let x = 1;\r\n\r\n  // y();");
        let again = format!("{}{out}{}", &text[..range.start], &text[range.end..]);
        let (r2, back) = toggle_comment(&again, range.start..range.start + out.len(), "//");
        assert_eq!(format!("{}{back}{}", &again[..r2.start], &again[r2.end..]), text);
        // A caret: its line only.
        assert_eq!(toggle_comment("a\nb\nc", 2..2, "#"), (2..3, "# b".to_string()));
    }
}
