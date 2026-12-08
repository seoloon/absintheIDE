//! A view talks to one LSP client (`@codemirror/lsp-client` keeps one per view), but a `.tsx` has three
//! servers (vtsls, ESLint, Tailwind). A `Channel` is that client's view of all the servers of a file, in
//! `languages.toml` order. Pure routing state, like `Mux`: every method returns the messages to deliver.
//!
//! - `initialize`: the servers' capabilities merged (providers OR'ed, trigger characters united).
//! - `textDocument/completion` and `textDocument/codeAction`: sent to every capable server, results
//!   concatenated (`isIncomplete` OR'ed), each item's `data` wrapped with its server so that
//!   `completionItem/resolve` and `codeAction/resolve` go back to it. Partial results after `WAIT`.
//! - Anything else: the first capable server. Hover and go-to pass to the next capable one when it has nothing,
//!   and ask `embedded` servers first (slint-lsp in a Rust file: it only knows `slint! { }`, and only answers that).

use absinthe_i18n::tr;
use std::collections::{HashMap, HashSet};
use std::time::Duration;

use serde_json::{json, Value};
use tokio::time::Instant;

/// How long a merged request waits for each server (the others' results are shown without it).
pub const WAIT: Duration = Duration::from_secs(2);
/// `initialize` waits longer: servers start together when the first file opens.
pub const INIT_WAIT: Duration = Duration::from_secs(8);
/// Our request ids start with this, then the channel's number: a server's answer finds its channel.
const ID_PREFIX: &str = "absinthe-ch:";
/// The server a tagged item or diagnostic came from (index in a completion's or code action's `data`,
/// server key in a diagnostic of a code action's context).
const SERVER: &str = "absintheServer";
const DATA: &str = "absintheData";

#[derive(Debug, PartialEq)]
pub enum Out {
    /// To the server at this index of the channel.
    Server(usize, Value),
    Client(Value),
    /// Call `expire` at this instant.
    Wake(Instant),
}

struct Fanout {
    client_id: Value,
    method: String,
    waiting: Vec<usize>,
    answers: Vec<(usize, Value)>,
    deadline: Option<Instant>,
    /// The document asked about and its version then: results released by `expire` must still describe it.
    doc: Option<(String, u64)>,
    /// The request and the capable servers not asked yet, if an empty answer passes it on.
    next: Option<(Value, Vec<usize>)>,
}

const CONTENT_MODIFIED: i64 = -32801;
const REQUEST_CANCELLED: i64 = -32800;

fn content_modified(id: &Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": CONTENT_MODIFIED, "message": tr!("rs.lsp.channel.the_document_changed_during_the") } })
}

pub struct Channel {
    no: u64,
    /// Server keys (`id@root`), in priority order.
    servers: Vec<String>,
    /// Each server's capabilities, once it answered `initialize`.
    caps: Vec<Option<Value>>,
    /// Indexes of the `embedded` servers.
    embedded: Vec<usize>,
    next: u64,
    init_id: Option<String>,
    pending: HashMap<String, Fanout>,
}

fn truthy(v: Option<&Value>) -> bool {
    !matches!(v, None | Some(Value::Null | Value::Bool(false)))
}

/// Asked of the next capable server when one has nothing.
fn falls_through(method: &str) -> bool {
    matches!(method, "textDocument/hover" | "textDocument/definition" | "textDocument/declaration" | "textDocument/typeDefinition" | "textDocument/implementation")
}

fn empty(msg: &Value) -> bool {
    matches!(msg.get("result"), Some(Value::Null)) || msg.get("result").and_then(Value::as_array).is_some_and(Vec::is_empty)
}

/// `b`'s capabilities added to `a`'s: a missing or false provider takes `b`'s, objects merge, lists unite.
fn unite(a: &mut Value, b: &Value) {
    match (a, b) {
        (Value::Object(a), Value::Object(b)) => {
            for (k, v) in b {
                match a.get_mut(k) {
                    Some(x) if truthy(Some(x)) => unite(x, v),
                    _ => {
                        a.insert(k.clone(), v.clone());
                    }
                }
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            for v in b {
                if !a.contains(v) {
                    a.push(v.clone());
                }
            }
        }
        // `true` says less than an object (`resolveProvider`, `codeActionKinds`…).
        (a @ Value::Bool(true), b @ Value::Object(_)) => *a = b.clone(),
        _ => {}
    }
}

/// The capability that says a server answers `method`.
fn capability(method: &str) -> Option<&'static str> {
    Some(match method {
        "textDocument/completion" | "completionItem/resolve" => "completionProvider",
        "textDocument/codeAction" | "codeAction/resolve" => "codeActionProvider",
        "textDocument/hover" => "hoverProvider",
        "textDocument/signatureHelp" => "signatureHelpProvider",
        "textDocument/definition" => "definitionProvider",
        "textDocument/declaration" => "declarationProvider",
        "textDocument/typeDefinition" => "typeDefinitionProvider",
        "textDocument/implementation" => "implementationProvider",
        "textDocument/references" => "referencesProvider",
        "textDocument/documentHighlight" => "documentHighlightProvider",
        "textDocument/documentSymbol" => "documentSymbolProvider",
        "textDocument/formatting" => "documentFormattingProvider",
        "textDocument/rangeFormatting" => "documentRangeFormattingProvider",
        "textDocument/rename" | "textDocument/prepareRename" => "renameProvider",
        "textDocument/inlayHint" | "inlayHint/resolve" => "inlayHintProvider",
        "workspace/executeCommand" => "executeCommandProvider",
        _ => return None,
    })
}

