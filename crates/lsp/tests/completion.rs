//! The completion corpus (`tests/completion/scenarios.toml`) replayed against the servers shipped with the IDE,
//! through the core's channels as an editor reaches them: every server of the file asked, lists merged. Prints each
//! scenario's latency (first answer with the expected items, then the median of warm requests) and fails on any
//! missing item. Ignored by default (needs the shipped servers, made by `scripts/fetch-servers.mjs`). Run:
//! `cargo test -p absinthe-lsp --test completion -- --ignored --nocapture`
//! (`ABSINTHE_SERVERS=<folder>`: another servers folder than `src-tauri/resources/servers/<platform>`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use absinthe_core::changeset::Rope;
use absinthe_core::events::{CoreEvent, EventSink};
use absinthe_core::fs::LocalFs;
use absinthe_core::ids::WindowId;
use absinthe_lsp::config::Registry;
use absinthe_lsp::process::LocalLauncher;
use absinthe_lsp::resolve::{Dirs, PLATFORM};
use absinthe_lsp::uri::path_to_uri;
use absinthe_lsp::Lsp;
use serde::Deserialize;
use serde_json::{json, Value};

const MARK: char = '‸';
/// Until a server (rust-analyzer loading the standard library) gives the expected items.
const COLD: Duration = Duration::from_secs(180);
const WARM_RUNS: usize = 5;

#[derive(Deserialize)]
struct Corpus {
    scenario: Vec<Scenario>,
}

#[derive(Deserialize, Clone)]
struct Scenario {
    file: String,
    trigger: Option<String>,
    expect: Vec<String>,
    resolve: Option<String>,
    doc: Option<String>,
    edit: Option<String>,
    snippet: Option<String>,
}

/// The window's LSP messages, by request id.
#[derive(Default)]
struct Sink(Mutex<HashMap<String, Value>>);

impl EventSink for Sink {
    fn to_window(&self, _: &WindowId, ev: CoreEvent) {
        if let CoreEvent::LspMessage { message, .. } = ev
            && let Some(id) = message.get("id").filter(|_| message.get("method").is_none())
        {
            self.0.lock().unwrap().insert(id.to_string(), message);
        }
    }
    fn to_all(&self, _: CoreEvent) {}
}

struct Client {
    lsp: Lsp,
    sink: Arc<Sink>,
    window: WindowId,
    next: u64,
}

impl Client {
    /// `method` on `channel`, answered within `timeout` (`None`: no answer).
    async fn request(&mut self, channel: &str, method: &str, params: Value, timeout: Duration) -> Option<Value> {
        self.next += 1;
        let id = self.next;
        self.lsp.channel_message(channel, &self.window, json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })).unwrap();
        let start = Instant::now();
        while start.elapsed() < timeout {
            if let Some(m) = self.sink.0.lock().unwrap().remove(&id.to_string()) {
                return Some(m);
            }
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        None
    }
}

fn items(answer: &Value) -> Vec<Value> {
    let r = &answer["result"];
    r.as_array().or_else(|| r["items"].as_array()).cloned().unwrap_or_default()
}

fn find<'a>(items: &'a [Value], label: &str) -> Option<&'a Value> {
    items.iter().find(|i| i["label"].as_str().is_some_and(|l| l == label || l.starts_with(&format!("{label}(")) || l.starts_with(&format!("{label} "))))
}

/// The cursor (UTF-16 position) and the text without the mark.
fn cursor(text: &str) -> Option<(Value, String)> {
    let at = text.find(MARK)?;
    let before = &text[..at];
    let line = before.matches('\n').count();
    let character: usize = before.rsplit('\n').next().unwrap_or("").encode_utf16().count();
    Some((json!({ "line": line, "character": character }), text.replacen(MARK, "", 1)))
}

