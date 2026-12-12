//! `WorkspaceEdit`s applied by the core (rename, code actions, `workspace/applyEdit`): the library
//! ignores `documentChanges` and files that are not open, so the core applies them to its documents.
//! Everything is validated before anything is written: an edit applies whole or not at all.

use absinthe_i18n::tr;
use std::fmt;

use absinthe_core::changeset::Rope;
use serde_json::{json, Value};

use crate::uri::normalize_uri;

#[derive(Debug, PartialEq)]
pub enum EditError {
    Malformed(&'static str),
    /// Two edits of one file touch the same text.
    Overlap,
    /// The server worked on another version of this document (URI).
    Stale(String),
    /// Creating, renaming or deleting files (`kind`): the core does not announce it.
    Unsupported(String),
}

impl fmt::Display for EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EditError::Malformed(what) => write!(f, "{}", tr!("rs.lsp.edit.unreadable_change", what = what)),
            EditError::Overlap => f.write_str(tr!("rs.lsp.edit.changes_overlap")),
            EditError::Stale(uri) => write!(f, "{}", tr!("rs.lsp.edit.changed_since_the_request_nothing", uri = uri)),
            EditError::Unsupported(kind) => write!(f, "{}", tr!("rs.lsp.edit.unsupported_file_operation", kind = kind)),
        }
    }
}

/// UTF-16 offset of an LSP position. As in VS Code, a character past the end of its line means the end
/// of the line, and a line past the end of the text the end of the text.
fn offset(rope: &Rope, pos: &Value) -> Result<usize, EditError> {
    let n = |k: &str| pos.get(k).and_then(Value::as_u64).map(|v| v as usize).ok_or(EditError::Malformed("position"));
    let (line, character) = (n("line")?, n("character")?);
    if line >= rope.len_lines() {
        return Ok(rope.len_utf16_cu());
    }
    let text = rope.line(line);
    let newline = text.len_chars() > 0 && text.char(text.len_chars() - 1) == '\n';
    let len = text.len_utf16_cu() - usize::from(newline);
    Ok(rope.char_to_utf16_cu(rope.line_to_char(line)) + character.min(len))
}

/// LSP `TextEdit`s (UTF-16, all relative to `rope`) → one change set (`absinthe_core::changeset`). Edits are sorted;
/// inserts at the same place keep their order; overlapping edits are refused.
pub fn text_edits_to_changeset(rope: &Rope, edits: &[Value]) -> Result<Value, EditError> {
    let mut spans = edits
        .iter()
        .map(|e| {
            let from = offset(rope, e.pointer("/range/start").ok_or(EditError::Malformed("range"))?)?;
            let to = offset(rope, e.pointer("/range/end").ok_or(EditError::Malformed("range"))?)?;
            let text = e.get("newText").and_then(Value::as_str).ok_or(EditError::Malformed("newText"))?;
            if to < from {
                return Err(EditError::Malformed("range"));
            }
            // Documents hold `\n` only (line endings are restored on save).
            Ok((from, to, text.replace("\r\n", "\n")))
        })
        .collect::<Result<Vec<_>, _>>()?;
    spans.sort_by_key(|&(from, to, _)| (from, to));
    let mut sections = Vec::new();
    // The replacement being built: consecutive edits (inserts at one place) become one section.
    let mut current: Option<(usize, String)> = None;
    let flush = |sections: &mut Vec<Value>, current: &mut Option<(usize, String)>| {
        if let Some((len, text)) = current.take() {
            let mut replace = vec![json!(len)];
            replace.extend(text.split('\n').map(Value::from));
            sections.push(Value::Array(replace));
        }
    };
    let mut pos = 0;
    for (from, to, text) in spans {
        if from < pos {
            return Err(EditError::Overlap);
        }
        if from > pos {
            flush(&mut sections, &mut current);
            sections.push(json!(from - pos));
        }
        let c = current.get_or_insert_with(Default::default);
        c.0 += to - from;
        c.1 += &text;
        pos = to;
    }
    flush(&mut sections, &mut current);
    if rope.len_utf16_cu() > pos {
        sections.push(json!(rope.len_utf16_cu() - pos));
    }
    Ok(Value::Array(sections))
}