/// `data` wrapped with the server it came from.
fn tag(item: &mut Value, server: usize) {
    let Some(o) = item.as_object_mut() else { return };
    let mut wrapped = json!({ SERVER: server });
    if let Some(data) = o.remove("data") {
        wrapped[DATA] = data;
    }
    o.insert("data".into(), wrapped);
}

/// The server of a tagged item, and the item as that server gave it.
fn untag(item: &mut Value) -> Option<usize> {
    let data = item.get_mut("data")?;
    let server = data.get(SERVER)?.as_u64()? as usize;
    match data.get_mut(DATA).map(Value::take) {
        Some(d) => *data = d,
        None => {
            item.as_object_mut()?.remove("data");
        }
    }
    Some(server)
}

/// A completion list's `itemDefaults` written into its items: lists from several servers are concatenated.
fn with_defaults(mut item: Value, defaults: Option<&Value>) -> Value {
    let (Some(d), Some(o)) = (defaults.and_then(Value::as_object), item.as_object_mut()) else { return item };
    for k in ["commitCharacters", "insertTextFormat", "insertTextMode", "data"] {
        if let (Some(v), false) = (d.get(k), o.contains_key(k)) {
            o.insert(k.into(), v.clone());
        }
    }
    if let (Some(range), false) = (d.get("editRange"), o.contains_key("textEdit")) {
        let new_text = o.get("textEditText").or(o.get("label")).cloned().unwrap_or_default();
        let mut edit = if range.get("insert").is_some() { range.clone() } else { json!({ "range": range }) };
        edit["newText"] = new_text;
        o.insert("textEdit".into(), edit);
    }
    item
}

impl Channel {
    pub fn new(no: u64, servers: Vec<String>) -> Self {
        let caps = vec![None; servers.len()];
        Channel { no, servers, caps, embedded: Vec::new(), next: 0, init_id: None, pending: HashMap::new() }
    }

    /// `embedded`: indexes of the servers that only know regions of the file (`ServerConfig::embedded`).
    pub fn with_embedded(mut self, embedded: Vec<usize>) -> Self {
        self.embedded = embedded;
        self
    }

    /// The channel number of one of our request ids (a server's answer to a channel).
    pub fn number_of(id: &Value) -> Option<u64> {
        id.as_str()?.strip_prefix(ID_PREFIX)?.split(':').next()?.parse().ok()
    }

    pub fn number(&self) -> u64 {
        self.no
    }

    pub fn servers(&self) -> &[String] {
        &self.servers
    }

    fn capable(&self, method: &str) -> Vec<usize> {
        let Some(cap) = capability(method) else { return vec![0] };
        let through = falls_through(method);
        let mut list: Vec<usize> = (0..self.servers.len())
            .filter(|&i| (through || !self.embedded.contains(&i)) && truthy(self.caps[i].as_ref().and_then(|c| c.get(cap))))
            .collect();
        if through {
            list.sort_by_key(|i| !self.embedded.contains(i)); // stable: languages.toml order otherwise
        }
        list
    }

    /// `version`: the core's version of the document the request is about (`params.textDocument.uri`), if open.
    pub fn client_message(&mut self, msg: Value, now: Instant, version: Option<u64>) -> Vec<Out> {
        let method = msg.get("method").and_then(Value::as_str).unwrap_or_default().to_string();
        let doc = msg.pointer("/params/textDocument/uri").and_then(Value::as_str).zip(version).map(|(u, v)| (u.to_string(), v));
        let Some(id) = msg.get("id").cloned() else {
            return self.client_notification(&method, msg);
        };
        if method.is_empty() {
            return Vec::new(); // the core answers servers' requests itself
        }
        let (targets, merged): (Vec<usize>, bool) = match method.as_str() {
            "initialize" => ((0..self.servers.len()).collect(), true),
            "shutdown" => return vec![Out::Client(json!({ "jsonrpc": "2.0", "id": id, "result": null }))],
            "textDocument/completion" | "textDocument/codeAction" => (self.capable(&method), true),
            "completionItem/resolve" | "codeAction/resolve" => {
                let mut msg = msg;
                match msg.get_mut("params").and_then(untag) {
                    Some(server) if server < self.servers.len() => return self.send(id, &method, msg, vec![server], None, doc),
                    _ => return self.first_capable(id, &method, msg, doc, now),
                }
            }
            "workspace/executeCommand" => {
                let command = msg.pointer("/params/command").cloned().unwrap_or_default();
                let owner = (0..self.servers.len()).find(|&i| self.caps[i].as_ref().and_then(|c| c.pointer("/executeCommandProvider/commands")).and_then(Value::as_array).is_some_and(|c| c.contains(&command)));
                match owner {
                    Some(i) => return self.send(id, &method, msg, vec![i], None, doc),
                    None => return self.first_capable(id, &method, msg, doc, now),
                }
            }
            _ => return self.first_capable(id, &method, msg, doc, now),
        };
        if targets.is_empty() {
            return vec![Out::Client(json!({ "jsonrpc": "2.0", "id": id, "result": null }))];
        }
        let wait = if method == "initialize" { INIT_WAIT } else { WAIT };
        let deadline = (merged && targets.len() > 1 || method == "initialize").then_some(now + wait);
        self.send(id, &method, msg, targets, deadline, doc)
    }