fn copy(from: &Path, to: &Path, marks: &mut HashMap<PathBuf, Value>) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let (src, dst) = (e.path(), to.join(e.file_name()));
        if src.is_dir() {
            copy(&src, &dst, marks);
            continue;
        }
        let text = std::fs::read_to_string(&src).unwrap();
        match cursor(&text) {
            Some((at, text)) => {
                std::fs::write(&dst, text).unwrap();
                marks.insert(dst, at);
            }
            None => std::fs::write(&dst, text).unwrap(),
        }
    }
}

fn servers_dir() -> PathBuf {
    std::env::var_os("ABSINTHE_SERVERS").map(PathBuf::from).unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources/servers").join(PLATFORM))
}

/// The temp dir without Windows' `\\?\` prefix, as the file dialog gives project roots.
fn plain(p: &Path) -> PathBuf {
    p.canonicalize().map(|c| c.to_string_lossy().trim_start_matches(r"\\?\").into()).unwrap_or_else(|_| p.to_path_buf())
}

struct NoEdits;

impl absinthe_lsp::EditHandler for NoEdits {
    fn apply(&self, _edit: Value) -> absinthe_lsp::BoxFuture<'static, bool> {
        Box::pin(async { false })
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the shipped servers (scripts/fetch-servers.mjs)"]
async fn completion_scenarios_against_shipped_servers() {
    let corpus_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("completion");
    let corpus: Corpus = toml::from_str(&std::fs::read_to_string(corpus_dir.join("scenarios.toml")).unwrap()).unwrap();
    let bundled = servers_dir();
    assert!(bundled.join("node").is_dir(), "no shipped servers in {}", bundled.display());
    let tmp = tempfile::tempdir().unwrap();
    let tmp = plain(tmp.path());
    let mut marks = HashMap::new();
    copy(&corpus_dir, &tmp, &mut marks);

    let mut registry = Registry::load(None).0;
    registry.set_schemas_dir(&bundled.join("schemas"));
    let sink = Arc::new(Sink::default());
    let launcher = LocalLauncher { dirs: Dirs { updated: None, bundled: Some(bundled) } };
    let lsp = Lsp::new(registry, Arc::new(LocalFs), sink.clone(), Arc::new(launcher), Arc::new(NoEdits), Arc::new(|_: &Path| true));
    let mut client = Client { lsp: lsp.clone(), sink, window: WindowId::from("w1"), next: 0 };

    // Every file opened first: the servers start together, as when a project's tabs are restored.
    let started = Instant::now();
    let mut opened = Vec::new();
    let only = std::env::var("ABSINTHE_SCENARIO").unwrap_or_default();
    for s in corpus.scenario.iter().filter(|s| s.file.contains(&only)) {
        let path = tmp.join(&s.file);
        let project = tmp.join(s.file.split('/').next().unwrap());
        let keys = lsp.servers_for(&project, &path).await;
        assert!(!keys.is_empty(), "{}: no server", s.file);
        for key in &keys {
            lsp.open(key, &path, 1, Rope::from_str(&std::fs::read_to_string(&path).unwrap()));
        }
        let channel = lsp.channel(&keys).unwrap();
        let init = client.request(&channel, "initialize", json!({ "capabilities": {} }), Duration::from_secs(60)).await;
        assert!(init.as_ref().is_some_and(|i| i.get("result").is_some()), "{}: initialize {init:?}", s.file);
        opened.push((s.clone(), path, keys, channel));
    }

    let mut failures = Vec::new();
    let mut table = Vec::new();
    for (s, path, keys, channel) in opened {
        let servers: Vec<&str> = keys.iter().map(|k| k.server.as_str()).collect();
        let params = json!({
            "textDocument": { "uri": path_to_uri(&path) },
            "position": marks[&path],
            "context": match &s.trigger { Some(c) => json!({ "triggerKind": 2, "triggerCharacter": c }), None => json!({ "triggerKind": 1 }) },
        });
        let start = Instant::now();
        // The servers started together: past the first wait, a scenario still empty gets a few seconds.
        let until = (started + COLD).max(start + Duration::from_secs(10));
        let (mut list, mut first) = (Vec::new(), None);
        while Instant::now() < until {
            let asked = Instant::now();
            if let Some(answer) = client.request(&channel, "textDocument/completion", params.clone(), Duration::from_secs(30)).await {
                list = items(&answer);
                if s.expect.iter().all(|l| find(&list, l).is_some()) {
                    first = Some((start.elapsed(), asked.elapsed()));
                    break;
                }
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        let Some((ready, cold)) = first else {
            let near = |l: &str| s.expect.iter().any(|e| l.to_lowercase().contains(&e.to_lowercase()[..2.min(e.len())]));
            let labels: Vec<&str> = list.iter().filter_map(|i| i["label"].as_str()).filter(|l| near(l)).take(30).collect();
            let logs: String = keys.iter().map(|k| format!("--- {k}\n{}\n", tail(&lsp.log(k)))).collect();
            failures.push(format!("{} ({servers:?}): missing {:?}; got {} items {labels:?}\n{logs}", s.file, s.expect, list.len()));
            eprintln!("{}", failures.last().unwrap());
            continue;
        };
        let mut warm = Vec::new();
        for _ in 0..WARM_RUNS {
            let asked = Instant::now();
            client.request(&channel, "textDocument/completion", params.clone(), Duration::from_secs(30)).await;
            warm.push(asked.elapsed());
        }
        warm.sort();
        let mut notes = Vec::new();
        if let Some(label) = &s.snippet
            && find(&list, label).is_none_or(|i| i["insertTextFormat"] != 2)
        {
            failures.push(format!("{}: {label} is not a snippet: {:?}", s.file, find(&list, label)));
        }
        let mut item = s.resolve.as_deref().or(s.edit.as_ref().and(s.expect.first().map(String::as_str))).and_then(|l| find(&list, l)).cloned();
        if let (Some(_), Some(it)) = (&s.resolve, item.clone()) {
            let asked = Instant::now();
            match client.request(&channel, "completionItem/resolve", it, Duration::from_secs(10)).await {
                Some(r) if r.get("result").is_some() => {
                    notes.push(format!("resolve {:.0} ms", asked.elapsed().as_secs_f64() * 1e3));
                    item = Some(r["result"].clone());
                }
                r => failures.push(format!("{}: resolve failed: {r:?}", s.file)),
            }
        }
        if let Some(doc) = &s.doc {
            let text = item.as_ref().map(|i| i["documentation"].to_string()).unwrap_or_default();
            if !text.contains(doc.as_str()) {
                failures.push(format!("{}: documentation without {doc:?}: {text}", s.file));
            }
        }
        if let Some(edit) = &s.edit {
            let text = item.as_ref().map(|i| i["additionalTextEdits"].to_string()).unwrap_or_default();
            if !text.contains(edit.as_str()) {
                failures.push(format!("{}: no import {edit:?}: {item:?}", s.file));
            }
        }
        table.push(format!(
            "{:<24} {:<34} ready {:>6.0} ms  first {:>5.0} ms  warm p50 {:>4.0} ms  max {:>4.0} ms  {} items  {}",
            s.file,
            servers.join("+"),
            ready.as_secs_f64() * 1e3,
            cold.as_secs_f64() * 1e3,
            warm[warm.len() / 2].as_secs_f64() * 1e3,
            warm[warm.len() - 1].as_secs_f64() * 1e3,
            list.len(),
            notes.join(", ")
        ));
        eprintln!("{}", table.last().unwrap());
    }
    eprintln!("\n{}\n", table.join("\n"));
    lsp.shutdown_all().await;
    assert!(failures.is_empty(), "{} scenario(s) failed:\n{}", failures.len(), failures.join("\n"));
}

fn tail(log: &str) -> String {
    let lines: Vec<&str> = log.lines().collect();
    lines[lines.len().saturating_sub(40)..].join("\n")
}
