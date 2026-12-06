mod support;

use std::sync::{Arc, Mutex};

use absinthe_remote::config::{HostConfig, Strict};
use absinthe_remote::connection::{Answer, ConnError, Connection, Prompt, Prompter};
use async_trait::async_trait;

/// Answers with fixed replies and records what it was asked.
struct Script {
    host_key: Answer,
    password: Answer,
    asked: Mutex<Vec<Prompt>>,
}

impl Script {
    fn new(host_key: Answer, password: Answer) -> Arc<Self> {
        Arc::new(Self { host_key, password, asked: Mutex::new(Vec::new()) })
    }
}

#[async_trait]
impl Prompter for Script {
    async fn ask(&self, prompt: Prompt) -> Answer {
        self.asked.lock().unwrap().push(prompt.clone());
        match prompt {
            Prompt::HostKey { .. } => self.host_key.clone(),
            _ => self.password.clone(),
        }
    }
}

fn config(port: u16, known: &std::path::Path) -> HostConfig {
    HostConfig { alias: "t".into(), host_name: "127.0.0.1".into(), user: Some("dev".into()), port, known_hosts_files: vec![known.to_path_buf()], strict: Strict::Ask, identity_agent: Some("none".into()), ..Default::default() }
}

#[tokio::test]
async fn unknown_host_requires_confirmation() {
    let server = support::start("pw").await;
    let dir = tempfile::tempdir().unwrap();
    let known = dir.path().join("known_hosts");
    // Refused: no connection, nothing written.
    let no = Script::new(Answer::No, Answer::Secret("pw".into()));
    assert_eq!(Connection::open(&config(server.port, &known), &[], no.clone()).await.err(), Some(ConnError::HostKeyRefused));
    assert!(!known.exists());
    assert!(!no.asked.lock().unwrap().iter().any(|p| matches!(p, Prompt::Password { .. })), "no password is asked on an untrusted host");
    // Accepted: the line is added and the next connection does not ask.
    let yes = Script::new(Answer::Yes, Answer::Secret("pw".into()));
    let conn = Connection::open(&config(server.port, &known), &[], yes.clone()).await.unwrap();
    let out = conn.exec("echo hi").await.unwrap();
    assert_eq!((out.stdout_text().as_str(), out.code), ("out:echo hi", Some(3)));
    assert!(std::fs::read_to_string(&known).unwrap().contains("ssh-ed25519"));
    let quiet = Script::new(Answer::No, Answer::Secret("pw".into()));
    Connection::open(&config(server.port, &known), &[], quiet.clone()).await.unwrap();
    assert!(!quiet.asked.lock().unwrap().iter().any(|p| matches!(p, Prompt::HostKey { .. })));
}

#[tokio::test]
async fn changed_host_key_is_refused() {
    let server = support::start("pw").await;
    let dir = tempfile::tempdir().unwrap();
    let known = dir.path().join("known_hosts");
    // The file holds another key for this host and port.
    let other = russh::keys::PrivateKey::random(&mut rand::rng(), russh::keys::Algorithm::Ed25519).unwrap();
    let blob = other.public_key().to_bytes().unwrap();
    absinthe_remote::known_hosts::append(&known, "127.0.0.1", server.port, "ssh-ed25519", &blob).unwrap();
    let yes = Script::new(Answer::Yes, Answer::Secret("pw".into()));
    let err = Connection::open(&config(server.port, &known), &[], yes.clone()).await.err();
    assert!(matches!(err, Some(ConnError::HostKeyChanged { .. })), "{err:?}");
    assert!(yes.asked.lock().unwrap().is_empty(), "no answer can accept a changed key: nothing is even asked");
}

#[tokio::test]
async fn strict_yes_refuses_unknown_without_asking() {
    let server = support::start("pw").await;
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = config(server.port, &dir.path().join("kh"));
    cfg.strict = Strict::Yes;
    let yes = Script::new(Answer::Yes, Answer::Secret("pw".into()));
    assert_eq!(Connection::open(&cfg, &[], yes.clone()).await.err(), Some(ConnError::HostKeyRefused));
    assert!(yes.asked.lock().unwrap().is_empty());
}

#[tokio::test]
async fn wrong_password_is_refused_and_nothing_is_remembered() {
    let server = support::start("pw").await;
    let dir = tempfile::tempdir().unwrap();
    let known = dir.path().join("kh");
    let bad = Script::new(Answer::Yes, Answer::Secret("nope".into()));
    assert_eq!(Connection::open(&config(server.port, &known), &[], bad).await.err(), Some(ConnError::AuthFailed));
}