    fn first_capable(&mut self, id: Value, method: &str, msg: Value, doc: Option<(String, u64)>, now: Instant) -> Vec<Out> {
        let capable = self.capable(method);
        let Some(&first) = capable.first() else { return vec![Out::Client(json!({ "jsonrpc": "2.0", "id": id, "result": null }))] };
        let next = (falls_through(method) && capable.len() > 1).then(|| (msg.clone(), capable[1..].to_vec()));
        // An embedded server that hangs must not keep the question from the others.
        let deadline = (next.is_some() && self.embedded.contains(&first)).then_some(now + WAIT);
        let out = self.send(id, method, msg, vec![first], deadline, doc);
        if let Some(f) = self.pending.get_mut(&format!("{ID_PREFIX}{}:{}", self.no, self.next)) {
            f.next = next;
        }
        out
    }

    /// `msg` to each target under one of our ids; answered once they all answered (or at `deadline`).
    fn send(&mut self, client_id: Value, method: &str, msg: Value, targets: Vec<usize>, deadline: Option<Instant>, doc: Option<(String, u64)>) -> Vec<Out> {
        self.next += 1;
        let ours = format!("{ID_PREFIX}{}:{}", self.no, self.next);
        if method == "initialize" {
            self.init_id = Some(ours.clone());
        }
        let mut out: Vec<Out> = targets
            .iter()
            .map(|&i| {
                let mut m = msg.clone();
                m["id"] = json!(ours);
                if method == "textDocument/codeAction" {
                    self.own_diagnostics(&mut m, i);
                }
                Out::Server(i, m)
            })
            .collect();
        out.extend(deadline.map(Out::Wake));
        self.pending.insert(ours, Fanout { client_id, method: method.to_string(), waiting: targets, answers: Vec::new(), deadline, doc, next: None });
        out
    }

    /// A code action's context keeps the server's own diagnostics (the window tags each with its server key).
    fn own_diagnostics(&self, msg: &mut Value, server: usize) {
        let Some(list) = msg.pointer_mut("/params/context/diagnostics").and_then(Value::as_array_mut) else { return };
        list.retain_mut(|d| match d.as_object_mut().and_then(|o| o.remove(SERVER)) {
            Some(key) => key.as_str() == Some(self.servers[server].as_str()),
            None => true,
        });
    }

    fn client_notification(&mut self, method: &str, msg: Value) -> Vec<Out> {
        if method == "$/cancelRequest" {
            let theirs = msg.pointer("/params/id");
            let Some((ours, f)) = self.pending.iter_mut().find(|(_, f)| Some(&f.client_id) == theirs) else { return Vec::new() };
            f.next = None; // no further server asked
            return f.waiting.iter().map(|&i| Out::Server(i, json!({ "jsonrpc": "2.0", "method": method, "params": { "id": ours } }))).collect();
        }
        (0..self.servers.len()).map(|i| Out::Server(i, msg.clone())).collect()
    }

    /// The answer of the server at index `server` to one of our requests. `version_of`: the core's current versions.
    pub fn server_message(&mut self, server: usize, msg: Value, version_of: impl Fn(&str) -> Option<u64>) -> Vec<Out> {
        let Some(ours) = msg.get("id").and_then(Value::as_str).map(str::to_string) else { return Vec::new() };
        // Even after `initialize` was answered without it: later requests may go to it.
        if self.init_id.as_deref() == Some(&ours)
            && let Some(caps) = msg.pointer("/result/capabilities")
        {
            self.caps[server] = Some(caps.clone());
        }
        let Some(f) = self.pending.get_mut(&ours) else { return Vec::new() };
        if !f.waiting.contains(&server) {
            return Vec::new();
        }
        f.waiting.retain(|&i| i != server);
        // An embedded server's failure (starting, stopped, its own error) is not the others' answer either.
        let code = msg.pointer("/error/code").and_then(Value::as_i64);
        let failed = msg.get("error").is_some() && !matches!(code, Some(CONTENT_MODIFIED | REQUEST_CANCELLED));
        if (empty(&msg) || failed && self.embedded.contains(&server))
            && let Some(out) = self.pass_on(&ours, &version_of)
        {
            return out;
        }
        let f = self.pending.get_mut(&ours).expect("pending");
        f.answers.push((server, msg));
        if !f.waiting.is_empty() {
            return Vec::new();
        }
        let f = self.pending.remove(&ours).expect("pending");
        vec![Out::Client(Self::finish(f))]
    }

