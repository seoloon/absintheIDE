//! `cargo build | check | clippy --message-format=json-diagnostic-rendered-ansi`: every line of cargo's stdout is
//! a JSON message. Compiler messages become LSP diagnostics (« Problèmes ») and keep their `rendered` text (the
//! Cargo panel); `build-finished` ends the run; the executables built are what the debugger launches.

use serde_json::{json, Value};

/// Prefix of the diagnostics' source key of a Cargo run (`cargo@<dossier>`), beside the servers' `id@root`.
pub const CARGO: &str = "cargo@";

/// Where rustc points, 1-based, columns in characters (Unicode scalar values, not UTF-16 units).
#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    /// As rustc wrote it: relative to the workspace root, or absolute (a dependency).
    pub file: String,
    pub line_start: usize,
    pub column_start: usize,
    pub line_end: usize,
    pub column_end: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub enum CargoMessage {
    /// A rustc or clippy message: `rendered` (ANSI colours) for the panel; `diagnostic` (LSP, without its `range`)
    /// at `span`, when it points at a file.
    Compiler { rendered: Option<String>, located: Option<(Span, Value)> },
    Finished { success: bool },
    /// A target built into an executable (a binary, or a test with `--tests`): what the debugger launches.
    Executable { target: String, path: String },
}

/// LSP severity of a rustc level.
fn severity(level: &str) -> u8 {
    match level {
        "warning" => 2,
        "note" | "failure-note" => 3,
        "help" => 4,
        _ => 1,
    }
}

/// One line of cargo's JSON output; `None` for the messages the IDE does not use (artifacts, build scripts).
pub fn parse_line(line: &str) -> Option<CargoMessage> {
    let v: Value = serde_json::from_str(line).ok()?;
    match v.get("reason")?.as_str()? {
        "build-finished" => Some(CargoMessage::Finished { success: v.get("success")?.as_bool()? }),
        "compiler-artifact" => Some(CargoMessage::Executable { target: v.pointer("/target/name")?.as_str()?.to_string(), path: v.get("executable")?.as_str()?.to_string() }),
        "compiler-message" => {
            let m = v.get("message")?;
            let rendered = m.get("rendered").and_then(Value::as_str).map(str::to_string);
            let located = m.get("spans")?.as_array()?.iter().find(|s| s["is_primary"] == true).and_then(|s| {
                let n = |k: &str| s.get(k).and_then(Value::as_u64).map(|n| n as usize);
                let span = Span { file: s.get("file_name")?.as_str()?.to_string(), line_start: n("line_start")?, column_start: n("column_start")?, line_end: n("line_end")?, column_end: n("column_end")? };
                // Written as rust-analyzer writes the same rustc message (so a copy it already shows is recognised): the
                // children without a place (notes) on their own lines, else the primary span's label.
                let mut message = m.get("message")?.as_str()?.to_string();
                let mut label = s.get("label").and_then(Value::as_str);
                for c in m.get("children").and_then(Value::as_array).into_iter().flatten() {
                    if c["spans"].as_array().is_none_or(Vec::is_empty)
                        && let Some(text) = c["message"].as_str()
                    {
                        message.push_str(&format!("\n{text}"));
                        label = None;
                    }
                }
                if let Some(label) = label {
                    message.push_str(&format!("\n{label}"));
                }
                let mut d = json!({ "severity": severity(m.get("level")?.as_str()?), "message": message, "source": "cargo" });
                if let Some(code) = m.pointer("/code/code").and_then(Value::as_str) {
                    d["code"] = json!(code);
                }
                Some((span, d))
            });
            Some(CargoMessage::Compiler { rendered, located })
        }
        _ => None,
    }
}

/// LSP position (0-based, UTF-16) of rustc's 1-based `line` and character `column` in `text`.
fn position(text: &str, line: usize, column: usize) -> Value {
    let line = line.saturating_sub(1);
    let chars = column.saturating_sub(1);
    let character = match text.lines().nth(line) {
        Some(l) => l.chars().take(chars).map(char::len_utf16).sum::<usize>(),
        None => chars,
    };
    json!({ "line": line, "character": character })
}

