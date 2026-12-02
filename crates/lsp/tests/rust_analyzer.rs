//! A real rust-analyzer through the core's API: diagnostics published, hover answered to a window.
//! Ignored by default (needs the binary). Run:
//! `ABSINTHE_TEST_RUST_ANALYZER=<path to rust-analyzer> cargo test -p absinthe-lsp --test rust_analyzer -- --ignored`
//! (rustup's `rust-analyzer` proxy only works once `rustup component add rust-analyzer` was run.)

use std::sync::Arc;
use std::time::{Duration, Instant};

use absinthe_core::changeset::Rope;
use absinthe_core::events::{CoreEvent, LspState, RecordingSink};
use absinthe_core::fs::LocalFs;
use absinthe_core::ids::WindowId;
use absinthe_lsp::config::Registry;
use absinthe_lsp::process::LocalLauncher;
use absinthe_lsp::uri::path_to_uri;
use absinthe_lsp::Lsp;
use serde_json::{json, Value};

const MAIN: &str = "fn main() {\n    let x: i32 = \"texte\";\n    println!(\"{x}\");\n}\n";

fn messages(sink: &RecordingSink) -> Vec<Value> {
    sink.0.lock().unwrap().iter().filter_map(|(_, e)| if let CoreEvent::LspMessage { message, .. } = e { Some(message.clone()) } else { None }).collect()
}

async fn wait_for(sink: &RecordingSink, what: &str, timeout: Duration, mut pick: impl FnMut(&Value) -> bool) -> Value {
    let start = Instant::now();
    loop {
        if let Some(m) = messages(sink).into_iter().find(|m| pick(m)) {
            return m;
        }
        assert!(start.elapsed() < timeout, "rust-analyzer : jamais reçu {what}");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a rust-analyzer binary (ABSINTHE_TEST_RUST_ANALYZER)"]
async fn rust_analyzer_publishes_diagnostics_and_answers_hover() {
    let binary = std::env::var("ABSINTHE_TEST_RUST_ANALYZER").unwrap_or_else(|_| "rust-analyzer".into());
    let project = tempfile::tempdir().unwrap();
    let root = dunce_root(project.path());
    std::fs::write(root.join("Cargo.toml"), "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n").unwrap();
    std::fs::create_dir(root.join("src")).unwrap();
    let main = root.join("src").join("main.rs");
    std::fs::write(&main, MAIN).unwrap();

    // The user's languages.toml points the server at the binary, as an author would without recompiling.
    let user = format!("[[server]]\nid = \"rust-analyzer\"\ncommand = '{binary}'\nlanguages = [\"rust\"]\nroot_markers = [\"Cargo.toml\"]\n");
    let (registry, err) = Registry::load(Some(&user));
    assert_eq!(err, None);
    let sink = Arc::new(RecordingSink::default());
    let lsp = Lsp::new(registry, Arc::new(LocalFs), sink.clone(), Arc::new(LocalLauncher));

    let keys = lsp.servers_for(&root, &main).await;
    assert_eq!(keys.len(), 1);
    let key = &keys[0];
    assert_eq!(key.root, root);
    lsp.open(key, &main, 0, Rope::from_str(MAIN));

    let w1 = WindowId::from("w1");
    lsp.client_message(key, &w1, json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "capabilities": {} } }));
    let init = wait_for(&sink, "la réponse à initialize", Duration::from_secs(60), |m| m["id"] == 1).await;
    assert!(init["result"]["capabilities"]["hoverProvider"].as_bool().unwrap_or(false) || init["result"]["capabilities"]["hoverProvider"].is_object(), "{init}");

    let uri = path_to_uri(&main);
    let diags = wait_for(&sink, "des diagnostics pour main.rs", Duration::from_secs(240), |m| {
        m["method"] == "textDocument/publishDiagnostics" && m["params"]["uri"] == uri.as_str() && m["params"]["diagnostics"].as_array().is_some_and(|d| !d.is_empty())
    })
    .await;
    let first = &diags["params"]["diagnostics"][0];
    eprintln!("diagnostic : {} ({})", first["message"], first["source"]);
    assert!(diags["params"].get("version").is_none(), "the core removes the version");

    // Hover on `x` (line 1, character 8); null while rust-analyzer is still loading: ask again.
    let start = Instant::now();
    let mut id = 100;
    let hover = loop {
        id += 1;
        let req = json!({ "jsonrpc": "2.0", "id": id, "method": "textDocument/hover", "params": { "textDocument": { "uri": uri }, "position": { "line": 1, "character": 8 } } });
        lsp.client_message(key, &w1, req);
        let answer = wait_for(&sink, "la réponse au survol", Duration::from_secs(60), |m| m["id"] == id).await;
        if !answer["result"].is_null() {
            break answer;
        }
        assert!(start.elapsed() < Duration::from_secs(240), "survol toujours vide");
        tokio::time::sleep(Duration::from_secs(1)).await;
    };
    let text = hover["result"]["contents"].to_string();
    eprintln!("survol : {text}");
    assert!(text.contains("i32"), "{text}");
    assert_eq!(lsp.state(key), Some(LspState::Running));

    lsp.shutdown_all().await;
    assert_eq!(lsp.state(key), None);
}

/// The temp dir without Windows' `\\?\` prefix, as the file dialog gives project roots.
fn dunce_root(p: &std::path::Path) -> std::path::PathBuf {
    p.canonicalize().map(|c| c.to_string_lossy().trim_start_matches(r"\\?\").into()).unwrap_or_else(|_| p.to_path_buf())
}