    /// The request `ours` to its next server, if one is left (`ContentModified` if the document changed since).
    fn pass_on(&mut self, ours: &str, version_of: &impl Fn(&str) -> Option<u64>) -> Option<Vec<Out>> {
        let f = self.pending.get_mut(ours)?;
        let (request, rest) = f.next.as_mut().filter(|(_, rest)| !rest.is_empty())?;
        // Asked about older text: the next server would answer about the new one.
        if f.doc.as_ref().is_some_and(|(uri, v)| version_of(uri) != Some(*v)) {
            let f = self.pending.remove(ours).expect("pending");
            return Some(vec![Out::Client(content_modified(&f.client_id))]);
        }
        let to = rest.remove(0);
        let mut m = request.clone();
        m["id"] = json!(ours);
        // shortcut: only the first hop has a time limit (one embedded server per file today); give each embedded
        // hop its own if a file ever has two.
        f.waiting = vec![to];
        f.deadline = None;
        Some(vec![Out::Server(to, m)])
    }

    /// Answers the requests whose wait is over with the results received so far (`ContentModified` if the document
    /// changed since: `version_of` gives the core's current versions), and cancels them in the slow servers.
    pub fn expire(&mut self, now: Instant, version_of: impl Fn(&str) -> Option<u64>) -> Vec<Out> {
        let due: Vec<String> = self.pending.iter().filter(|(_, f)| f.deadline.is_some_and(|d| d <= now)).map(|(k, _)| k.clone()).collect();
        let mut out = Vec::new();
        for ours in due {
            // An embedded server too slow: cancelled there, asked of the next server.
            let cancels: Vec<Out> = self.pending.get(&ours).map(|f| f.waiting.iter().map(|&i| Out::Server(i, json!({ "jsonrpc": "2.0", "method": "$/cancelRequest", "params": { "id": ours } }))).collect()).unwrap_or_default();
            if let Some(next) = self.pass_on(&ours, &version_of) {
                out.extend(cancels);
                out.extend(next);
                continue;
            }
            let Some(f) = self.pending.remove(&ours) else { continue };
            out.extend(f.waiting.iter().map(|&i| Out::Server(i, json!({ "jsonrpc": "2.0", "method": "$/cancelRequest", "params": { "id": ours } }))));
            let stale = f.doc.as_ref().is_some_and(|(uri, v)| version_of(uri) != Some(*v));
            out.push(Out::Client(if stale { content_modified(&f.client_id) } else { Self::finish(f) }));
        }
        out
    }

