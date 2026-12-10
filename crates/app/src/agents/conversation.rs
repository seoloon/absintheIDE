//! A session's conversation as the panel shows it (`ui/src/agents/conversation.ts`), made of the core's journal entries
//! (`absinthe_agents::session::Entry` as JSON, each with its `seq`): message chunks merged into blocks, tool calls
//! updated in place by their id, the current plan, mode and commands. Only the last `MAX_BLOCKS` blocks stay. Pure.
use absinthe_i18n::tr;
use serde_json::Value;

pub const MAX_BLOCKS: usize = 500;
pub const HISTORY_PAGE: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    User,
    Agent,
    Thought,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tool {
    pub seq: u64,
    pub id: String,
    pub title: String,
    /// ACP `ToolKind`: `read`, `edit`, `execute`…
    pub kind: String,
    /// `pending`, `in_progress`, `completed`, `failed`.
    pub status: String,
    /// Path and 1-based line.
    pub locations: Vec<(String, Option<u32>)>,
    /// ACP tool call content, as received.
    pub content: Vec<Value>,
    pub raw_input: Option<Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    /// `links`: the names of what is not text (files linked).
    Message { who: Who, seq: u64, text: String, links: Vec<String> },
    Tool(Tool),
    Decision { seq: u64, title: Option<String>, verdict: String, rule: Option<String>, by_user: bool },
    Note { seq: u64, text: String },
    /// A turn that ended otherwise than normally, or the agent's process that ended.
    End { seq: u64, text: String },
    Older { seq: u64, count: u64 },
}

