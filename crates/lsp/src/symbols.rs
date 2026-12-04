//! The palette's « @ » (conception phase 3 §5): `workspace/symbol` asked by the core to every server running for a
//! project, merged.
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