    fn finish(mut f: Fanout) -> Value {
        // One server saw the document change: the others' results describe the older text too.
        if f.answers.iter().any(|(_, m)| m.pointer("/error/code").and_then(Value::as_i64) == Some(CONTENT_MODIFIED)) {
            return content_modified(&f.client_id);
        }
        f.answers.sort_by_key(|(i, _)| *i);
        // Moved in: `json!` would copy `result` through the serializer (300 ms for Tailwind's list).
        let reply = |result: Value| {
            let mut m = json!({ "jsonrpc": "2.0", "id": f.client_id });
            m["result"] = result;
            m
        };
        // Taken, not cloned: Tailwind's completion list is ~19 000 items (4 MB).
        let ok: Vec<(usize, Value)> = f.answers.iter_mut().filter_map(|(i, m)| Some((*i, m.get_mut("result")?.take()))).collect();
        if ok.is_empty() {
            return match f.answers.first() {
                Some((_, m)) => json!({ "jsonrpc": "2.0", "id": f.client_id, "error": m.get("error").cloned().unwrap_or_default() }),
                None if f.method == "initialize" => json!({ "jsonrpc": "2.0", "id": f.client_id, "error": { "code": -32803, "message": tr!("rs.lsp.channel.no_server_answered") } }),
                None => reply(Value::Null),
            };
        }
        match f.method.as_str() {
            "initialize" => {
                let mut caps = json!({});
                for (_, r) in &ok {
                    unite(&mut caps, r.get("capabilities").unwrap_or(&Value::Null));
                }
                reply(json!({ "capabilities": caps, "serverInfo": ok[0].1.get("serverInfo") }))
            }
            "textDocument/completion" => {
                let (mut items, mut incomplete) = (Vec::new(), false);
                // A label an earlier server already gave is left out (the CSS server and Tailwind both complete CSS).
                let mut earlier: HashSet<String> = HashSet::new();
                let label = |item: &Value| item.get("label").and_then(Value::as_str).map(str::to_string);
                for (i, mut r) in ok {
                    let (list, defaults) = match r {
                        Value::Array(a) => (a, None),
                        _ => {
                            incomplete |= r.get("isIncomplete").and_then(Value::as_bool).unwrap_or(false);
                            let list = r.get_mut("items").map(Value::take).and_then(|v| if let Value::Array(a) = v { Some(a) } else { None });
                            (list.unwrap_or_default(), r.get_mut("itemDefaults").map(Value::take))
                        }
                    };
                    let mine: Vec<String> = list.iter().filter_map(label).collect();
                    items.extend(list.into_iter().filter(|item| label(item).is_none_or(|l| !earlier.contains(&l))).map(|item| {
                        let mut item = with_defaults(item, defaults.as_ref());
                        tag(&mut item, i);
                        item
                    }));
                    earlier.extend(mine);
                }
                let mut list = json!({ "isIncomplete": incomplete });
                list["items"] = Value::Array(items);
                reply(list)
            }
            "textDocument/codeAction" => {
                let mut actions = Vec::new();
                for (i, r) in ok {
                    let Value::Array(list) = r else { continue };
                    for mut a in list {
                        // A bare command (`command` is its name) runs through executeCommand, routed by name.
                        if !a.get("command").is_some_and(Value::is_string) {
                            tag(&mut a, i);
                        }
                        actions.push(a);
                    }
                }
                reply(Value::Array(actions))
            }
            "completionItem/resolve" | "codeAction/resolve" => {
                let (i, mut r) = ok.into_iter().next().expect("not empty");
                tag(&mut r, i);
                reply(r)
            }
            _ => reply(ok.into_iter().next().expect("not empty").1),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEYS: [&str; 2] = ["vtsls@D:/p", "tailwindcss@D:/p"];

    /// The document did not change.
    fn same(_: &str) -> Option<u64> {
        Some(1)
    }

    fn request(id: u64, method: &str, params: Value) -> Value {
        json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
    }

    fn answer(to: &Value, result: Value) -> Value {
        json!({ "jsonrpc": "2.0", "id": to["id"], "result": result })
    }

    /// What `outs` sends to the servers: (index, message).
    fn to_servers(outs: &[Out]) -> Vec<(usize, Value)> {
        outs.iter().filter_map(|o| if let Out::Server(i, m) = o { Some((*i, m.clone())) } else { None }).collect()
    }

    fn to_client(outs: &[Out]) -> Vec<Value> {
        outs.iter().filter_map(|o| if let Out::Client(m) = o { Some(m.clone()) } else { None }).collect()
    }

    /// A channel whose servers answered `initialize` with these capabilities; returns the merged ones.
    fn initialized(caps: [Value; 2]) -> (Channel, Value) {
        let mut ch = Channel::new(7, KEYS.map(String::from).to_vec());
        let sent = to_servers(&ch.client_message(request(1, "initialize", json!({})), Instant::now(), Some(1)));
        assert_eq!(sent.len(), 2, "every server is asked");
        let mut outs = Vec::new();
        for (i, m) in sent {
            outs.extend(ch.server_message(i, answer(&m, json!({ "capabilities": caps[i] })), same));
        }
        let client = to_client(&outs);
        assert_eq!(client.len(), 1);
        assert_eq!(client[0]["id"], 1);
        (ch, client[0]["result"]["capabilities"].clone())
    }

    fn completion_caps() -> [Value; 2] {
        [
            json!({ "completionProvider": { "triggerCharacters": ["."], "resolveProvider": true }, "hoverProvider": true }),
            json!({ "completionProvider": { "triggerCharacters": [" ", ":"] }, "codeActionProvider": true }),
        ]
    }

    fn completion(ch: &mut Channel, now: Instant) -> Vec<(usize, Value)> {
        to_servers(&ch.client_message(request(2, "textDocument/completion", json!({ "textDocument": { "uri": "file:///D:/p/a.tsx" } })), now, Some(1)))
    }

    #[test]
    fn completion_lists_are_merged() {
        let (mut ch, caps) = initialized(completion_caps());
        assert_eq!(caps["completionProvider"]["triggerCharacters"], json!([".", " ", ":"]), "trigger characters united");
        assert_eq!(caps["completionProvider"]["resolveProvider"], true);
        assert_eq!((caps["hoverProvider"].clone(), caps["codeActionProvider"].clone()), (json!(true), json!(true)), "providers OR'ed");

        let sent = completion(&mut ch, Instant::now());
        assert_eq!(sent.iter().map(|(i, _)| *i).collect::<Vec<_>>(), [0, 1]);
        assert!(Channel::number_of(&sent[0].1["id"]) == Some(7), "our id names the channel");
        let range = json!({ "start": { "line": 0, "character": 10 }, "end": { "line": 0, "character": 13 } });
        // Tailwind answers first, with list defaults; vtsls with a bare array.
        let outs = ch.server_message(1, answer(&sent[1].1, json!({ "isIncomplete": true, "itemDefaults": { "editRange": range }, "items": [{ "label": "flex" }, { "label": "grid" }] })), same);
        assert!(outs.is_empty(), "waits for vtsls");
        let outs = ch.server_message(0, answer(&sent[0].1, json!([{ "label": "useState", "data": { "file": "react" } }, { "label": "grid" }, { "label": "grid" }])), same);
        let reply = to_client(&outs);
        assert_eq!(reply.len(), 1);
        assert_eq!(reply[0]["id"], 2, "the client's own id");
        assert_eq!(reply[0]["result"]["isIncomplete"], true);
        let items = reply[0]["result"]["items"].as_array().unwrap();
        assert_eq!(items[0]["label"], "useState", "languages.toml order");
        assert_eq!(items[0]["data"], json!({ SERVER: 0, DATA: { "file": "react" } }));
        let labels: Vec<&str> = items.iter().map(|i| i["label"].as_str().unwrap()).collect();
        assert_eq!(labels, ["useState", "grid", "grid", "flex"], "a server's own duplicates stay; Tailwind's « grid » repeats vtsls's: left out");
        assert_eq!(items[3]["textEdit"], json!({ "range": range, "newText": "flex" }), "the list's default range kept with its item");
        assert_eq!(items[3]["data"], json!({ SERVER: 1 }));
    }

    #[test]
    fn resolve_goes_back_to_origin_server() {
        let (mut ch, _) = initialized(completion_caps());
        let item = json!({ "label": "flex", "data": { SERVER: 1, DATA: 42 } });
        let sent = to_servers(&ch.client_message(request(3, "completionItem/resolve", item), Instant::now(), Some(1)));
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, 1, "to Tailwind, which gave the item");
        assert_eq!(sent[0].1["params"], json!({ "label": "flex", "data": 42 }), "with its own data");
        let reply = to_client(&ch.server_message(1, answer(&sent[0].1, json!({ "label": "flex", "detail": "display: flex", "data": 42 })), same));
        assert_eq!(reply[0]["id"], 3);
        assert_eq!(reply[0]["result"]["data"], json!({ SERVER: 1, DATA: 42 }), "still resolvable");

        // Code actions: each server gets its own diagnostics, and resolving goes back to the action's server.
        let mine = |server: &str| json!({ "message": "m", SERVER: server });
        let params = json!({ "textDocument": { "uri": "file:///D:/p/a.tsx" }, "context": { "diagnostics": [mine(KEYS[0]), mine(KEYS[1])] } });
        let mut caps = completion_caps();
        caps[0]["codeActionProvider"] = json!({ "resolveProvider": true });
        let (mut ch, merged) = initialized(caps);
        assert_eq!(merged["codeActionProvider"]["resolveProvider"], true, "an object says more than `true`");
        let sent = to_servers(&ch.client_message(request(4, "textDocument/codeAction", params), Instant::now(), Some(1)));
        assert_eq!(sent[1].1["params"]["context"]["diagnostics"], json!([{ "message": "m" }]), "Tailwind's own, untagged");
        ch.server_message(0, answer(&sent[0].1, json!([{ "title": "Importer" }])), same);
        let reply = to_client(&ch.server_message(1, answer(&sent[1].1, json!([{ "title": "Trier les classes", "command": "tw.sort" }])), same));
        let actions = reply[0]["result"].as_array().unwrap();
        assert_eq!(actions[0]["data"], json!({ SERVER: 0 }));
        assert!(actions[1].get("data").is_none(), "a bare command is routed by its name");
        let sent = to_servers(&ch.client_message(request(5, "codeAction/resolve", actions[0].clone()), Instant::now(), Some(1)));
        assert_eq!((sent[0].0, sent[0].1["params"].clone()), (0, json!({ "title": "Importer" })));
    }

    #[test]
    fn single_capable_server_gets_the_request() {
        let (mut ch, _) = initialized(completion_caps());
        let outs = ch.client_message(request(4, "textDocument/hover", json!({})), Instant::now(), Some(1));
        let sent = to_servers(&outs);
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, 0, "only vtsls hovers");
        assert!(!outs.iter().any(|o| matches!(o, Out::Wake(_))), "no time limit on a single server");
        let reply = to_client(&ch.server_message(0, answer(&sent[0].1, json!({ "contents": "doc" })), same));
        assert_eq!(reply, [json!({ "jsonrpc": "2.0", "id": 4, "result": { "contents": "doc" } })]);
        // First capable in order: Tailwind for code actions here; nobody → null at once.
        let sent = to_servers(&ch.client_message(request(5, "textDocument/codeAction", json!({})), Instant::now(), Some(1)));
        assert_eq!(sent.iter().map(|(i, _)| *i).collect::<Vec<_>>(), [1]);
        let reply = to_client(&ch.client_message(request(6, "textDocument/references", json!({})), Instant::now(), Some(1)));
        assert_eq!(reply, [json!({ "jsonrpc": "2.0", "id": 6, "result": null })]);
    }

