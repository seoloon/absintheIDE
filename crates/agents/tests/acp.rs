//! The ACP client against the fake agent (`fake_acp_agent`), which replays the scenarios of `tests/scenarios`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use absinthe_agents::acp::types::{ContentBlock, McpServer, NameValue, PermissionOptionKind, PermissionOutcome, StopReason, ToolCallContent, ToolKind};
use absinthe_agents::acp::{AcpClient, LaunchSpec};
use absinthe_agents::{AgentError, Role, SessionEvent};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tokio::time::timeout;

const WAIT: Duration = Duration::from_secs(20);

struct Agent {
    client: Arc<AcpClient>,
    events: UnboundedReceiver<SessionEvent>,
    dir: tempfile::TempDir,
}

impl Agent {
    async fn next(&mut self) -> SessionEvent {
        timeout(WAIT, self.events.recv()).await.expect("événement attendu").expect("canal fermé")
    }
}

fn scenario(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("scenarios").join(name)
}

fn start(name: &str) -> Agent {
    let dir = tempfile::tempdir().unwrap();
    let (tx, events) = unbounded_channel();
    let launch = LaunchSpec {
        program: env!("CARGO_BIN_EXE_fake_acp_agent").into(),
        args: vec!["--scenario".into(), scenario(name).to_string_lossy().into_owned()],
        cwd: dir.path().to_path_buf(),
        ..LaunchSpec::default()
    };
    Agent { client: Arc::new(AcpClient::spawn(launch, tx).unwrap()), events, dir }
}

/// `initialize` and `session/new`, which every scenario starts with.
async fn ready(name: &str) -> Agent {
    let a = start(name);
    timeout(WAIT, a.client.initialize()).await.unwrap().unwrap();
    let s = timeout(WAIT, a.client.new_session(a.dir.path(), &[])).await.unwrap().unwrap();
    assert_eq!(s.id, "sess-1");
    a
}

fn prompt(a: &Agent, text: &str) -> tokio::task::JoinHandle<Result<StopReason, AgentError>> {
    let client = a.client.clone();
    let blocks = vec![ContentBlock::text(text)];
    tokio::spawn(async move { timeout(WAIT, client.prompt(blocks)).await.expect("tour sans fin") })
}

