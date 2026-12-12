//! What the editor asks the language servers (completion, hover, go to definition), through the core's supervisor.
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use absinthe_core::document::DocId;
use anyhow::Result;
use gpui_kit::base::input::RopeExt as _;
use gpui_kit::*;
use lsp_types::{CompletionContext, CompletionItem, CompletionResponse, Hover, LocationLink};
use gpui_kit::base::input::Rope;
use serde_json::{json, Value};

use crate::shell::Project;

/// The document an editor shows, once the core has it (a restored editor waits for its file).
pub type SharedDoc = Rc<Cell<Option<DocId>>>;

pub struct Servers {
    pub project: Project,
    pub path: PathBuf,
    pub doc: SharedDoc,
    /// The offset where the signature help was asked (`EditorPanel::signature_help`): the hover request made there
    /// answers with the signature instead.
    pub signature: Rc<Cell<Option<usize>>>,
    /// The snippets of the last completion list (`EditorPanel` finds their tab stops once one is inserted).
    pub offered: Rc<std::cell::RefCell<Vec<Offered>>>,
}

/// A snippet offered in the completion list: its expansion, and by how much it makes the text grow (the typed prefix is replaced).
pub struct Offered {
    pub expansion: crate::plugins::Expansion,
    pub grows: isize,
}

impl Servers {
    /// The answers of the servers to a request at `offset`, or none when the document is not known yet.
    fn ask(&self, method: &'static str, text: &Rope, offset: usize, extra: Value, cx: &mut App) -> Task<Vec<Value>> {
        let Some(doc) = self.doc.get() else { return Task::ready(Vec::new()) };
        // The editor asks while it is still applying the edit that triggered the request: the servers must know that text first
        // (a no-op when the core already has it).
        self.project.set_text(doc, &text.to_string());
        let at = text.offset_to_position(offset);
        let mut params = json!({ "textDocument": { "uri": absinthe_lsp::uri::path_to_uri(&self.path) }, "position": { "line": at.line, "character": at.character } });
        if let (Some(p), Some(e)) = (params.as_object_mut(), extra.as_object()) {
            p.extend(e.clone());
        }
        let answers = self.project.ask(doc, method, params);
        cx.background_spawn(answers)
    }
}

/// The identifier ending at byte `offset` of `text`.
fn word_before(text: &str, offset: usize) -> String {
    let head = text.get(..offset).unwrap_or_default();
    let start = head.char_indices().rev().take_while(|(_, c)| c.is_alphanumeric() || *c == '_' || *c == '$').last().map_or(head.len(), |(i, _)| i);
    head[start..].to_string()
}

/// How well `candidate` matches what was typed: 0 a prefix, 1 a prefix up to case, 2 the letters in order; `None` no match.
/// An empty word matches everything.
fn match_rank(word: &str, candidate: &str) -> Option<u8> {
    if word.is_empty() || candidate.starts_with(word) {
        return Some(0);
    }
    let (w, c) = (word.to_lowercase(), candidate.to_lowercase());
    if c.starts_with(&w) {
        return Some(1);
    }
    let mut rest = c.chars();
    w.chars().all(|ch| rest.any(|x| x == ch)).then_some(2)
}