/// The LSP diagnostic at `span` of the file whose text is `text` (columns converted to UTF-16).
pub fn to_lsp(span: &Span, diagnostic: &Value, text: &str) -> Value {
    // rustc skips a leading byte order mark, and so do the core's documents.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut d = diagnostic.clone();
    d["range"] = json!({ "start": position(text, span.line_start, span.column_start), "end": position(text, span.line_end, span.column_end) });
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Vec<CargoMessage> {
        include_str!("../tests/fixtures/cargo-check.jsonl").lines().filter_map(parse_line).collect()
    }

    #[test]
    fn parses_compiler_message() {
        let msgs = fixture();
        assert_eq!(msgs.len(), 3, "{msgs:?}");
        let CargoMessage::Compiler { rendered, located: Some((span, d)) } = &msgs[0] else { panic!("{:?}", msgs[0]) };
        assert!(rendered.as_deref().unwrap().starts_with("error[E0308]: mismatched types"));
        assert_eq!(*span, Span { file: "src\\main.rs".into(), line_start: 3, column_start: 35, line_end: 3, column_end: 36 });
        // As rust-analyzer words it: the primary label on the second line.
        assert_eq!(*d, json!({ "severity": 1, "message": "mismatched types\nexpected `i32`, found `&str`", "source": "cargo", "code": "E0308" }));
        // « For more information… »: shown in the panel, no place in a file.
        assert!(matches!(&msgs[1], CargoMessage::Compiler { rendered: Some(_), located: None }));
        assert_eq!(msgs[2], CargoMessage::Finished { success: false });
        assert_eq!(parse_line("not json"), None);
        assert_eq!(parse_line(r#"{"reason":"compiler-artifact"}"#), None);
    }

    #[test]
    fn columns_are_converted_to_utf16() {
        let CargoMessage::Compiler { located: Some((span, d)), .. } = &fixture()[0] else { unreachable!() };
        let text = "fn main() {\n    let unused = 1;\n    let s = \"été 😀\"; let n: i32 = s;\n}\n";
        // Column 35 counts « 😀 » as one character: it is two UTF-16 units, so `s` is at character 35, not 34.
        let lsp = to_lsp(span, d, text);
        assert_eq!(lsp["range"], json!({ "start": { "line": 2, "character": 35 }, "end": { "line": 2, "character": 36 } }));
        assert_eq!(lsp["message"], d["message"]);
    }

    #[test]
    fn byte_order_mark_is_not_a_column() {
        // rustc does not count a leading BOM: `b` is its 3rd character, after « a😀 » = 3 UTF-16 units.
        let span = Span { file: "a.rs".into(), line_start: 1, column_start: 3, line_end: 1, column_end: 4 };
        let lsp = to_lsp(&span, &json!({}), "\u{feff}a😀b");
        assert_eq!(lsp["range"], json!({ "start": { "line": 0, "character": 3 }, "end": { "line": 0, "character": 4 } }));
    }

    #[test]
    fn children_without_place_replace_the_label() {
        // rust-analyzer's wording: notes on their own lines, and then no primary label.
        let line = r#"{"reason":"compiler-message","message":{"rendered":"w","level":"warning","message":"unused variable: `x`","code":{"code":"unused_variables"},"spans":[{"file_name":"src/main.rs","is_primary":true,"label":"unused","line_start":2,"line_end":2,"column_start":9,"column_end":10}],"children":[{"level":"note","message":"`#[warn(unused_variables)]` on by default","spans":[]},{"level":"help","message":"prefix it with an underscore","spans":[{"file_name":"src/main.rs"}]}]}}"#;
        let Some(CargoMessage::Compiler { located: Some((_, d)), .. }) = parse_line(line) else { panic!() };
        assert_eq!(d["message"], "unused variable: `x`\n`#[warn(unused_variables)]` on by default");
        assert_eq!(d["severity"], 2);
    }
}
