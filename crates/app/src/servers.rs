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
        cx.background_spawn(async move {
            // The servers' lists are one list, the first server's items first (the priority order of the core).
            let mut items: Vec<CompletionItem> = Vec::new();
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

#[cfg(test)]
mod tests {
    use super::{match_rank, word_before};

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
