//! The part of ACP the IDE uses (conception §2.2), written by hand like the LSP of ADR 0007. Tolerant: fields the IDE
//! does not read are kept (`extra`), an unknown or unreadable kind becomes `Other` with the JSON received, never an
//! error.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

pub const PROTOCOL_VERSION: u32 = 1;

/// Fields the IDE does not read, kept as received.
pub type Extra = Map<String, Value>;

fn tagged<T: Serialize, E: serde::ser::Error>(key: &str, tag: &str, body: &T) -> Result<Value, E> {
    let mut v = serde_json::to_value(body).map_err(E::custom)?;
    if let Value::Object(m) = &mut v {
        m.insert(key.into(), tag.into());
    }
    Ok(v)
}

fn untagged<T: DeserializeOwned>(key: &str, v: &Value) -> Option<T> {
    let mut m = v.as_object()?.clone();
    m.remove(key);
    serde_json::from_value(Value::Object(m)).ok()
}

/// An enum tagged by `$key`; an unknown tag or a body that does not read is `Other(json)`.
macro_rules! tolerant_enum {
    ($(#[$m:meta])* $name:ident, $key:literal, { $($tag:literal => $variant:ident($ty:ty)),* $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Debug, PartialEq)]
        pub enum $name {
            $($variant($ty),)*
            /// Unknown or unreadable: kept raw (shown as an « autre » block).
            Other(Value),
        }

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                match self {
                    $(Self::$variant(b) => tagged::<_, S::Error>($key, $tag, b)?.serialize(s),)*
                    Self::Other(v) => v.serialize(s),
                }
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                let v = Value::deserialize(d)?;
                let known = match v.get($key).and_then(Value::as_str) {
                    $(Some($tag) => untagged($key, &v).map(Self::$variant),)*
                    _ => None,
                };
                Ok(known.unwrap_or(Self::Other(v)))
            }
        }
    };
}

tolerant_enum!(ContentBlock, "type", {
    "text" => Text(TextContent),
    "resource_link" => ResourceLink(ResourceLink),
});

