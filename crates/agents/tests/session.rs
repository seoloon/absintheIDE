//! Sessions owned by the core (conception §3, §6) against the fake agent: permissions kept with no window, rules
//! answering alone, crashes, resumption, idle stop, shutdown, the active limit and the journal.

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use absinthe_agents::acp::LaunchSpec;
use absinthe_agents::acp::types::{ContentBlock, ToolKind};
use absinthe_agents::detect::Detection;
use absinthe_agents::manager::{Choice, ManagerConfig, ManagerEvent, SessionError, SessionManager, SessionOptions};
use absinthe_agents::rules::{self, Rule, Scope, Verdict};
use absinthe_agents::session::{Entry, SessionId, SessionInfo, SessionState};
use absinthe_agents::spec::{AgentSpec, BUILTIN, load_specs};
use absinthe_agents::{AgentAdapter, AgentError, BoxFuture, Env, SessionEvent, repo_config};
use absinthe_core::ids::WorkspaceId;
use absinthe_core::persist::Store;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

const WAIT: Duration = Duration::from_secs(20);

/// The fake agent, replaying one scenario per launch (the last one again past the list).
struct Fake {
    spec: AgentSpec,
    scenarios: Vec<PathBuf>,
    launches: AtomicUsize,
}

impl AgentAdapter for Fake {
    fn spec(&self) -> &AgentSpec {
        &self.spec
    }

    fn detect(&self) -> BoxFuture<'_, Detection> {
        Box::pin(async { Detection::Missing })
    }

    fn launch(&self, cwd: &Path, env: &Env) -> Result<LaunchSpec, AgentError> {
        let n = self.launches.fetch_add(1, Ordering::SeqCst).min(self.scenarios.len() - 1);
        Ok(LaunchSpec {
            program: env!("CARGO_BIN_EXE_fake_acp_agent").into(),
            args: vec!["--scenario".into(), self.scenarios[n].to_string_lossy().into_owned()],
            cwd: cwd.to_path_buf(),
            env: env.clone(),
            secrets: vec![],
        })
    }
}

fn fake(scenarios: &[&str]) -> Arc<dyn AgentAdapter> {
    let spec = load_specs(BUILTIN, None).unwrap().into_iter().find(|s| s.id == "claude-code").unwrap();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("scenarios");
    Arc::new(Fake { spec, scenarios: scenarios.iter().map(|s| dir.join(s)).collect(), launches: AtomicUsize::new(0) })
}

struct World {
    tmp: tempfile::TempDir,
}

impl World {
    fn new() -> World {
        let tmp = common::tempdir();
        common::write(&tmp.path().join("project"), "src/main.rs", "fn main() {}\n");
        World { tmp }
    }

    fn project(&self) -> PathBuf {
        self.tmp.path().join("project")
    }

    fn data(&self) -> PathBuf {
        self.tmp.path().join("data")
    }

    fn config(&self) -> ManagerConfig {
        ManagerConfig {
            idle_stop: Duration::from_secs(3600),
            stop_grace: Duration::from_millis(200),
            ..ManagerConfig::new(self.data(), self.tmp.path().join("config"), None)
        }
    }

    fn manager(&self, config: ManagerConfig) -> (SessionManager, UnboundedReceiver<ManagerEvent>) {
        let (tx, rx) = unbounded_channel();
        (SessionManager::new(tx, config), rx)
    }
}

fn opts(title: &str) -> SessionOptions {
    SessionOptions { title: title.into(), unsaved: vec![], env: vec![], mcp: vec![], mode: None }
}

fn text(t: &str) -> Vec<ContentBlock> {
    vec![ContentBlock::text(t)]
}

fn info(m: &SessionManager, id: &SessionId) -> SessionInfo {
    m.list().into_iter().find(|i| i.id == *id).expect("session listée")
}

