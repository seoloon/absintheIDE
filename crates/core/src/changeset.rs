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

/// A change set replacing the whole document by `text`.
pub fn replace_all(rope: &Rope, text: &str) -> Value {
    let mut section = vec![Value::from(rope.len_utf16_cu())];
    section.extend(text.split('\n').map(Value::from));
    Value::Array(vec![Value::Array(section)])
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
    fn replace_all_roundtrip() {
        let r = Rope::from_str("a😀\nb");
        let changes = replace_all(&r, "xyz");
        assert_eq!(run("a😀\nb", changes).unwrap(), "xyz");
    }
}