    #[test]
    fn embedded_server_answers_first_inside_its_regions() {
        // A Rust file of a Slint project: rust-analyzer, and slint-lsp (`embedded`: it only knows `slint! { }`).
        let caps = json!({ "hoverProvider": true, "definitionProvider": true, "referencesProvider": true, "completionProvider": {} });
        let mut ch = Channel::new(7, KEYS.map(String::from).to_vec()).with_embedded(vec![1]);
        let sent = to_servers(&ch.client_message(request(1, "initialize", json!({})), Instant::now(), Some(1)));
        for (i, m) in sent {
            ch.server_message(i, answer(&m, json!({ "capabilities": caps })), same);
        }
        let params = json!({ "textDocument": { "uri": "file:///D:/p/main.rs" }, "position": { "line": 2, "character": 35 } });
        // Inside `slint! { }`: slint-lsp's answer (rust-analyzer would point into the macro's expansion).
        let sent = to_servers(&ch.client_message(request(4, "textDocument/definition", params.clone()), Instant::now(), Some(1)));
        assert_eq!(sent.iter().map(|(i, _)| *i).collect::<Vec<_>>(), [1], "slint-lsp first");
        let link = json!([{ "targetUri": "file:///D:/p/ui/app.slint" }]);
        let reply = to_client(&ch.server_message(1, answer(&sent[0].1, link.clone()), same));
        assert_eq!(reply, [json!({ "jsonrpc": "2.0", "id": 4, "result": link })]);

        // Elsewhere slint-lsp has nothing: the same request to rust-analyzer, whose answer is the answer.
        let sent = to_servers(&ch.client_message(request(5, "textDocument/hover", params.clone()), Instant::now(), Some(1)));
        let again = to_servers(&ch.server_message(1, answer(&sent[0].1, Value::Null), same));
        assert_eq!(again, [(0, sent[0].1.clone())]);
        let reply = to_client(&ch.server_message(0, answer(&again[0].1, json!({ "contents": "fn main" })), same));
        assert_eq!(reply[0]["result"]["contents"], "fn main");
        let sent = to_servers(&ch.client_message(request(6, "textDocument/definition", params.clone()), Instant::now(), Some(1)));
        let again = to_servers(&ch.server_message(1, answer(&sent[0].1, json!([])), same));
        assert_eq!(to_client(&ch.server_message(0, answer(&again[0].1, json!([])), same)), [json!({ "jsonrpc": "2.0", "id": 6, "result": [] })], "nobody has one");

        // Not asked for anything else (its completions would show everywhere in the file).
        for method in ["textDocument/references", "textDocument/completion"] {
            let sent = to_servers(&ch.client_message(request(8, method, params.clone()), Instant::now(), Some(1)));
            assert_eq!(sent.iter().map(|(i, _)| *i).collect::<Vec<_>>(), [0], "{method}");
        }

        // Typed meanwhile: ContentModified, not rust-analyzer's answer about the new text.
        let sent = to_servers(&ch.client_message(request(7, "textDocument/hover", params.clone()), Instant::now(), Some(1)));
        let reply = to_client(&ch.server_message(1, answer(&sent[0].1, Value::Null), |_| Some(2)));
        assert_eq!(reply, [content_modified(&json!(7))]);

        // slint-lsp failing (restarting, stopped, its own error): rust-analyzer answers.
        let sent = to_servers(&ch.client_message(request(9, "textDocument/hover", params.clone()), Instant::now(), Some(1)));
        let starting = json!({ "jsonrpc": "2.0", "id": sent[0].1["id"], "error": { "code": -32002, "message": "le serveur démarre" } });
        let again = to_servers(&ch.server_message(1, starting, same));
        assert_eq!(again, [(0, sent[0].1.clone())]);
        let reply = to_client(&ch.server_message(0, answer(&again[0].1, json!({ "contents": "fn main" })), same));
        assert_eq!(reply[0]["result"]["contents"], "fn main");
        // …but ContentModified and a cancellation are answers.
        let sent = to_servers(&ch.client_message(request(10, "textDocument/hover", params.clone()), Instant::now(), Some(1)));
        let modified = json!({ "jsonrpc": "2.0", "id": sent[0].1["id"], "error": { "code": -32801, "message": "changé" } });
        assert_eq!(to_client(&ch.server_message(1, modified, same)), [content_modified(&json!(10))]);

        // A cancelled request is not asked of rust-analyzer afterwards.
        let sent = to_servers(&ch.client_message(request(11, "textDocument/hover", params), Instant::now(), Some(1)));
        let cancel = to_servers(&ch.client_message(json!({ "jsonrpc": "2.0", "method": "$/cancelRequest", "params": { "id": 11 } }), Instant::now(), None));
        assert_eq!(cancel.iter().map(|(i, _)| *i).collect::<Vec<_>>(), [1]);
        let outs = ch.server_message(1, answer(&sent[0].1, Value::Null), same);
        assert!(to_servers(&outs).is_empty(), "no second hop");
    }

