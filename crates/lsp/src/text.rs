//! CodeMirror change sets → LSP incremental changes. Positions are UTF-16 (`@codemirror/lsp-client` and
//! the LSP default): `line` from the rope, `character` = UTF-16 units from the line start.

use absinthe_core::changeset::{apply_with, ChangeError, Rope};
use serde_json::{json, Value};

/// LSP position of UTF-16 offset `cu` in `rope`.
pub fn position(rope: &Rope, cu: usize) -> Value {
    let ch = rope.utf16_cu_to_char(cu);
    let line = rope.char_to_line(ch);
    let line_start = rope.char_to_utf16_cu(rope.line_to_char(line));
    json!({ "line": line, "character": cu - line_start })
}

/// Applies `changes` to `rope` and returns the `TextDocumentContentChangeEvent`s that do the same on
/// the server, in order (each relative to the text left by the previous one).
pub fn content_changes(rope: &mut Rope, changes: &Value) -> Result<Vec<Value>, ChangeError> {
    let mut events = Vec::new();
    apply_with(rope, changes, |r, from, to, text| {
        events.push(json!({ "range": { "start": position(r, from), "end": position(r, to) }, "text": text }));
    })?;
    Ok(events)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn range(sl: u64, sc: u64, el: u64, ec: u64, text: &str) -> Value {
        json!({ "range": { "start": { "line": sl, "character": sc }, "end": { "line": el, "character": ec } }, "text": text })
    }

    #[test]
    fn insert_and_delete_become_lsp_ranges() {
        let mut r = Rope::from_str("fn a() {}\nfn b() {}\n");
        // Insert "x" after "fn a" (offset 4), then delete "() " of the second line (offsets 14..17, characters 4..7).
        let got = content_changes(&mut r, &json!([4, [0, "x"], 10, [3, ""], 3])).unwrap();
        assert_eq!(got, vec![range(0, 4, 0, 4, "x"), range(1, 4, 1, 7, "")]);
        assert_eq!(r.to_string(), "fn ax() {}\nfn b{}\n");
    }

    #[test]
    fn positions_are_utf16() {
        // "😀" is two UTF-16 units: "b" is at character 3 of line 1.
        let mut r = Rope::from_str("é\na😀b");
        let got = content_changes(&mut r, &json!([5, [1, "B"]])).unwrap();
        assert_eq!(got, vec![range(1, 3, 1, 4, "B")]);
        assert_eq!(r.to_string(), "é\na😀B");
    }

    #[test]
    fn multi_section_changes_are_sequential() {
        // A multi-line insertion first shifts the lines of the next change.
        let mut r = Rope::from_str("a\nb\nc");
        let got = content_changes(&mut r, &json!([[0, "x", "y", ""], 2, [1, "B"], 2])).unwrap();
        assert_eq!(got, vec![range(0, 0, 0, 0, "x\ny\n"), range(3, 0, 3, 1, "B")]);
        assert_eq!(r.to_string(), "x\ny\na\nB\nc");
    }
}