impl gpui_kit::base::input::CompletionProvider for Servers {
    fn completions(&self, text: &Rope, offset: usize, trigger: CompletionContext, _: &mut Window, cx: &mut App) -> Task<Result<CompletionResponse>> {
        // The word being typed: the servers return what is in scope and leave the filtering to the client.
        let word = word_before(&text.to_string(), offset);
        let context = serde_json::to_value(&trigger).unwrap_or(Value::Null);
        let answers = self.ask("textDocument/completion", text, offset, json!({ "context": context }), cx);
        // The plugins' snippets for this language, from their prefix.
        let start = text.offset_to_position(offset - word.len());
        let range = lsp_types::Range::new(start, text.offset_to_position(offset));
        let mut offered = Vec::new();
        let snippets: Vec<CompletionItem> = crate::plugins::snippets_for(&crate::plugins::language_id(&self.path))
            .filter(|s| !word.is_empty() && match_rank(&word, &s.prefix).is_some())
            .map(|s| {
                let expansion = crate::plugins::snippet_expand(&s.body);
                let item = CompletionItem {
                    label: s.prefix.clone(),
                    detail: Some(s.description.clone()),
                    kind: Some(lsp_types::CompletionItemKind::SNIPPET),
                    text_edit: Some(lsp_types::CompletionTextEdit::Edit(lsp_types::TextEdit { range, new_text: expansion.text.clone() })),
                    ..Default::default()
                };
                offered.push(Offered { grows: expansion.text.len() as isize - word.len() as isize, expansion });
                item
            })
            .collect();
        *self.offered.borrow_mut() = offered;
        cx.background_spawn(async move {
            // The servers' lists are one list, the first server's items first (the priority order of the core).
            let mut items: Vec<CompletionItem> = snippets;
            let mut incomplete = false;
            for a in answers.await {
                let list = match serde_json::from_value::<CompletionResponse>(a) {
                    Ok(CompletionResponse::Array(list)) => list,
                    Ok(CompletionResponse::List(l)) => {
                        incomplete |= l.is_incomplete;
                        l.items
                    }
                    Err(_) => continue,
                };
                // The menu keeps the order it is given: the best match first, then the server's own ranking (`sortText`, else the label).
                let mut ranked: Vec<(u8, CompletionItem)> = list.into_iter().filter_map(|i| Some((match_rank(&word, i.filter_text.as_deref().unwrap_or(&i.label))?, i))).collect();
                ranked.sort_by(|(ra, a), (rb, b)| ra.cmp(rb).then_with(|| a.sort_text.as_deref().unwrap_or(&a.label).cmp(b.sort_text.as_deref().unwrap_or(&b.label))));
                items.extend(ranked.into_iter().map(|(_, i)| i));
            }
            Ok(CompletionResponse::List(lsp_types::CompletionList { is_incomplete: incomplete, items }))
        })
    }

    fn is_completion_trigger(&self, _: usize, new_text: &str, _: &mut App) -> bool {
        // A word character or one of the characters servers commonly trigger on (`.`, `::`, `->`, `<`, `/`, quotes, `@`, `#`).
        new_text.chars().last().is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | ':' | '>' | '<' | '/' | '"' | '\'' | '@' | '#'))
    }
}

impl gpui_kit::base::input::HoverProvider for Servers {
    fn hover(&self, text: &Rope, offset: usize, _: &mut Window, cx: &mut App) -> Task<Result<Option<Hover>>> {
        if self.signature.take() == Some(offset) {
            let answers = self.ask("textDocument/signatureHelp", text, offset, json!({}), cx);
            return cx.background_spawn(async move { Ok(answers.await.into_iter().find_map(|a| serde_json::from_value::<lsp_types::SignatureHelp>(a).ok()).and_then(signature_markdown)) });
        }
        let answers = self.ask("textDocument/hover", text, offset, json!({}), cx);
        cx.background_spawn(async move { Ok(answers.await.into_iter().find_map(|a| serde_json::from_value::<Hover>(a).ok())) })
    }
}

impl gpui_kit::base::input::DefinitionProvider for Servers {
    fn definitions(&self, text: &Rope, offset: usize, _: &mut Window, cx: &mut App) -> Task<Result<Vec<LocationLink>>> {
        let answers = self.ask("textDocument/definition", text, offset, json!({}), cx);
        cx.background_spawn(async move {
            // A location, a list of them, or a list of links: all as links.
            let mut out = Vec::new();
            for a in answers.await {
                let list = if a.is_array() { a } else { json!([a]) };
                for v in list.as_array().cloned().unwrap_or_default() {
                    if let Ok(l) = serde_json::from_value::<LocationLink>(v.clone()) {
                        out.push(l);
                    } else if let Ok(l) = serde_json::from_value::<lsp_types::Location>(v) {
                        out.push(LocationLink { origin_selection_range: None, target_uri: l.uri, target_range: l.range, target_selection_range: l.range });
                    }
                }
            }
            Ok(out)
        })
    }
}