    #[test]
    fn slow_embedded_server_passes_on_at_its_deadline() {
        let caps = json!({ "hoverProvider": true });
        let mut ch = Channel::new(7, KEYS.map(String::from).to_vec()).with_embedded(vec![1]);
        let sent = to_servers(&ch.client_message(request(1, "initialize", json!({})), Instant::now(), Some(1)));
        for (i, m) in sent {
            ch.server_message(i, answer(&m, json!({ "capabilities": caps })), same);
        }
        let t0 = Instant::now();
        let params = json!({ "textDocument": { "uri": "file:///D:/p/main.rs" }, "position": { "line": 6, "character": 15 } });
        let outs = ch.client_message(request(4, "textDocument/hover", params), t0, Some(1));
        assert!(outs.contains(&Out::Wake(t0 + WAIT)), "slint-lsp has a time limit");
        let sent = to_servers(&outs);
        assert_eq!(sent[0].0, 1);
        assert!(ch.expire(t0 + WAIT / 2, same).is_empty());
        let outs = ch.expire(t0 + WAIT, same);
        let cancel = json!({ "jsonrpc": "2.0", "method": "$/cancelRequest", "params": { "id": sent[0].1["id"] } });
        assert_eq!(to_servers(&outs), [(1, cancel), (0, sent[0].1.clone())], "cancelled in slint-lsp, asked of rust-analyzer");
        assert!(to_client(&outs).is_empty());
        assert!(ch.server_message(1, answer(&sent[0].1, json!({ "contents": "late" })), same).is_empty(), "too late: dropped");
        let reply = to_client(&ch.server_message(0, answer(&sent[0].1, json!({ "contents": "fn main" })), same));
        assert_eq!(reply[0]["result"]["contents"], "fn main");
        assert!(ch.expire(t0 + WAIT * 10, same).is_empty(), "rust-analyzer itself has no time limit");
    }