impl Block {
    pub fn seq(&self) -> u64 {
        match self {
            Block::Message { seq, .. } | Block::Decision { seq, .. } | Block::Note { seq, .. } | Block::End { seq, .. } | Block::Older { seq, .. } => *seq,
            Block::Tool(t) => t.seq,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlanEntry {
    pub content: String,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Conversation {
    pub blocks: Vec<Block>,
    pub plan: Vec<PlanEntry>,
    pub mode: Option<String>,
    /// The agent's `/` commands: name, description.
    pub commands: Vec<(String, String)>,
    /// The newest entry taken (`-1`: none).
    pub last_seq: i64,
    pub first_seq: Option<u64>,
    /// The journal may hold entries before `first_seq`.
    pub older: bool,
}

impl Conversation {
    pub fn new() -> Self {
        Self { last_seq: -1, ..Default::default() }
    }
}

fn text_of(blocks: &Value) -> String {
    blocks.as_array().into_iter().flatten().filter(|b| b["type"] == "text").map(|b| b["text"].as_str().unwrap_or_default()).collect()
}

fn links_of(blocks: &Value) -> Vec<String> {
    blocks.as_array().into_iter().flatten().filter(|b| b["type"] != "text").map(|b| b["name"].as_str().or(b["uri"].as_str()).unwrap_or_default().to_string()).collect()
}

fn who(role: &str) -> Who {
    match role {
        "user" => Who::User,
        "thought" => Who::Thought,
        _ => Who::Agent,
    }
}

fn stop_text(reason: &str) -> Option<String> {
    Some(match reason {
        "cancelled" => tr!("conversation.turn_stopped").to_string(),
        "max_tokens" => tr!("conversation.turn_interrupted_token_limit_reached").to_string(),
        "max_turn_requests" => tr!("conversation.turn_interrupted_maximum_number_of").to_string(),
        "refusal" => tr!("conversation.the_agent_refused_to_continue").to_string(),
        _ => return None,
    })
}

fn tool_block(seq: u64, prev: Option<&Tool>, t: &Value) -> Tool {
    let s = |k: &str| t[k].as_str().map(str::to_string);
    Tool {
        seq: prev.map_or(seq, |p| p.seq),
        id: s("toolCallId").unwrap_or_default(),
        title: s("title").or_else(|| prev.map(|p| p.title.clone())).unwrap_or_default(),
        kind: s("kind").or_else(|| prev.map(|p| p.kind.clone())).unwrap_or_else(|| "other".into()),
        status: s("status").or_else(|| prev.map(|p| p.status.clone())).unwrap_or_else(|| "pending".into()),
        locations: t["locations"].as_array().map(|l| l.iter().map(|l| (l["path"].as_str().unwrap_or_default().to_string(), l["line"].as_u64().map(|n| n as u32))).collect()).or_else(|| prev.map(|p| p.locations.clone())).unwrap_or_default(),
        content: t["content"].as_array().cloned().or_else(|| prev.map(|p| p.content.clone())).unwrap_or_default(),
        raw_input: t.get("rawInput").filter(|v| !v.is_null()).cloned().or_else(|| prev.and_then(|p| p.raw_input.clone())),
    }
}

/// `c` with `entries` (in order) added; an entry already taken (same or earlier `seq`) is skipped, but a message chunk
/// of the last message (same `seq`) is appended to it.
pub fn add_entries(c: &mut Conversation, entries: &[Value]) {
    for e in entries {
        let Some(seq) = e["seq"].as_u64() else { continue };
        let message = (e["type"] == "event" && e["event"]["kind"] == "message").then(|| &e["event"]["data"]);
        if let (Some(m), Some(Block::Message { who: w, seq: s, text, links })) = (message, c.blocks.last_mut())
            && seq as i64 == c.last_seq
            && *s == seq
            && *w == who(m["role"].as_str().unwrap_or_default())
        {
            text.push_str(&text_of(&m["blocks"]));
            links.extend(links_of(&m["blocks"]));
            continue;
        }
        if seq as i64 <= c.last_seq {
            continue;
        }
        c.last_seq = seq as i64;
        c.first_seq.get_or_insert(seq);
        match e["type"].as_str().unwrap_or_default() {
            "user" => {
                // The prompt's parts (the text, a selection, problems): paragraphs, unlike an agent's chunks.
                let parts: Vec<&str> = e["blocks"].as_array().into_iter().flatten().filter(|b| b["type"] == "text").map(|b| b["text"].as_str().unwrap_or_default()).collect();
                c.blocks.push(Block::Message { who: Who::User, seq, text: parts.join("\n\n"), links: links_of(&e["blocks"]) });
            }
            "decision" => c.blocks.push(Block::Decision {
                seq,
                title: e["title"].as_str().map(str::to_string),
                verdict: e["verdict"].as_str().unwrap_or("never").to_string(),
                rule: e["rule"].as_str().map(str::to_string),
                by_user: e["byUser"].as_bool().unwrap_or(false),
            }),
            "note" => c.blocks.push(Block::Note { seq, text: e["text"].as_str().unwrap_or_default().to_string() }),
            "older" => c.blocks.push(Block::Older { seq, count: e["count"].as_u64().unwrap_or_default() }),
            "event" => {
                let d = &e["event"]["data"];
                match e["event"]["kind"].as_str().unwrap_or_default() {
                    "message" => c.blocks.push(Block::Message { who: who(d["role"].as_str().unwrap_or_default()), seq, text: text_of(&d["blocks"]), links: links_of(&d["blocks"]) }),
                    "toolCall" | "toolCallUpdate" => {
                        let id = d["toolCallId"].as_str().unwrap_or_default();
                        match c.blocks.iter().rposition(|b| matches!(b, Block::Tool(t) if t.id == id)) {
                            Some(at) => {
                                let Block::Tool(prev) = &c.blocks[at] else { unreachable!() };
                                c.blocks[at] = Block::Tool(tool_block(seq, Some(prev), d));
                            }
                            None => c.blocks.push(Block::Tool(tool_block(seq, None, d))),
                        }
                    }
                    "plan" => c.plan = d.as_array().into_iter().flatten().map(|p| PlanEntry { content: p["content"].as_str().unwrap_or_default().to_string(), status: p["status"].as_str().unwrap_or_default().to_string() }).collect(),
                    "mode" => c.mode = d.as_str().map(str::to_string),
                    "commands" => c.commands = d.as_array().into_iter().flatten().map(|x| (x["name"].as_str().unwrap_or_default().to_string(), x["description"].as_str().unwrap_or_default().to_string())).collect(),
                    "finished" => {
                        if let Some(text) = d.as_str().and_then(stop_text) {
                            c.blocks.push(Block::End { seq, text });
                        }
                    }
                    "exited" => {
                        let code = d["code"].as_i64().map(|c| format!(" (code {c})")).unwrap_or_default();
                        c.blocks.push(Block::End { seq, text: tr!("conversation.the_agent_s_process_stopped", value = code) });
                    }
                    // `permissionRequest`: the card comes from the session's pending permissions; `raw`, `stderr`: not shown.
                    _ => {}
                }
            }
            _ => {}
        }
    }
    if c.blocks.len() > MAX_BLOCKS {
        c.blocks.drain(..c.blocks.len() - MAX_BLOCKS);
        c.older = true;
        c.first_seq = c.blocks.first().map(Block::seq);
    }
}

/// The session's history read (`session_history`, newest page), then the entries that came after it (`waiting`). Its
/// last line may be a message still growing: it holds its first `parts` chunks, the live chunks from `part` = `parts`
/// on are added.
pub fn history_loaded(lines: &[Value], waiting: &[Value]) -> Conversation {
    let mut c = Conversation::new();
    add_entries(&mut c, lines);
    let last = lines.last();
    let parts = last.filter(|l| l["type"] == "event" && l["seq"].as_i64() == Some(c.last_seq)).and_then(|l| l["parts"].as_u64());
    let after: Vec<Value> = waiting
        .iter()
        .filter(|e| {
            let seq = e["seq"].as_i64().unwrap_or(-1);
            seq > c.last_seq || (seq == c.last_seq && parts.is_some_and(|p| e["type"] == "event" && e["part"].as_u64().unwrap_or(0) >= p))
        })
        .cloned()
        .collect();
    let read_older = c.older || (lines.len() >= HISTORY_PAGE && lines.first().is_some_and(|l| l["type"] != "older"));
    add_entries(&mut c, &after);
    c.older = c.older || read_older;
    c
}

/// `c` with an older page of the journal (`lines`) before it. A tool call cut by the page's end is completed by its
/// call: one block, at the call's place, the update's fields winning.
pub fn prepend_history(c: &mut Conversation, lines: &[Value]) {
    let mut head = Conversation::new();
    add_entries(&mut head, lines);
    let orphan = |id: &str| c.blocks.iter().find_map(|b| match b {
        Block::Tool(t) if t.id == id => Some(t.clone()),
        _ => None,
    });
    let mut moved = Vec::new();
    let merged: Vec<Block> = head
        .blocks
        .into_iter()
        .map(|h| match h {
            Block::Tool(h) => match orphan(&h.id) {
                Some(o) => {
                    moved.push(o.id.clone());
                    Block::Tool(Tool {
                        seq: h.seq,
                        title: if o.title.is_empty() { h.title } else { o.title },
                        kind: if o.kind == "other" { h.kind } else { o.kind },
                        locations: if o.locations.is_empty() { h.locations } else { o.locations },
                        content: if o.content.is_empty() { h.content } else { o.content },
                        raw_input: o.raw_input.or(h.raw_input),
                        ..o
                    })
                }
                None => Block::Tool(h),
            },
            h => h,
        })
        .collect();
    c.blocks.retain(|b| !matches!(b, Block::Tool(t) if moved.contains(&t.id)));
    c.blocks.splice(0..0, merged);
    if c.plan.is_empty() {
        c.plan = head.plan;
    }
    c.first_seq = head.first_seq.or(c.first_seq);
    c.older = lines.len() >= HISTORY_PAGE && lines.first().is_some_and(|l| l["type"] != "older");
}

/// The command line of an `execute` call (`rules::command_text`): `rawInput.command`, a line or `[shell, "-c" | "-lc",
/// line]`.
pub fn command_of(raw: Option<&Value>) -> Option<String> {
    let c = &raw?["command"];
    if let Some(s) = c.as_str() {
        return Some(s.to_string());
    }
    let a = c.as_array()?;
    (a.len() == 3 && a.iter().all(Value::is_string) && (a[1] == "-c" || a[1] == "-lc")).then(|| a[2].as_str().unwrap_or_default().to_string())
}

/// What an `execute` call will run: the command read, or its title and raw input as received (`false`: not read).
pub fn shown_command(raw: Option<&Value>, title: Option<&str>) -> (String, bool) {
    if let Some(c) = command_of(raw) {
        return (c, true);
    }
    let input = raw.map(|r| if r["command"].is_null() { r.clone() } else { r["command"].clone() });
    let parts: Vec<String> = [title.map(str::to_string), input.map(|i| i.to_string())].into_iter().flatten().filter(|s| !s.is_empty()).collect();
    (parts.join("\n"), false)
}

/// The changed lines of a diff: the common start and end left out, the rest as `-` then `+` lines.
pub fn diff_lines(old: Option<&str>, new: &str) -> Vec<(bool, String)> {
    let a: Vec<&str> = old.map(|o| o.strip_suffix('\n').unwrap_or(o).split('\n').collect()).unwrap_or_default();
    let b: Vec<&str> = new.strip_suffix('\n').unwrap_or(new).split('\n').collect();
    let mut start = 0;
    while start < a.len() && start < b.len() && a[start] == b[start] {
        start += 1;
    }
    let mut end = 0;
    while end < a.len() - start && end < b.len() - start && a[a.len() - 1 - end] == b[b.len() - 1 - end] {
        end += 1;
    }
    a[start..a.len() - end].iter().map(|l| (false, l.to_string())).chain(b[start..b.len() - end].iter().map(|l| (true, l.to_string()))).collect()
}

#[cfg(test)]
mod tests {
    use super::{add_entries, command_of, diff_lines, history_loaded, Block, Conversation, Who};
    use serde_json::json;

    fn chunk(seq: u64, text: &str) -> serde_json::Value {
        json!({ "type": "event", "seq": seq, "event": { "kind": "message", "data": { "role": "agent", "blocks": [{ "type": "text", "text": text }] } } })
    }

    #[test]
    fn chunks_merge_and_tool_calls_update_in_place() {
        let mut c = Conversation::new();
        add_entries(&mut c, &[json!({ "type": "user", "seq": 0, "blocks": [{ "type": "text", "text": "salut" }] }), chunk(1, "Bon"), chunk(1, "jour")]);
        add_entries(&mut c, &[json!({ "type": "event", "seq": 2, "event": { "kind": "toolCall", "data": { "toolCallId": "t", "title": "ls", "kind": "execute", "status": "pending" } } })]);
        add_entries(&mut c, &[json!({ "type": "event", "seq": 3, "event": { "kind": "toolCallUpdate", "data": { "toolCallId": "t", "status": "completed" } } })]);
        // Read again (a second window's batch): nothing doubles.
        add_entries(&mut c, &[chunk(1, "jour")]);
        assert_eq!(c.blocks.len(), 3);
        assert!(matches!(&c.blocks[1], Block::Message { who: Who::Agent, text, .. } if text == "Bonjour"));
        assert!(matches!(&c.blocks[2], Block::Tool(t) if t.status == "completed" && t.title == "ls" && t.kind == "execute"));
    }

    #[test]
    fn live_chunks_after_the_history_continue_its_last_message() {
        let mut line = chunk(4, "Bon");
        line["parts"] = json!(1);
        let mut live = chunk(4, "jour");
        live["part"] = json!(1);
        let c = history_loaded(&[line], &[chunk(4, "Bon"), live]);
        assert!(matches!(&c.blocks[0], Block::Message { text, .. } if text == "Bonjour"));
    }

    #[test]
    fn commands_and_diffs() {
        assert_eq!(command_of(Some(&json!({ "command": ["bash", "-lc", "cargo test"] }))).as_deref(), Some("cargo test"));
        assert_eq!(command_of(Some(&json!({ "command": ["ls", "-a", "b"] }))), None);
        assert_eq!(diff_lines(Some("a\nb\nc\n"), "a\nB\nc\n"), vec![(false, "b".to_string()), (true, "B".to_string())]);
    }
}