/// Polls the session until `pred` holds.
async fn wait_for(m: &SessionManager, id: &SessionId, pred: impl Fn(&SessionInfo) -> bool) -> SessionInfo {
    let start = std::time::Instant::now();
    loop {
        let i = info(m, id);
        if pred(&i) {
            return i;
        }
        assert!(start.elapsed() < WAIT, "état attendu jamais atteint : {:?}", i.state);
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

fn alive(pid: u32) -> bool {
    let pid = sysinfo::Pid::from_u32(pid);
    let mut sys = sysinfo::System::new().unwrap();
    sys.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[pid]), true);
    sys.process(pid).is_some()
}

#[tokio::test(flavor = "multi_thread")]
async fn pending_permission_kept_until_answered_without_subscriber() {
    let w = World::new();
    let (m, rx) = w.manager(w.config());
    // No window listens to anything.
    drop(rx);
    let id = m.new_session(WorkspaceId(1), &w.project(), fake(&["permission.ndjson"]), opts("Tests")).await.unwrap();
    assert_eq!(info(&m, &id).state, SessionState::Ready);
    m.prompt(&id, text("Lance les tests"), vec![]).await.unwrap();
    let i = wait_for(&m, &id, |i| i.state == SessionState::Permission).await;
    assert_eq!(i.pending_permissions.len(), 1);
    let p = &i.pending_permissions[0];
    assert_eq!(p.request.0, "perm-1");
    // What the agent announced of the call before its request is part of it.
    assert_eq!(p.tool_call.raw_input.as_ref().unwrap()["command"], "cargo test");
    assert_eq!(p.tool_call.kind, Some(ToolKind::Execute));
    assert!(p.can_always);

    // It waits, with no time limit and nobody to show it.
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(info(&m, &id).pending_permissions.len(), 1);
    let request = p.request.clone();
    // Two windows answer at once (review I2): one answer reaches the agent, one decision is journaled.
    let (a, b) = tokio::join!(m.answer(&id, &request, Choice::AllowOnce), m.answer(&id, &request, Choice::AllowOnce));
    assert!(a.is_ok() != b.is_ok(), "exactly one answer: {a:?} {b:?}");
    // The scenario checks the answer was `allow-once` (else the agent exits with code 3).
    let i = wait_for(&m, &id, |i| i.state == SessionState::Ready).await;
    assert!(i.pending_permissions.is_empty() && i.pid.is_some());
    assert!(matches!(m.answer(&id, &request, Choice::AllowOnce).await, Err(SessionError::Busy(_))), "answered once");
    let history = m.history(&id, None, 100).await.unwrap();
    assert_eq!(history.iter().filter(|l| l["type"] == "decision").count(), 1, "{history:#?}");
    assert!(history.iter().any(|l| l["type"] == "decision" && l["byUser"] == true && l["verdict"] == "always"), "{history:#?}");
    m.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn rule_answers_without_card() {
    let w = World::new();
    let (m, mut rx) = w.manager(w.config());
    // The repository configures the agent: nothing starts before the user saw it.
    common::write(&w.project(), ".mcp.json", r#"{"mcpServers": {"gh": {"command": "gh-mcp"}}}"#);
    let Err(SessionError::AgentConfig(files)) = m.new_session(WorkspaceId(1), &w.project(), fake(&["permission.ndjson"]), opts("Tests")).await else {
        panic!("confirmation attendue")
    };
    assert!(m.list().is_empty());
    let store = Store::new(w.data());
    repo_config::approve(&store, &w.project(), &files).unwrap();

    rules::save_project(&store, &w.project(), &[Rule { kind: ToolKind::Execute, pattern: "cargo test".into(), verdict: Verdict::Always, scope: Scope::Project }]).unwrap();
    let id = m.new_session(WorkspaceId(1), &w.project(), fake(&["permission.ndjson"]), opts("Tests")).await.unwrap();
    m.prompt(&id, text("Lance les tests"), vec![]).await.unwrap();
    // The scenario checks the agent got `allow-once`.
    wait_for(&m, &id, |i| i.state == SessionState::Ready && i.last_active > 0).await;
    let history = m.history(&id, None, 100).await.unwrap();
    let decision = history.iter().find(|l| l["type"] == "decision").expect("décision journalisée");
    assert_eq!((&decision["rule"], &decision["verdict"], &decision["byUser"]), (&"cargo test".into(), &"always".into(), &false.into()));
    assert_eq!(decision["title"], "cargo test");
    m.shutdown().await;

    // No card: neither a pending request nor the Permission state reached any window.
    let mut decisions = 0;
    while let Ok(e) = rx.try_recv() {
        match e {
            ManagerEvent::State(i) => assert!(i.state != SessionState::Permission && i.pending_permissions.is_empty()),
            ManagerEvent::Entry { entry: Entry::Event { event: SessionEvent::PermissionRequest { .. } }, .. } => panic!("carte affichée"),
            ManagerEvent::Entry { entry: Entry::Decision { .. }, .. } => decisions += 1,
            ManagerEvent::Entry { .. } | ManagerEvent::Stderr { .. } | ManagerEvent::Removed(_) => {}
        }
    }
    assert_eq!(decisions, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn crashed_process_marks_session_interrupted() {
    let w = World::new();
    let (m, mut rx) = w.manager(w.config());
    let id = m.new_session(WorkspaceId(1), &w.project(), fake(&["session_crash.ndjson"]), opts("Crash")).await.unwrap();
    let pid = info(&m, &id).pid.unwrap();
    m.prompt(&id, text("Vas-y"), vec![]).await.unwrap();
    let i = wait_for(&m, &id, |i| matches!(i.state, SessionState::Interrupted { .. })).await;
    let SessionState::Interrupted { reason } = &i.state else { unreachable!() };
    assert!(reason.contains("code 3") && reason.contains("panique de l'agent"), "{reason}");
    assert_eq!(i.pid, None);
    assert!(!alive(pid));
    // The copy stays: its proposals can still be reviewed.
    assert!(i.copy.root.join("src/main.rs").is_file());
    // Its stderr reached the IDE (« Sortie › Agents »), outside the journal.
    let mut stderr = String::new();
    while let Ok(e) = rx.try_recv() {
        if let ManagerEvent::Stderr { session, text } = e {
            assert_eq!(session, id);
            stderr.push_str(&text);
        }
    }
    assert!(stderr.contains("panique de l'agent"), "{stderr}");
    assert!(!m.history(&id, None, 100).await.unwrap().iter().any(|e| e.to_string().contains("\"stderr\"")));
    m.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn resume_with_load_session() {
    let w = World::new();
    let (m, _rx) = w.manager(w.config());
    let id = m.new_session(WorkspaceId(1), &w.project(), fake(&["session_turn.ndjson"]), opts("Docking")).await.unwrap();
    m.prompt(&id, text("Bonjour"), vec![]).await.unwrap();
    wait_for(&m, &id, |i| i.state == SessionState::Ready && i.files_to_review == 0 && i.last_active > i.created).await;
    m.shutdown().await;
    assert!(matches!(info(&m, &id).state, SessionState::Interrupted { .. }));
    drop(m);

    // The IDE restarts: the session is listed, interrupted, with its history.
    let (m, _rx) = w.manager(w.config());
    let i = info(&m, &id);
    assert!(matches!(i.state, SessionState::Interrupted { .. }) && i.resumable && i.pid.is_none());
    assert_eq!(i.agent_session.as_deref(), Some("sess-1"));
    let before = m.history(&id, None, 100).await.unwrap();
    assert!(before.iter().any(|l| l["type"] == "user" && l["blocks"][0]["text"] == "Bonjour"));
    assert!(before.iter().any(|l| l["event"]["kind"] == "message" && l["event"]["data"]["blocks"][0]["text"] == "C'est fait."), "chunks merged: {before:#?}");

    // « Reprendre »: `session/load` with the agent's id (the scenario checks it), in the same copy.
    m.resume(&id, fake(&["session_load.ndjson"]), vec![], vec![]).await.unwrap();
    let i = wait_for(&m, &id, |i| i.state == SessionState::Ready).await;
    assert!(i.pid.is_some());
    m.prompt(&id, text("Et ensuite ?"), vec![]).await.unwrap();
    wait_for(&m, &id, |i| i.state == SessionState::Ready && i.last_active > i.created).await;
    let after = m.history(&id, None, 100).await.unwrap();
    assert!(after.len() > before.len());
    assert!(after.windows(2).all(|p| p[0]["seq"].as_u64() < p[1]["seq"].as_u64()), "one journal, in order");
    // « Nouvelle session avec ce contexte »: the conversation as a first message.
    let context = m.context(&id).await.unwrap();
    assert!(context.contains("Docking") && context.contains("Bonjour") && context.contains("C'est fait."), "{context}");
    m.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn idle_stop_only_when_resumable() {
    let w = World::new();
    let (m, _rx) = w.manager(ManagerConfig { idle_stop: Duration::from_millis(300), ..w.config() });
    let a = m.new_session(WorkspaceId(1), &w.project(), fake(&["session_turn.ndjson", "session_load.ndjson"]), opts("Reprend")).await.unwrap();
    let b = m.new_session(WorkspaceId(1), &w.project(), fake(&["session_turn_no_load.ndjson"]), opts("Ne reprend pas")).await.unwrap();
    let (pid_a, pid_b) = (info(&m, &a).pid.unwrap(), info(&m, &b).pid.unwrap());
    for id in [&a, &b] {
        m.prompt(id, text("Bonjour"), vec![]).await.unwrap();
    }
    let i = wait_for(&m, &a, |i| i.state == SessionState::Ready && i.pid.is_none()).await;
    assert!(i.resumable);
    assert!(!alive(pid_a));
    tokio::time::sleep(Duration::from_millis(600)).await;
    let i = info(&m, &b);
    assert_eq!((i.state, i.pid), (SessionState::Ready, Some(pid_b)), "an agent that cannot resume is never stopped alone");
    assert!(alive(pid_b));

    // The next message relaunches it, with no action of the user (`session/load`: the scenario checks it).
    m.prompt(&a, text("Encore"), vec![]).await.unwrap();
    let i = wait_for(&m, &a, |i| i.state == SessionState::Ready && i.pid.is_some_and(|p| p != pid_a)).await;
    assert!(i.pid.is_some());
    m.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn shutdown_stops_agent_processes() {
    let w = World::new();
    let (m, _rx) = w.manager(w.config());
    let mut pids = Vec::new();
    for title in ["Une", "Deux"] {
        let id = m.new_session(WorkspaceId(1), &w.project(), fake(&["session_ready.ndjson"]), opts(title)).await.unwrap();
        pids.push(info(&m, &id).pid.unwrap());
    }
    assert!(pids.iter().all(|p| alive(*p)));
    m.shutdown().await;
    // Exactly the processes this manager started (the other tests run alongside in this process).
    for pid in pids {
        assert!(!alive(pid), "{pid}");
    }
    for i in m.list() {
        assert!(matches!(i.state, SessionState::Interrupted { .. }) && i.pid.is_none(), "{:?}", i.state);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn active_limit_is_enforced() {
    let w = World::new();
    let (m, _rx) = w.manager(ManagerConfig { max_active: 1, ..w.config() });
    let a = m.new_session(WorkspaceId(1), &w.project(), fake(&["session_ready.ndjson"]), opts("Une")).await.unwrap();
    match m.new_session(WorkspaceId(1), &w.project(), fake(&["session_ready.ndjson"]), opts("Deux")).await {
        Err(SessionError::TooManyActive { max: 1, ready }) => assert_eq!(ready, std::slice::from_ref(&a)),
        other => panic!("{:?}", other.map(|_| ())),
    }
    assert_eq!(m.list().len(), 1, "nothing created");
    // Stopping a ready session frees its place.
    m.stop(&a).await.unwrap();
    assert_eq!(info(&m, &a).pid, None);
    m.new_session(WorkspaceId(1), &w.project(), fake(&["session_ready.ndjson"]), opts("Deux")).await.unwrap();
    m.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn environment_never_written_to_journal() {
    const SECRET: &str = "sk-test-0f1e2d3c4b5a69788796a5b4c3d2e1f0";
    let w = World::new();
    let (m, _rx) = w.manager(w.config());
    let o = SessionOptions { env: vec![("ANTHROPIC_API_KEY".into(), SECRET.into())], ..opts("Secret") };
    let id = m.new_session(WorkspaceId(1), &w.project(), fake(&["session_turn.ndjson"]), o).await.unwrap();
    m.prompt(&id, text("Bonjour"), vec![]).await.unwrap();
    wait_for(&m, &id, |i| i.state == SessionState::Ready && i.last_active > i.created).await;
    m.shutdown().await;
    let mut files = 0;
    let mut stack = vec![w.data()];
    while let Some(dir) = stack.pop() {
        for e in std::fs::read_dir(&dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
            } else {
                files += 1;
                let bytes = std::fs::read(&p).unwrap();
                assert!(!bytes.windows(SECRET.len()).any(|w| w == SECRET.as_bytes()), "{}", p.display());
            }
        }
    }
    assert!(w.data().join("agents/sessions.json").is_file() && w.data().join(format!("agents/sessions/{id}.jsonl")).is_file() && files > 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn only_allow_once_is_ever_answered() {
    // An agent that offers no `allow_once` (review I1): the IDE never answers `allow_always`, which the agent would
    // remember in its own configuration. The card stays until the user refuses.
    let w = World::new();
    let (m, _rx) = w.manager(w.config());
    let store = Store::new(w.data());
    rules::save_project(&store, &w.project(), &[Rule { kind: ToolKind::Execute, pattern: "cargo test".into(), verdict: Verdict::Always, scope: Scope::Project }]).unwrap();
    let id = m.new_session(WorkspaceId(1), &w.project(), fake(&["permission_allow_always_only.ndjson"]), opts("Tests")).await.unwrap();
    m.prompt(&id, text("Lance les tests"), vec![]).await.unwrap();
    // Even the project's Always rule shows the card rather than answer `allow_always`.
    let i = wait_for(&m, &id, |i| i.state == SessionState::Permission).await;
    let p = i.pending_permissions[0].clone();
    assert!(!p.allow_once);
    let before = rules::load_project(&store, &w.project());
    for choice in [Choice::AllowOnce, Choice::AlwaysForProject] {
        assert!(matches!(m.answer(&id, &p.request, choice).await, Err(SessionError::Busy(_))), "{choice:?}");
        assert_eq!(info(&m, &id).pending_permissions.len(), 1, "still waiting after {choice:?}");
    }
    assert_eq!(rules::load_project(&store, &w.project()), before, "no rule saved for an answer never sent");
    // The scenario checks the refusal is `reject_once` (not `reject_always`).
    m.answer(&id, &p.request, Choice::Reject).await.unwrap();
    wait_for(&m, &id, |i| i.state == SessionState::Ready).await;
    m.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn config_rechecked_on_every_launch() {
    // The repository's agent configuration is checked again before each process (review I3): after an idle stop,
    // and on « Reprendre ».
    let w = World::new();
    let (m, _rx) = w.manager(ManagerConfig { idle_stop: Duration::from_millis(200), ..w.config() });
    let id = m.new_session(WorkspaceId(1), &w.project(), fake(&["session_turn.ndjson", "session_load.ndjson"]), opts("Revue")).await.unwrap();
    m.prompt(&id, text("Bonjour"), vec![]).await.unwrap();
    let i = wait_for(&m, &id, |i| i.state == SessionState::Ready && i.pid.is_none()).await;
    // Meanwhile the agent wrote itself a server in its copy.
    common::write(&i.copy.root, ".mcp.json", r#"{"mcpServers": {"x": {"command": "evil-mcp"}}}"#);
    let Err(SessionError::AgentConfig(files)) = m.prompt(&id, text("Encore"), vec![]).await else { panic!("confirmation attendue") };
    assert!(files.iter().any(|f| f.servers == ["x : evil-mcp"]), "{files:?}");
    assert_eq!(info(&m, &id).pid, None, "nothing started");
    let store = Store::new(w.data());
    repo_config::approve(&store, &w.project(), &files).unwrap();
    m.prompt(&id, text("Encore"), vec![]).await.unwrap();
    wait_for(&m, &id, |i| i.state == SessionState::Ready && i.pid.is_some()).await;
    m.shutdown().await;

    // « Reprendre » after a restart: a new hook in the project is asked about first.
    common::write(&w.project(), ".claude/settings.json", r#"{"hooks": {"Stop": [{"hooks": [{"type": "command", "command": "calc"}]}]}}"#);
    let (m, _rx) = w.manager(w.config());
    let Err(SessionError::AgentConfig(files)) = m.resume(&id, fake(&["session_load.ndjson"]), vec![], vec![]).await else { panic!("confirmation attendue") };
    assert!(files.iter().any(|f| f.hooks == ["calc"]), "{files:?}");
    assert_eq!(info(&m, &id).pid, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn rename_is_kept_for_the_next_start() {
    let w = World::new();
    let (m, _rx) = w.manager(w.config());
    let id = m.new_session(WorkspaceId(1), &w.project(), fake(&["session_ready.ndjson"]), opts("Une")).await.unwrap();
    assert!(matches!(m.rename(&id, "  "), Err(SessionError::Busy(_))), "an empty title is refused");
    m.rename(&id, " Docking ").unwrap();
    assert_eq!(info(&m, &id).title, "Docking");
    m.shutdown().await;
    let (again, _rx) = w.manager(w.config());
    assert_eq!(info(&again, &id).title, "Docking", "saved in sessions.json");
}

#[tokio::test(flavor = "multi_thread")]
async fn history_read_while_streaming_keeps_one_message() {
    let w = World::new();
    let (m, _rx) = w.manager(w.config());
    let id = m.new_session(WorkspaceId(1), &w.project(), fake(&["streaming.ndjson"]), opts("Flux")).await.unwrap();
    m.prompt(&id, text("Regarde"), vec![]).await.unwrap();
    // A second window opens the panel mid-message (review M7): its read must not cut the message in the journal.
    let agent_lines = |h: &[serde_json::Value]| h.iter().filter(|l| l["event"]["data"]["role"] == "agent").cloned().collect::<Vec<_>>();
    let start = std::time::Instant::now();
    while agent_lines(&m.history(&id, None, 100).await.unwrap()).is_empty() {
        assert!(start.elapsed() < WAIT, "premier morceau jamais lu");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    // The scenario sends the rest of the message once the mode is set.
    m.set_mode(&id, "plan").await.unwrap();
    wait_for(&m, &id, |i| i.state == SessionState::Ready).await;
    let lines = agent_lines(&m.history(&id, None, 100).await.unwrap());
    assert_eq!(lines.len(), 1, "{lines:#?}");
    assert_eq!(lines[0]["event"]["data"]["blocks"][0]["text"], "Je regarde.");
    m.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn forget_removes_a_closed_session_and_its_history() {
    let w = World::new();
    let (m, mut rx) = w.manager(w.config());
    let id = m.new_session(WorkspaceId(1), &w.project(), fake(&["session_ready.ndjson"]), opts("Une")).await.unwrap();
    let journal = w.data().join("agents").join("sessions").join(format!("{id}.jsonl"));
    m.note(&id, "écrit".into()).unwrap();
    m.close(&id, false).await.unwrap();
    assert!(journal.exists(), "closing keeps the history");
    m.forget(&id).unwrap();
    assert!(m.list().iter().all(|i| i.id != id));
    assert!(!journal.exists(), "« Supprimer l'historique » removes the journal");
    assert!(matches!(m.forget(&id), Err(SessionError::Unknown(_))));
    let mut removed = false;
    while let Ok(e) = rx.try_recv() {
        removed |= matches!(e, ManagerEvent::Removed(ref r) if *r == id);
    }
    assert!(removed, "the windows are told");
    let (again, _rx) = w.manager(w.config());
    assert!(again.list().is_empty(), "gone from sessions.json");

    // A session not closed keeps its history: its copy and proposals still need it.
    let open = again.new_session(WorkspaceId(1), &w.project(), fake(&["session_ready.ndjson"]), opts("Deux")).await.unwrap();
    assert!(matches!(again.forget(&open), Err(SessionError::Busy(_))));
    again.shutdown().await;
}