    #[test]
    fn slow_server_gives_partial_results() {
        let (mut ch, _) = initialized(completion_caps());
        let t0 = Instant::now();
        let outs = ch.client_message(request(2, "textDocument/completion", json!({ "textDocument": { "uri": "file:///D:/p/a.tsx" } })), t0, Some(1));
        assert!(outs.contains(&Out::Wake(t0 + WAIT)));
        let sent = to_servers(&outs);
        assert!(ch.server_message(0, answer(&sent[0].1, json!([{ "label": "a" }])), same).is_empty());
        let same = |_: &str| Some(1);
        assert!(ch.expire(t0 + WAIT / 2, same).is_empty(), "Tailwind still has time");
        let outs = ch.expire(t0 + WAIT, same);
        let reply = to_client(&outs);
        assert_eq!(reply.len(), 1);
        assert_eq!(reply[0]["result"]["items"].as_array().unwrap().len(), 1, "vtsls's items without Tailwind's");
        assert_eq!(to_servers(&outs), [(1, json!({ "jsonrpc": "2.0", "method": "$/cancelRequest", "params": { "id": sent[1].1["id"] } }))], "Tailwind stops working on it");
        assert!(ch.server_message(1, answer(&sent[1].1, json!([{ "label": "b" }])), same).is_empty(), "too late: dropped");
    }

    #[test]
    fn content_modified_from_one_server_wins() {
        // vtsls answered about version 1; Tailwind's Mux saw version 2 arrive: vtsls's result is as stale.
        let (mut ch, _) = initialized(completion_caps());
        let sent = completion(&mut ch, Instant::now());
        ch.server_message(0, answer(&sent[0].1, json!([{ "label": "a" }])), same);
        let modified = json!({ "jsonrpc": "2.0", "id": sent[1].1["id"], "error": { "code": -32801, "message": "changé" } });
        let reply = to_client(&ch.server_message(1, modified, same));
        assert_eq!(reply, [content_modified(&json!(2))]);
    }

    #[test]
    fn partial_results_about_older_text_are_dropped() {
        let (mut ch, _) = initialized(completion_caps());
        let t0 = Instant::now();
        let sent = completion(&mut ch, t0);
        ch.server_message(0, answer(&sent[0].1, json!([{ "label": "a" }])), same);
        // Typed meanwhile: the document is at version 2 when the wait ends.
        let reply = to_client(&ch.expire(t0 + WAIT, |uri| (uri == "file:///D:/p/a.tsx").then_some(2)));
        assert_eq!(reply, [content_modified(&json!(2))]);
    }
}