/// `\`-escapes what Markdown would read as markup.
fn escape_markdown(s: &str) -> String {
    s.chars().fold(String::new(), |mut out, c| {
        if "\\`*_{}[]<>()#+-.!|~".contains(c) {
            out.push('\\');
        }
        out.push(c);
        out
    })
}

/// The signature as a hover: the active signature with its active parameter in bold, then its
/// documentation (`n/m` when there are several signatures).
fn signature_markdown(help: lsp_types::SignatureHelp) -> Option<Hover> {
    use lsp_types::{Documentation, HoverContents, MarkupContent, MarkupKind, ParameterLabel};
    let i = help.active_signature.unwrap_or(0) as usize;
    let sig = help.signatures.get(i).or(help.signatures.first())?;
    let active = sig.active_parameter.or(help.active_parameter).map(|p| p as usize);
    let range = active.and_then(|a| sig.parameters.as_ref()?.get(a)).and_then(|p| match &p.label {
        ParameterLabel::LabelOffsets([a, b]) => {
            // UTF-16 offsets into the label.
            let byte = |u: u32| sig.label.char_indices().scan(0u32, |n, (b, c)| { let at = *n; *n += c.len_utf16() as u32; Some((b, at)) }).find(|(_, at)| *at >= u).map_or(sig.label.len(), |(b, _)| b);
            Some(byte(*a)..byte(*b))
        }
        ParameterLabel::Simple(name) => sig.label.find(name.as_str()).map(|s| s..s + name.len()),
    });
    let mut md = match range {
        Some(r) if r.start < r.end => format!("{}**{}**{}", escape_markdown(&sig.label[..r.start]), escape_markdown(&sig.label[r.clone()]), escape_markdown(&sig.label[r.end..])),
        _ => escape_markdown(&sig.label),
    };
    if help.signatures.len() > 1 {
        md = format!("{md}  \n{}/{}", i + 1, help.signatures.len());
    }
    let doc = |d: &Documentation| match d {
        Documentation::String(s) => s.clone(),
        Documentation::MarkupContent(m) => m.value.clone(),
    };
    if let Some(d) = sig.documentation.as_ref().map(doc).filter(|d| !d.trim().is_empty()) {
        md = format!("{md}\n\n{d}");
    }
    Some(Hover { contents: HoverContents::Markup(MarkupContent { kind: MarkupKind::Markdown, value: md }), range: None })
}

/// The diagnostics touching `range` (LSP positions), sent with a code action request: the corrections are theirs.
fn touching(list: Vec<Value>, start: lsp_types::Position, end: lsp_types::Position) -> Vec<Value> {
    let pos = |v: &Value| (v["line"].as_u64().unwrap_or(0) as u32, v["character"].as_u64().unwrap_or(0) as u32);
    list.into_iter()
        .filter(|d| {
            let (s, e) = (pos(&d["range"]["start"]), pos(&d["range"]["end"]));
            s <= (end.line, end.character) && e >= (start.line, start.character)
        })
        .collect()
}

/// Alt+Entrée: the corrections of the servers at the cursor or the selection, in the editor's menu.
// shortcut: the editor's own menu, no light bulb under the diagnostic, and without the registry's quick actions,
// until the editor draws widgets under a line.
impl gpui_kit::base::input::CodeActionProvider for Servers {
    fn id(&self) -> SharedString {
        "servers".into()
    }

