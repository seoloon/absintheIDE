//! Applies CodeMirror `ChangeSet.toJSON()` to a rope. Format: a list of sections; a number `n` keeps
//! `n` units, `[n, l1, l2, …]` replaces `n` units by the lines `l1\nl2…`. Positions are UTF-16 code
//! units (JavaScript strings), converted with ropey's UTF-16 helpers.

pub use ropey::Rope;
use serde_json::Value;

#[derive(Debug, PartialEq)]
pub enum ChangeError {
    Malformed,
    /// The change set does not cover exactly the document (it was made for another version).
    LengthMismatch,
}

/// Applies the change set in place. On error the rope may be partly modified: apply to a clone
/// when the original must survive.
pub fn apply(rope: &mut Rope, changes: &Value) -> Result<(), ChangeError> {
    apply_with(rope, changes, |_, _, _, _| {})
}

/// Like `apply`, calling `on_replace(text_before, from, to, inserted)` before each replacement, with
/// `from..to` in UTF-16 units of the text as modified so far (what LSP incremental changes need).
pub fn apply_with(rope: &mut Rope, changes: &Value, mut on_replace: impl FnMut(&Rope, usize, usize, &str)) -> Result<(), ChangeError> {
    let sections = changes.as_array().ok_or(ChangeError::Malformed)?;
    let mut pos = 0usize; // UTF-16 units in the rope as modified so far
    for s in sections {
        let (len, insert) = match s {
            Value::Number(n) => (n.as_u64().ok_or(ChangeError::Malformed)? as usize, None),
            Value::Array(a) => {
                let len = a.first().and_then(Value::as_u64).ok_or(ChangeError::Malformed)? as usize;
                let lines: Option<Vec<&str>> = a[1..].iter().map(Value::as_str).collect();
                (len, Some(lines.ok_or(ChangeError::Malformed)?.join("\n")))
            }
            _ => return Err(ChangeError::Malformed),
        };
        if pos + len > rope.len_utf16_cu() {
            return Err(ChangeError::LengthMismatch);
        }
        match insert {
            None => pos += len,
            Some(text) => {
                on_replace(rope, pos, pos + len, &text);
                let start = rope.utf16_cu_to_char(pos);
                let end = rope.utf16_cu_to_char(pos + len);
                rope.remove(start..end);
                rope.insert(start, &text);
                pos += text.encode_utf16().count();
            }
        }
    }
    if pos != rope.len_utf16_cu() {
        return Err(ChangeError::LengthMismatch);
    }
    Ok(())
}

/// The smallest change set turning `old` into `new` that keeps their common start and end: a reload
/// that appends a line leaves the rest of the text (and the views' cursors and scroll) untouched.
pub fn diff(old: &str, new: &str) -> Value {
    let prefix: usize = old.chars().zip(new.chars()).take_while(|(a, b)| a == b).map(|(c, _)| c.len_utf8()).sum();
    let (old_rest, new_rest) = (&old[prefix..], &new[prefix..]);
    let suffix: usize = old_rest.chars().rev().zip(new_rest.chars().rev()).take_while(|(a, b)| a == b).map(|(c, _)| c.len_utf8()).sum();
    let (removed, inserted) = (&old_rest[..old_rest.len() - suffix], &new_rest[..new_rest.len() - suffix]);
    let utf16 = |s: &str| Value::from(s.encode_utf16().count());
    let mut sections = Vec::new();
    if prefix > 0 {
        sections.push(utf16(&old[..prefix]));
    }
    if !removed.is_empty() || !inserted.is_empty() {
        let mut replace = vec![utf16(removed)];
        replace.extend(inserted.split('\n').map(Value::from));
        sections.push(Value::Array(replace));
    }
    if suffix > 0 {
        sections.push(utf16(&old_rest[old_rest.len() - suffix..]));
    }
    Value::Array(sections)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn run(doc: &str, changes: serde_json::Value) -> Result<String, ChangeError> {
        let mut r = Rope::from_str(doc);
        apply(&mut r, &changes)?;
        Ok(r.to_string())
    }

    #[test]
    fn applies_insert_delete_replace() {
        assert_eq!(run("hello world", json!([[0, "X"], 11])).unwrap(), "Xhello world");
        assert_eq!(run("hello world", json!([6, [5, ""]])).unwrap(), "hello ");
        assert_eq!(run("hello world", json!([5, [1, "_"], 5])).unwrap(), "hello_world");
    }

    #[test]
    fn multi_line_insert() {
        assert_eq!(run("ab", json!([1, [0, "x", "y"], 1])).unwrap(), "ax\nyb");
    }

    #[test]
    fn utf16_positions_with_emoji() {
        // "a😀b": the emoji is 2 UTF-16 units, so position 3 is right after it.
        assert_eq!(run("a😀b", json!([3, [0, "x"], 1])).unwrap(), "a😀xb");
    }

    #[test]
    fn length_mismatch_is_error() {
        assert!(run("abc", json!([5])).is_err());
        assert!(run("abc", json!([2])).is_err());
    }

    #[test]
    fn malformed_is_error() {
        assert!(run("abc", json!({"oops": 1})).is_err());
        assert!(run("abc", json!([["x"]])).is_err());
    }

    #[test]
    fn apply_with_reports_each_replacement_on_the_current_text() {
        let mut r = Rope::from_str("ab\ncd");
        let mut seen = Vec::new();
        // Replace "a" by "X", keep "b\nc", delete "d".
        apply_with(&mut r, &json!([[1, "X"], 3, [1, ""]]), |rope, from, to, text| seen.push((rope.to_string(), from, to, text.to_string()))).unwrap();
        assert_eq!(r.to_string(), "Xb\nc");
        assert_eq!(seen, vec![("ab\ncd".to_string(), 0, 1, "X".to_string()), ("Xb\ncd".to_string(), 4, 5, String::new())]);
    }

    #[test]
    fn diff_roundtrip_keeps_common_ends() {
        for (a, b) in [("a😀\nb", "xyz"), ("abc", "abc"), ("", "new"), ("old", ""), ("a😀b", "a😀Xb"), ("aaa", "aa"), ("x\ny", "x\nz\ny")] {
            assert_eq!(run(a, diff(a, b)).unwrap(), b, "{a:?} -> {b:?}");
        }
        // UTF-16 units: the emoji counts for 2.
        assert_eq!(diff("a😀b", "a😀Xb"), json!([3, [0, "X"], 1]));
        assert_eq!(diff("abc", "abc"), json!([3]));
    }
}