#[tokio::test(flavor = "multi_thread")]
async fn initialize_and_new_session() {
    let mut a = start("initialize_and_new_session.ndjson");
    let caps = timeout(WAIT, a.client.initialize()).await.unwrap().unwrap();
    assert!(caps.load_session && caps.prompt_caps.embedded_context && caps.mcp_caps.http && !caps.mcp_caps.sse);
    assert_eq!(caps.auth_methods[0].id, "claude-login");
    // The scenario checks the IDE announced neither `fs` nor `terminal`, and that the MCP servers were sent as given.
    let mcp = [McpServer::Stdio {
        name: "github".into(),
        command: "/bin/gh-mcp".into(),
        args: vec!["--stdio".into()],
        env: vec![NameValue { name: "GITHUB_TOKEN".into(), value: "ghp_x".into() }],
    }];
    let s = timeout(WAIT, a.client.new_session(a.dir.path(), &mcp)).await.unwrap().unwrap();
    assert_eq!(s.id, "sess-1");
    assert_eq!(a.client.session_id().as_deref(), Some("sess-1"));
    let modes = s.modes.unwrap();
    assert_eq!(modes.current_mode_id, "default");
    assert_eq!(modes.available_modes.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["default", "acceptEdits", "plan"]);
    timeout(WAIT, a.client.set_mode("plan")).await.unwrap().unwrap();
    assert_eq!(a.next().await, SessionEvent::Mode("plan".into()));
    assert!(a.client.pid().is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn full_turn_with_tool_call_and_plan() {
    let mut a = ready("full_turn.ndjson").await;
    let turn = prompt(&a, "Ajoute une fonction");
    let SessionEvent::Plan(plan) = a.next().await else { panic!() };
    assert_eq!(plan.iter().map(|e| e.status.as_str()).collect::<Vec<_>>(), ["in_progress", "pending"]);
    let SessionEvent::ToolCall(call) = a.next().await else { panic!() };
    assert_eq!((call.tool_call_id.as_str(), call.kind), ("t1", ToolKind::Edit));
    let ToolCallContent::Diff(diff) = &call.content[0] else { panic!() };
    assert_eq!((diff.path.as_str(), diff.old_text.as_deref()), ("src/lib.rs", None));
    let SessionEvent::ToolCallUpdate(update) = a.next().await else { panic!() };
    assert_eq!(update.tool_call_id, "t1");
    // The agent wrote in its own folder (the session copy): the file is there when the update says so.
    assert_eq!(std::fs::read_to_string(a.dir.path().join("src/lib.rs")).unwrap(), "pub fn ajout() {}\n");
    assert_eq!(a.next().await, SessionEvent::Message { role: Role::Thought, blocks: vec![ContentBlock::text("Je relis lib.rs.")] });
    assert_eq!(a.next().await, SessionEvent::Message { role: Role::Agent, blocks: vec![ContentBlock::text("C'est fait.")] });
    let SessionEvent::Raw(raw) = a.next().await else { panic!() };
    assert_eq!(raw["sessionUpdate"], "usage_update");
    let SessionEvent::Commands(commands) = a.next().await else { panic!() };
    assert_eq!(commands[0].name, "compact");
    assert_eq!(turn.await.unwrap().unwrap(), StopReason::EndTurn);
    assert_eq!(a.next().await, SessionEvent::Finished(StopReason::EndTurn));
    // The agent also ran a command in its folder (`git init`, as it would run `cargo test`).
    assert!(a.dir.path().join("sous-depot").join(".git").is_dir());
}

#[tokio::test(flavor = "multi_thread")]
async fn auth_required_is_reported_then_authenticate() {
    let a = start("auth_required.ndjson");
    let caps = timeout(WAIT, a.client.initialize()).await.unwrap().unwrap();
    assert_eq!(caps.auth_methods[0].id, "oauth-personal");
    let err = timeout(WAIT, a.client.new_session(a.dir.path(), &[])).await.unwrap().unwrap_err();
    assert!(err.is_auth_required(), "{err:?}");
    assert_eq!(err.to_string(), "l'agent demande une connexion : Authentication required");
    assert_eq!(a.client.session_id(), None);
    timeout(WAIT, a.client.authenticate("oauth-personal")).await.unwrap().unwrap();
    let s = timeout(WAIT, a.client.new_session(a.dir.path(), &[])).await.unwrap().unwrap();
    assert_eq!(s.id, "sess-1");
}

#[tokio::test(flavor = "multi_thread")]
async fn unreadable_permission_request_is_refused_and_shown() {
    let mut a = ready("bad_permission.ndjson").await;
    let turn = prompt(&a, "Fais-le");
    // Refused with -32602 (checked by the scenario) and shown raw, not dropped.
    let SessionEvent::Raw(raw) = a.next().await else { panic!() };
    assert_eq!(raw["method"], "session/request_permission");
    assert_eq!(turn.await.unwrap().unwrap(), StopReason::EndTurn);
    assert_eq!(a.next().await, SessionEvent::Finished(StopReason::EndTurn));
}

#[tokio::test(flavor = "multi_thread")]
async fn failed_load_keeps_no_session() {
    let a = start("load_fails.ndjson");
    timeout(WAIT, a.client.initialize()).await.unwrap().unwrap();
    let err = timeout(WAIT, a.client.load_session("ancienne", a.dir.path(), &[])).await.unwrap().unwrap_err();
    assert!(matches!(&err, AgentError::Rpc { code: -32602, .. }), "{err:?}");
    assert_eq!(a.client.session_id(), None);
    assert_eq!(a.client.prompt(vec![ContentBlock::text("?")]).await.unwrap_err(), AgentError::NoSession);
}

#[tokio::test(flavor = "multi_thread")]
async fn permission_roundtrip() {
    let mut a = ready("permission.ndjson").await;
    let turn = prompt(&a, "Lance les tests");
    let SessionEvent::ToolCall(call) = a.next().await else { panic!() };
    assert_eq!(call.kind, ToolKind::Execute);
    let SessionEvent::PermissionRequest { id, tool_call, options } = a.next().await else { panic!() };
    assert_eq!(tool_call.tool_call_id, "t2");
    assert_eq!(options.iter().map(|o| o.kind).collect::<Vec<_>>(), [PermissionOptionKind::AllowOnce, PermissionOptionKind::AllowAlways, PermissionOptionKind::RejectOnce]);
    // The turn waits for the answer (no time limit): nothing else comes until then.
    assert!(timeout(Duration::from_millis(300), a.events.recv()).await.is_err());
    // The scenario checks the answer received; a wrong one makes the fake agent exit with code 3.
    a.client.answer_permission(id.clone(), PermissionOutcome::Selected { option_id: "allow-once".into() }).await.unwrap();
    // Answered once: a second answer never reaches the agent.
    assert_eq!(a.client.answer_permission(id, PermissionOutcome::Cancelled).await, Err(AgentError::NotWaiting));
    let SessionEvent::ToolCallUpdate(done) = a.next().await else { panic!() };
    assert_eq!(done.tool_call_id, "t2");
    assert_eq!(turn.await.unwrap().unwrap(), StopReason::EndTurn);
}

#[tokio::test(flavor = "multi_thread")]
async fn unsupported_client_method_is_refused() {
    let mut a = ready("unsupported.ndjson").await;
    // The fake agent asks for `fs/read_text_file` and `terminal/create`, expects « method not found » for both, then
    // ends the turn: no event reaches the session for them.
    let turn = prompt(&a, "Lis /etc/passwd");
    assert_eq!(turn.await.unwrap().unwrap(), StopReason::EndTurn);
    assert_eq!(a.next().await, SessionEvent::Finished(StopReason::EndTurn));
}

#[tokio::test(flavor = "multi_thread")]
async fn exit_is_reported_with_stderr_tail() {
    let mut a = start("exit.ndjson");
    timeout(WAIT, a.client.initialize()).await.unwrap().unwrap();
    // The process dies while `session/new` waits: the request fails instead of waiting forever.
    let err = timeout(WAIT, a.client.new_session(a.dir.path(), &[])).await.unwrap().unwrap_err();
    assert_eq!(err, AgentError::Exited);
    // Its stderr as it comes (« Sortie › Agents »), then the end with the tail.
    let mut text = String::new();
    let (code, stderr_tail) = loop {
        match a.next().await {
            SessionEvent::Stderr(t) => text.push_str(&t),
            SessionEvent::Exited { code, stderr_tail } => break (code, stderr_tail),
            e => panic!("{e:?}"),
        }
    };
    assert!(text.contains("Erreur : jeton expiré"), "{text}");
    assert_eq!(code, Some(3));
    assert!(stderr_tail.contains("Erreur : jeton expiré"), "{stderr_tail}");
    assert_eq!(a.client.set_mode("plan").await.unwrap_err(), AgentError::NoSession);
    assert_eq!(a.client.initialize().await.unwrap_err(), AgentError::Exited);
}

#[tokio::test(flavor = "multi_thread")]
async fn cancel_stops_turn() {
    let mut a = ready("cancel.ndjson").await;
    let turn = prompt(&a, "Réécris tout");
    let SessionEvent::Message { role: Role::Agent, .. } = a.next().await else { panic!() };
    let SessionEvent::PermissionRequest { .. } = a.next().await else { panic!() };
    // `session/cancel`, then the waiting permission answered `cancelled` (checked by the scenario).
    a.client.cancel().await.unwrap();
    assert_eq!(turn.await.unwrap().unwrap(), StopReason::Cancelled);
    assert_eq!(a.next().await, SessionEvent::Finished(StopReason::Cancelled));
}

#[tokio::test(flavor = "multi_thread")]
async fn dropping_the_client_stops_the_agent() {
    // The fake agent hangs after `initialize`: only the kill ends it.
    let a = start("hang.ndjson");
    timeout(WAIT, a.client.initialize()).await.unwrap().unwrap();
    let Agent { client, mut events, dir: _dir } = a;
    drop(client);
    let SessionEvent::Exited { .. } = timeout(WAIT, events.recv()).await.unwrap().unwrap() else { panic!() };
}