    fn code_actions(&self, state: Entity<gpui_kit::component::input::EditorState>, range: std::ops::Range<usize>, _: &mut Window, cx: &mut App) -> Task<Result<Vec<lsp_types::CodeAction>>> {
        let text = state.read(cx).text().clone();
        let (start, end) = (text.offset_to_position(range.start), text.offset_to_position(range.end));
        // Every server gets the file's diagnostics touching the range.
        let diagnostics = touching(self.project.diagnostics_of(&self.path), start, end);
        let extra = json!({ "range": { "start": start, "end": end }, "context": { "diagnostics": diagnostics, "triggerKind": 1 } });
        let answers = self.ask("textDocument/codeAction", &text, range.start, extra, cx);
        cx.background_spawn(async move {
            let mut out: Vec<lsp_types::CodeAction> = Vec::new();
            for a in answers.await {
                for v in a.as_array().cloned().unwrap_or_default() {
                    match serde_json::from_value::<lsp_types::CodeActionOrCommand>(v) {
                        Ok(lsp_types::CodeActionOrCommand::CodeAction(c)) if c.disabled.is_none() => out.push(c),
                        Ok(lsp_types::CodeActionOrCommand::Command(c)) => out.push(lsp_types::CodeAction { title: c.title.clone(), command: Some(c), ..Default::default() }),
                        _ => {}
                    }
                }
            }
            // The preferred correction first.
            out.sort_by_key(|c| !c.is_preferred.unwrap_or(false));
            Ok(out)
        })
    }

    fn perform_code_action(&self, state: Entity<gpui_kit::component::input::EditorState>, action: lsp_types::CodeAction, _: bool, window: &mut Window, cx: &mut App) -> Task<Result<()>> {
        let wb = crate::workbench::of_window(window, cx);
        let _ = state;
        // An action without its edit is resolved first (rust-analyzer sends them lazily).
        // shortcut: asked of every server of the file (the one that made it answers).
        let resolving = match (action.edit.is_none() && action.data.is_some(), self.doc.get()) {
            (true, Some(doc)) => Some(cx.background_spawn(self.project.ask(doc, "codeAction/resolve", serde_json::to_value(&action).unwrap_or_default()))),
            _ => None,
        };
        let (project, doc) = (self.project.clone(), self.doc.get());
        window.spawn(cx, async move |cx| {
            let action = match resolving {
                Some(r) => r.await.into_iter().find_map(|v| serde_json::from_value::<lsp_types::CodeAction>(v).ok()).unwrap_or(action),
                None => action,
            };
            if let Some(edit) = action.edit.as_ref().and_then(|e| serde_json::to_value(e).ok()) {
                cx.update(|window, cx| crate::lsp_actions::apply_workspace_edit(&wb, &edit, window, cx))?;
            }
            // shortcut: the command runs on the servers, but a `workspace/applyEdit` they send back is refused (the shell
            // installs no edit handler yet); most corrections carry their edit.
            if let (Some(c), Some(doc)) = (action.command, doc) {
                project.ask(doc, "workspace/executeCommand", json!({ "command": c.command, "arguments": c.arguments.unwrap_or_default() })).await;
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{match_rank, signature_markdown, word_before};

    #[test]
    fn the_active_parameter_is_bold() {
        let help: lsp_types::SignatureHelp = serde_json::from_value(serde_json::json!({
            "signatures": [{ "label": "fn add(a: i32, b: i32)", "parameters": [{ "label": [7, 13] }, { "label": "b: i32" }] }],
            "activeParameter": 1
        }))
        .unwrap();
        let lsp_types::HoverContents::Markup(m) = signature_markdown(help).unwrap().contents else { panic!() };
        assert_eq!(m.value, "fn add\\(a: i32, **b: i32**\\)");
    }

    #[test]
    fn the_typed_word_filters_and_ranks_the_items() {
        assert_eq!(word_before("fn main() {\n    pri", 19), "pri");
        assert_eq!(word_before("let x = a.b", 11), "b");
        assert_eq!(word_before("x", 0), "");
        assert_eq!(match_rank("pri", "println!"), Some(0));
        assert_eq!(match_rank("Pri", "println!"), Some(1));
        assert_eq!(match_rank("pln", "println!"), Some(2));
        assert_eq!(match_rank("pri", "None"), None);
        assert_eq!(match_rank("", "None"), Some(0));
    }
}