/// The text edits of a `WorkspaceEdit`, per file (URI in the core's spelling), in order; a file may come
/// back more than once (`documentChanges` edit it in sequence). `documentChanges` are preferred over
/// `changes` when both are given (LSP). `versions(uri)`: the version of the open document. Refused as a
/// whole: a document whose version is not the one the server saw, and file creations, renames, deletions.
pub fn plan_workspace_edit(edit: &Value, versions: impl Fn(&str) -> Option<u64>) -> Result<Vec<(String, Vec<Value>)>, EditError> {
    if let Some(changes) = edit.get("documentChanges").and_then(Value::as_array) {
        return changes
            .iter()
            .map(|c| {
                if let Some(kind) = c.get("kind").and_then(Value::as_str) {
                    return Err(EditError::Unsupported(kind.to_string()));
                }
                let uri = normalize_uri(c.pointer("/textDocument/uri").and_then(Value::as_str).ok_or(EditError::Malformed("textDocument"))?);
                // `null`: the server did not track the version (a file that is not open).
                if let Some(v) = c.pointer("/textDocument/version").and_then(Value::as_u64)
                    && versions(&uri) != Some(v)
                {
                    return Err(EditError::Stale(uri));
                }
                let edits = c.get("edits").and_then(Value::as_array).ok_or(EditError::Malformed("edits"))?;
                Ok((uri, edits.clone()))
            })
            .collect();
    }
    match edit.get("changes") {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Object(by_uri)) => by_uri
            .iter()
            .map(|(uri, edits)| Ok((normalize_uri(uri), edits.as_array().ok_or(EditError::Malformed("changes"))?.clone())))
            .collect(),
        Some(_) => Err(EditError::Malformed("changes")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use absinthe_core::changeset::apply;

    fn edit(sl: u64, sc: u64, el: u64, ec: u64, text: &str) -> Value {
        json!({ "range": { "start": { "line": sl, "character": sc }, "end": { "line": el, "character": ec } }, "newText": text })
    }

    fn applied(text: &str, edits: &[Value]) -> String {
        let mut rope = Rope::from_str(text);
        let cs = text_edits_to_changeset(&rope, edits).unwrap();
        apply(&mut rope, &cs).unwrap();
        rope.to_string()
    }

    #[test]
    fn text_edits_become_one_changeset() {
        let text = "fn ancien() {}\nfn main() { ancien(); }\n";
        // Given out of order, as servers do; positions are UTF-16.
        let edits = [edit(1, 12, 1, 18, "nouveau"), edit(0, 3, 0, 9, "nouveau")];
        let cs = text_edits_to_changeset(&Rope::from_str(text), &edits).unwrap();
        assert_eq!(cs, json!([3, [6, "nouveau"], 18, [6, "nouveau"], 6]));
        assert_eq!(applied(text, &edits), "fn nouveau() {}\nfn main() { nouveau(); }\n");
        // UTF-16: « 😀 » counts for 2; `\r\n` from the server becomes `\n`; inserts at one place keep their order.
        assert_eq!(applied("a😀b\n", &[edit(0, 3, 0, 4, "B"), edit(1, 0, 1, 0, "x\r\n"), edit(1, 0, 1, 0, "y")]), "a😀B\nx\ny");
        // Past the end of a line or of the text: clamped, as in VS Code (whole-document formatting edits).
        assert_eq!(applied("ab\ncd", &[edit(0, 0, 9, 0, "tout")]), "tout");
        assert_eq!(applied("ab\ncd", &[edit(0, 99, 0, 99, "!")]), "ab!\ncd");
        assert_eq!(text_edits_to_changeset(&Rope::from_str("ab"), &[]).unwrap(), json!([2]));
    }

    #[test]
    fn overlapping_edits_are_refused() {
        let rope = Rope::from_str("abcdef");
        assert_eq!(text_edits_to_changeset(&rope, &[edit(0, 1, 0, 4, "x"), edit(0, 3, 0, 5, "y")]), Err(EditError::Overlap));
        // Touching is not overlapping, and an insert at the start of a replaced range comes first.
        assert_eq!(applied("abcdef", &[edit(0, 3, 0, 5, "Y"), edit(0, 1, 0, 3, "X"), edit(0, 1, 0, 1, "_")]), "a_XYf");
        assert!(matches!(text_edits_to_changeset(&rope, &[json!({ "range": {} })]), Err(EditError::Malformed(_))));
    }

    #[test]
    fn workspace_edit_with_stale_version_is_refused() {
        let a = "file:///p/a.rs";
        let b = "file:///p/b.rs";
        let doc_edit = |uri: &str, version: Value| json!({ "textDocument": { "uri": uri, "version": version }, "edits": [edit(0, 0, 0, 0, "x")] });
        let versions = |uri: &str| match uri {
            "file:///p/a.rs" => Some(4),
            "file:///p/b.rs" => Some(7),
            _ => None,
        };
        let ok = json!({ "documentChanges": [doc_edit(a, json!(4)), doc_edit(b, json!(7))] });
        assert_eq!(plan_workspace_edit(&ok, versions).unwrap().len(), 2);
        // One file out of date: nothing is planned, not even the up-to-date one.
        let stale = json!({ "documentChanges": [doc_edit(a, json!(4)), doc_edit(b, json!(6))] });
        assert_eq!(plan_workspace_edit(&stale, versions), Err(EditError::Stale(b.into())));
        // A version for a document the core does not have open is stale too; `null` is not checked.
        assert_eq!(plan_workspace_edit(&json!({ "documentChanges": [doc_edit("file:///p/c.rs", json!(1))] }), versions), Err(EditError::Stale("file:///p/c.rs".into())));
        assert!(plan_workspace_edit(&json!({ "documentChanges": [doc_edit("file:///p/c.rs", Value::Null)] }), versions).is_ok());
        // File operations are refused as a whole.
        let create = json!({ "documentChanges": [doc_edit(a, json!(4)), { "kind": "create", "uri": "file:///p/new.rs" }] });
        assert_eq!(plan_workspace_edit(&create, versions), Err(EditError::Unsupported("create".into())));
    }

    #[test]
    fn changes_and_document_changes_are_both_read() {
        let e = edit(0, 0, 0, 1, "X");
        // Servers spell Windows URIs their own way: the plan uses the core's.
        let theirs = if cfg!(windows) { "file:///d%3A/p/a.rs" } else { "file:///p/a.rs" };
        let ours = normalize_uri(theirs);
        let changes = json!({ "changes": { theirs: [e] } });
        assert_eq!(plan_workspace_edit(&changes, |_| None).unwrap(), vec![(ours.clone(), vec![e.clone()])]);
        let document_changes = json!({ "documentChanges": [{ "textDocument": { "uri": theirs, "version": null }, "edits": [e, e] }] });
        assert_eq!(plan_workspace_edit(&document_changes, |_| None).unwrap(), vec![(ours.clone(), vec![e.clone(), e.clone()])]);
        // Both given: `documentChanges` wins (LSP), the edits are not applied twice.
        let both = json!({ "changes": { theirs: [e] }, "documentChanges": [{ "textDocument": { "uri": theirs, "version": null }, "edits": [e] }] });
        assert_eq!(plan_workspace_edit(&both, |_| None).unwrap(), vec![(ours, vec![e])]);
        assert_eq!(plan_workspace_edit(&json!({}), |_| None).unwrap(), vec![]);
    }
}