impl ContentBlock {
    pub fn text(text: impl Into<String>) -> Self {
        Self::Text(TextContent { text: text.into(), extra: Extra::new() })
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TextContent {
    pub text: String,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ResourceLink {
    pub uri: String,
    pub name: String,
    #[serde(flatten)]
    pub extra: Extra,
}

tolerant_enum!(
    /// `session/update`'s `update`.
    SessionUpdate, "sessionUpdate", {
    "user_message_chunk" => UserMessageChunk(ContentChunk),
    "agent_message_chunk" => AgentMessageChunk(ContentChunk),
    "agent_thought_chunk" => AgentThoughtChunk(ContentChunk),
    "tool_call" => ToolCall(ToolCall),
    "tool_call_update" => ToolCallUpdate(ToolCallUpdate),
    "plan" => Plan(Plan),
    "available_commands_update" => AvailableCommandsUpdate(AvailableCommands),
    "current_mode_update" => CurrentModeUpdate(CurrentMode),
});

tolerant_enum!(ToolCallContent, "type", {
    "content" => Content(ToolContent),
    "diff" => Diff(Diff),
    "terminal" => Terminal(TerminalRef),
});

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SessionNotification {
    pub session_id: String,
    pub update: SessionUpdate,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ContentChunk {
    pub content: ContentBlock,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ToolKind {
    Read,
    Edit,
    Delete,
    Move,
    Search,
    Execute,
    Think,
    Fetch,
    SwitchMode,
    #[default]
    #[serde(other)]
    Other,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ToolCallStatus {
    #[default]
    Pending,
    InProgress,
    Completed,
    Failed,
    #[serde(other)]
    Other,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ToolCall {
    pub tool_call_id: String,
    pub title: String,
    #[serde(default)]
    pub kind: ToolKind,
    #[serde(default)]
    pub status: ToolCallStatus,
    #[serde(default)]
    pub content: Vec<ToolCallContent>,
    #[serde(default)]
    pub locations: Vec<ToolCallLocation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw_input: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw_output: Option<Value>,
    #[serde(flatten)]
    pub extra: Extra,
}

/// Only what changed: absent fields keep their value.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallUpdate {
    pub tool_call_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<ToolKind>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<ToolCallStatus>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<Vec<ToolCallContent>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locations: Option<Vec<ToolCallLocation>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw_input: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw_output: Option<Value>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ToolContent {
    pub content: ContentBlock,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Diff {
    pub path: String,
    /// `None`: a new file.
    pub old_text: Option<String>,
    pub new_text: String,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TerminalRef {
    pub terminal_id: String,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ToolCallLocation {
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Plan {
    pub entries: Vec<PlanEntry>,
    #[serde(flatten)]
    pub extra: Extra,
}

/// `priority` (`high`, `medium`, `low`) and `status` (`pending`, `in_progress`, `completed`) as sent.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PlanEntry {
    pub content: String,
    #[serde(default)]
    pub priority: String,
    #[serde(default)]
    pub status: String,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AvailableCommands {
    pub available_commands: Vec<AvailableCommand>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AvailableCommand {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input: Option<Value>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CurrentMode {
    pub current_mode_id: String,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SessionModeState {
    pub current_mode_id: String,
    pub available_modes: Vec<SessionMode>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionMode {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct InitializeResult {
    pub protocol_version: u32,
    #[serde(default)]
    pub agent_capabilities: AgentCapabilities,
    #[serde(default)]
    pub auth_methods: Vec<AuthMethod>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct AgentCapabilities {
    #[serde(default)]
    pub load_session: bool,
    #[serde(default)]
    pub prompt_capabilities: PromptCapabilities,
    #[serde(default)]
    pub mcp_capabilities: McpCapabilities,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct PromptCapabilities {
    #[serde(default)]
    pub image: bool,
    #[serde(default)]
    pub audio: bool,
    #[serde(default)]
    pub embedded_context: bool,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct McpCapabilities {
    #[serde(default)]
    pub http: bool,
    #[serde(default)]
    pub sse: bool,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AuthMethod {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}

/// `session/new` and `session/load` results (`sessionId` only in `session/new`'s).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SessionResult {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modes: Option<SessionModeState>,
    /// Unstable in ACP: kept as sent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub models: Option<Value>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    EndTurn,
    MaxTokens,
    MaxTurnRequests,
    Refusal,
    Cancelled,
    #[serde(other)]
    Other,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PromptResult {
    pub stop_reason: StopReason,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RequestPermission {
    pub session_id: String,
    pub tool_call: ToolCallUpdate,
    pub options: Vec<PermissionOption>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PermissionOptionKind {
    AllowOnce,
    AllowAlways,
    RejectOnce,
    RejectAlways,
    #[serde(other)]
    Other,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PermissionOption {
    pub option_id: String,
    pub name: String,
    pub kind: PermissionOptionKind,
    #[serde(flatten)]
    pub extra: Extra,
}

/// The answer to `session/request_permission` (its `outcome`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum PermissionOutcome {
    Selected {
        #[serde(rename = "optionId")]
        option_id: String,
    },
    /// The turn was cancelled.
    Cancelled,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct NameValue {
    pub name: String,
    pub value: String,
}

/// A server given to the agent in `session/new` (values resolved for the process only, conception §7).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(untagged)]
pub enum McpServer {
    Http {
        #[serde(rename = "type")]
        kind: HttpKind,
        name: String,
        url: String,
        headers: Vec<NameValue>,
    },
    /// ACP's stdio servers carry no `type`.
    Stdio { name: String, command: String, args: Vec<String>, env: Vec<NameValue> },
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum HttpKind {
    Http,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn unknown_update_kind_is_kept_raw() {
        let unknown = json!({"sessionUpdate": "usage_update", "used": 5, "size": 200000});
        let u: SessionUpdate = serde_json::from_value(unknown.clone()).unwrap();
        assert_eq!(u, SessionUpdate::Other(unknown.clone()));
        assert_eq!(serde_json::to_value(&u).unwrap(), unknown);

        // A known kind that does not read (no `toolCallId`) is not an error either.
        let broken = json!({"sessionUpdate": "tool_call", "title": "?"});
        assert_eq!(serde_json::from_value::<SessionUpdate>(broken.clone()).unwrap(), SessionUpdate::Other(broken));

        // Unknown content inside a known kind, and unknown fields, are kept and written back as received.
        let chunk = json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "audio", "data": "AA==", "mimeType": "audio/wav"}, "_meta": {"x": 1}});
        let u: SessionUpdate = serde_json::from_value(chunk.clone()).unwrap();
        let SessionUpdate::AgentMessageChunk(c) = &u else { panic!("{u:?}") };
        assert!(matches!(c.content, ContentBlock::Other(_)));
        assert_eq!(c.extra["_meta"], json!({"x": 1}));
        assert_eq!(serde_json::to_value(&u).unwrap(), chunk);

        let call = json!({
            "sessionUpdate": "tool_call", "toolCallId": "t1", "title": "Modification de lib.rs", "kind": "edit",
            "status": "pending", "locations": [{"path": "/p/lib.rs", "line": 3}],
            "content": [{"type": "diff", "path": "/p/lib.rs", "oldText": "a", "newText": "b"}, {"type": "hologram"}],
            "rawInput": {"file_path": "/p/lib.rs"}
        });
        let SessionUpdate::ToolCall(t) = serde_json::from_value(call.clone()).unwrap() else { panic!() };
        assert_eq!((t.kind, t.status), (ToolKind::Edit, ToolCallStatus::Pending));
        assert!(matches!(&t.content[0], ToolCallContent::Diff(d) if d.old_text.as_deref() == Some("a")));
        assert_eq!(t.content[1], ToolCallContent::Other(json!({"type": "hologram"})));
        assert_eq!(serde_json::to_value(SessionUpdate::ToolCall(t)).unwrap(), call);

        // Unknown enum values do not fail the message.
        let kind: ToolKind = serde_json::from_value(json!("teleport")).unwrap();
        assert_eq!(kind, ToolKind::Other);
        assert_eq!(serde_json::from_value::<StopReason>(json!("out_of_coffee")).unwrap(), StopReason::Other);
    }

    #[test]
    fn wire_shapes() {
        let selected = PermissionOutcome::Selected { option_id: "allow".into() };
        assert_eq!(serde_json::to_value(selected).unwrap(), json!({"outcome": "selected", "optionId": "allow"}));
        assert_eq!(serde_json::to_value(PermissionOutcome::Cancelled).unwrap(), json!({"outcome": "cancelled"}));
        let stdio = McpServer::Stdio { name: "fs".into(), command: "/bin/fs".into(), args: vec![], env: vec![] };
        assert_eq!(serde_json::to_value(stdio).unwrap(), json!({"name": "fs", "command": "/bin/fs", "args": [], "env": []}));
        let http = McpServer::Http { kind: HttpKind::Http, name: "gh".into(), url: "https://x".into(), headers: vec![] };
        assert_eq!(serde_json::to_value(http).unwrap(), json!({"type": "http", "name": "gh", "url": "https://x", "headers": []}));
    }
}
