use std::io::Write;

use absinthe_core::logging::{RotatingLog, crash_report, redact, tail};

#[test]
fn secrets_are_redacted() {
    for (line, secret) in [
        ("push with ghp_abcdefghijklmnopqrstuvwxyz0123456789", "ghp_abc"),
        ("token github_pat_11AAAAAAA0abcdefghij_klmnop", "github_pat_11"),
        ("key sk-ant-api03-abcdefghijklmnopqrstu", "sk-ant-api03"),
        ("key sk-proj-abcdefghijklmnopqrstuvwx", "sk-proj-abc"),
        ("aws AKIAIOSFODNN7EXAMPLE", "AKIAIOSFODNN7"),
        ("slack xoxb-1234567890-abcdefghij", "xoxb-1234"),
        ("jwt eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.c2lnbmF0dXJl", "eyJhbGci"),
        ("Authorization: Bearer abc.def-ghi123", "abc.def"),
        ("Authorization: Basic dXNlcjpodW50ZXIy", "dXNlcjpo"),
        ("clone https://alice:hunter2@example.com/r.git", "hunter2"),
        ("clone https://oauthtoken123@example.com/r.git", "oauthtoken123"),
        ("PGPASSWORD=hunter2 psql", "hunter2"),
        ("{\"password\": \"hunter2\"}", "hunter2"),
        ("?access_token=abc123&x=1", "abc123"),
        ("client_secret: s3cr3t", "s3cr3t"),
    ] {
        let out = redact(line);
        assert!(!out.contains(secret), "{line} -> {out}");
        assert!(out.contains("***"), "{line} -> {out}");
    }
    assert_eq!(redact("opened C:/p/src/main.rs in 3 ms"), "opened C:/p/src/main.rs in 3 ms");
}

#[test]
fn rotation_caps_files_and_size_and_redacts() {
    let dir = tempfile::tempdir().unwrap();
    for day in 1..=9 {
        std::fs::write(dir.path().join(format!("absinthe-2026-01-0{day}.log")), vec![b'a'; 100]).unwrap();
    }
    let mut log = RotatingLog::new(dir.path().to_path_buf(), 7, 4000);
    log.write_all(b"password=hunter2\n").unwrap();
    for _ in 0..200 {
        log.write_all(&[b'x'; 99]).unwrap();
        log.write_all(b"\n").unwrap();
    }
    let files: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().path()).collect();
    let size: u64 = files.iter().map(|f| f.metadata().unwrap().len()).sum();
    assert!(files.len() <= 7, "{} files", files.len());
    assert!(size <= 4000, "{size} bytes");
    assert!(!files.iter().any(|f| std::fs::read_to_string(f).unwrap().contains("hunter2")));
}

#[test]
fn tail_returns_the_newest_lines_across_files() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("absinthe-2026-01-01.log"), "a\nb\n").unwrap();
    std::fs::write(dir.path().join("absinthe-2026-01-02.log"), "c\n").unwrap();
    assert_eq!(tail(dir.path(), 2), "b\nc");
}

#[test]
fn a_crash_report_holds_the_message_and_the_log_end_without_secrets() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("absinthe-2026-01-02.log"), "last line\n").unwrap();
    let file = crash_report(dir.path(), "boom token=hunter2", "trace here", "0.1.0").unwrap();
    let text = std::fs::read_to_string(file).unwrap();
    assert!(text.contains("boom") && text.contains("trace here") && text.contains("last line") && text.contains("0.1.0"));
    assert!(!text.contains("hunter2"));
}

#[test]
fn literal_secrets_are_found_and_keychain_references_are_not() {
    use absinthe_core::logging::has_literal_secret;
    for text in [
        r#"env = { DB_PASSWORD = "hunter2" }"#,
        r#"token = "abc123""#,
        r#"headers = { Authorization = "Bearer abcdef123456" }"#,
        r#"headers = { Authorization = "abcdef123456" }"#,
        r#"headers = { X-Api-Key = "abcdef" }"#,
        r#"AWS_SECRET_ACCESS_KEY = "abcdef""#,
        r#"url = "postgres://u:hunter2@host/db""#,
    ] {
        assert!(has_literal_secret(text), "{text}");
    }
    for text in [
        r#"env = { TOKEN = { secret = "mcp:fs:TOKEN" } }"#,
        r#"headers = { Authorization = { secret = "mcp:web:Authorization" } }"#,
        "[server.env.TOKEN]\nsecret = \"mcp:fs:TOKEN\"",
        r#"{"theme": "light", "keybindings": {"save": "Ctrl+S"}}"#,
    ] {
        assert!(!has_literal_secret(text), "{text}");
    }
}
