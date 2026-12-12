//! The palette's « @ » (conception phase 3 §5): `workspace/symbol` asked by the core to every server running for a
//! project, merged; a file's own symbols (`textDocument/documentSymbol`) when the project gives none.
use std::path::{Path, PathBuf};
use std::time::Duration;

use absinthe_core::project::is_within;
use serde::Serialize;
use serde_json::{json, Value};

use crate::uri::{normalize_uri, uri_to_path};
use crate::Lsp;

/// A symbol of the project; `range`: LSP range (0-based lines, UTF-16 characters).
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Symbol {
    pub name: String,
    pub kind: u64,
    pub container: Option<String>,
    pub path: PathBuf,
    pub range: Value,
    pub server: String,
}

impl Lsp {
    /// `workspace/symbol` to every server running under `root` (none is started for it), in parallel; a server that
    /// does not answer within `timeout`, or fails, is left out. Symbols outside `root` are left out.
    pub async fn workspace_symbols(&self, root: &Path, query: &str, timeout: Duration) -> Vec<Symbol> {
        let mut asked = tokio::task::JoinSet::new();
        for key in self.running_under(root) {
            let (lsp, params) = (self.clone(), json!({ "query": query }));
            asked.spawn(async move { (lsp.ask(&key, "workspace/symbol", params, timeout).await, key.server) });
        }
        let mut symbols = Vec::new();
        while let Some(done) = asked.join_next().await {
            let Ok((Ok(Value::Array(list)), server)) = done else { continue };
            symbols.extend(list.iter().filter_map(|s| symbol(s, &server, root)));
        }
        symbols
    }
}

/// A `SymbolInformation` or `WorkspaceSymbol` of `root`, its path in the core's spelling (rust-analyzer writes
/// `file:///d%3A/…`).
fn symbol(s: &Value, server: &str, root: &Path) -> Option<Symbol> {
    let path = uri_to_path(&normalize_uri(s.pointer("/location/uri")?.as_str()?)).filter(|p| is_within(root, p))?;
    Some(Symbol {
        name: s.get("name")?.as_str()?.to_string(),
        kind: s.get("kind").and_then(Value::as_u64).unwrap_or(0),
        container: s.get("containerName").and_then(Value::as_str).filter(|c| !c.is_empty()).map(str::to_string),
        path,
        // A `WorkspaceSymbol` may come without its range (to resolve): its file's start.
        range: s.pointer("/location/range").cloned().unwrap_or_else(|| json!({ "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 0 } })),
        server: server.to_string(),
    })
}

/// The symbols of one file, from a `textDocument/documentSymbol` answer: `DocumentSymbol`s (nested, flattened with
/// their parent as container, at their name's range) or `SymbolInformation`s.
pub fn document_symbols(answer: &Value, path: &Path, server: &str) -> Vec<Symbol> {
    fn walk(list: &[Value], container: Option<&str>, path: &Path, server: &str, out: &mut Vec<Symbol>) {
        for s in list {
            let Some(name) = s.get("name").and_then(Value::as_str) else { continue };
            let range = s.get("selectionRange").or_else(|| s.get("range")).or_else(|| s.pointer("/location/range")).cloned().unwrap_or(Value::Null);
            let container = s.get("containerName").and_then(Value::as_str).filter(|c| !c.is_empty()).or(container);
            out.push(Symbol { name: name.to_string(), kind: s.get("kind").and_then(Value::as_u64).unwrap_or(0), container: container.map(str::to_string), path: path.to_path_buf(), range, server: server.to_string() });
            if let Some(children) = s.get("children").and_then(Value::as_array) {
                walk(children, Some(name), path, server, out);
            }
        }
    }
    let mut out = Vec::new();
    if let Some(list) = answer.as_array() {
        walk(list, None, path, server, &mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::document_symbols;
    use serde_json::json;
    use std::path::Path;

    #[test]
    fn a_file_s_symbols_are_flattened_with_their_parent() {
        let range = |l: u32| json!({ "start": { "line": l, "character": 4 }, "end": { "line": l, "character": 9 } });
        let nested = json!([{ "name": "Shell", "kind": 23, "range": range(0), "selectionRange": range(1), "children": [{ "name": "spawn", "kind": 6, "range": range(5), "selectionRange": range(6) }] }]);
        let got = document_symbols(&nested, Path::new("a.rs"), "rust-analyzer");
        assert_eq!(got.iter().map(|s| (s.name.as_str(), s.container.as_deref(), s.range["start"]["line"].as_u64())).collect::<Vec<_>>(), [("Shell", None, Some(1)), ("spawn", Some("Shell"), Some(6))]);
        let flat = json!([{ "name": "main", "kind": 12, "containerName": "app", "location": { "uri": "file:///a.rs", "range": range(3) } }]);
        let got = document_symbols(&flat, Path::new("a.rs"), "x");
        assert_eq!((got[0].container.as_deref(), got[0].range["start"]["line"].as_u64()), (Some("app"), Some(3)));
        assert!(document_symbols(&json!(null), Path::new("a.rs"), "x").is_empty());
    }
}
