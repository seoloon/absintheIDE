//! `RemoteFs` and `exec` against a real sshd (`crates/remote/tests/sshd`): run with
//! `docker run -d --rm -p 127.0.0.1:2222:22 absinthe-test-sshd` and `ABSINTHE_TEST_SSHD=127.0.0.1:2222`.
use std::path::Path;
use std::sync::Arc;

use absinthe_core::fs::Fs;
use absinthe_remote::config::HostConfig;
use absinthe_remote::connection::{Answer, Connection, Prompt, Prompter, shell_quote};
use absinthe_remote::fs::RemoteFs;
use async_trait::async_trait;

struct Yes;

#[async_trait]
impl Prompter for Yes {
    async fn ask(&self, p: Prompt) -> Answer {
        match p {
            Prompt::HostKey { .. } => Answer::Yes,
            _ => Answer::Secret("dev".into()),
        }
    }
}

async fn connect() -> Option<(Arc<Connection>, tempfile::TempDir)> {
    let addr = std::env::var("ABSINTHE_TEST_SSHD").ok()?;
    let (host, port) = addr.rsplit_once(':')?;
    let dir = tempfile::tempdir().unwrap();
    let cfg = HostConfig { alias: "sshd".into(), host_name: host.into(), user: Some("dev".into()), port: port.parse().ok()?, known_hosts_files: vec![dir.path().join("kh")], identity_agent: Some("none".into()), ..Default::default() };
    Some((Connection::open(&cfg, &[], Arc::new(Yes)).await.expect("connect"), dir))
}

#[tokio::test]
#[ignore = "needs ABSINTHE_TEST_SSHD (a Docker sshd)"]
async fn remote_fs_contract() {
    let Some((conn, _keep)) = connect().await else { return };
    let fs = RemoteFs::new(conn.clone());
    let base = format!("/home/dev/t-{}", std::process::id());
    let p = |rel: &str| std::path::PathBuf::from(format!("{base}/{rel}"));
    fs.create_dir(Path::new(&base)).await.unwrap();
    // create: refuses to overwrite
    fs.create_file(&p("a.txt")).await.unwrap();
    assert!(fs.create_file(&p("a.txt")).await.is_err());
    assert!(fs.create_dir(&p("a.txt")).await.is_err());
    // atomic write: content readable, no temporary file left, mode bits kept
    fs.write_atomic(&p("a.txt"), b"one").await.unwrap();
    conn.exec(&format!("chmod 755 {}", shell_quote(&format!("{base}/a.txt")))).await.unwrap();
    fs.write_atomic(&p("a.txt"), "deux é".as_bytes()).await.unwrap();
    assert_eq!(fs.read(&p("a.txt")).await.unwrap(), "deux é".as_bytes());
    let mode = conn.exec(&format!("stat -c %a {}", shell_quote(&format!("{base}/a.txt")))).await.unwrap().stdout_text();
    assert_eq!(mode.trim(), "755", "an executable script stays executable");
    // rename: no overwrite
    fs.create_file(&p("b.txt")).await.unwrap();
    assert!(fs.rename(&p("a.txt"), &p("b.txt")).await.is_err());
    fs.rename(&p("a.txt"), &p("c.txt")).await.unwrap();
    // read_dir: kinds, a symlink to a folder is a folder and a link
    fs.create_dir(&p("sub")).await.unwrap();
    conn.exec(&format!("ln -s {0}/sub {0}/link", shell_quote(&base))).await.unwrap();
    let mut entries = fs.read_dir(Path::new(&base)).await.unwrap();
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    let got: Vec<_> = entries.iter().map(|e| (e.name.as_str(), e.is_dir, e.is_symlink)).collect();
    assert_eq!(got, [("b.txt", false, false), ("c.txt", false, false), ("link", true, true), ("sub", true, false)], "no `.tmp` is left behind");
    // writing through a link keeps the link
    conn.exec(&format!("ln -s {0}/c.txt {0}/l2", shell_quote(&base))).await.unwrap();
    fs.write_atomic(&p("l2"), b"via link").await.unwrap();
    assert_eq!(fs.read(&p("c.txt")).await.unwrap(), b"via link");
    assert!(conn.exec(&format!("test -L {}/l2", shell_quote(&base))).await.unwrap().code == Some(0));
    // no trash, no backslash
    assert_eq!(fs.remove_to_trash(&p("b.txt")).await.unwrap_err().kind(), std::io::ErrorKind::Unsupported);
    assert!(fs.read(Path::new("/home/dev\\x")).await.is_err());
    assert_eq!(fs.read(&p("missing")).await.unwrap_err().kind(), std::io::ErrorKind::NotFound);
    conn.exec(&format!("rm -rf {}", shell_quote(&base))).await.unwrap();
}

#[tokio::test]
#[ignore = "needs ABSINTHE_TEST_SSHD (a Docker sshd)"]
async fn exec_env_cwd_and_exit_code() {
    let Some((conn, _keep)) = connect().await else { return };
    let out = conn.exec("cd /tmp && echo \"$PWD:$((6*7))\"; echo err >&2; exit 4").await.unwrap();
    assert_eq!((out.stdout_text().trim(), out.code), ("/tmp:42", Some(4)));
    assert_eq!(String::from_utf8_lossy(&out.stderr).trim(), "err");
    // a hostile name stays one word
    let name = "a b$(echo pwned);'q";
    let out = conn.exec(&format!("printf %s {}", shell_quote(name))).await.unwrap();
    assert_eq!(out.stdout_text(), name);
}

#[tokio::test]
#[ignore = "needs ABSINTHE_TEST_SSHD (a Docker sshd)"]
async fn ssh_exec_streams_stdin_and_env() {
    use absinthe_core::host::Exec;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let Some((conn, _keep)) = connect().await else { return };
    let exec = absinthe_remote::exec::SshExec::new(conn);
    let mut p = exec.spawn("sh", &["-c".into(), "read l; echo \"got:$l:$VAR:$PWD\"".into()], Path::new("/tmp"), &[("VAR".into(), "x y".into())]).await.unwrap();
    p.stdin.write_all(b"ping\n").await.unwrap();
    let mut out = String::new();
    p.stdout.read_to_string(&mut out).await.unwrap();
    assert_eq!(out.trim(), "got:ping:x y:/tmp");
}

#[tokio::test]
#[ignore = "needs ABSINTHE_TEST_SSHD (a Docker sshd)"]
async fn routing_fs_reaches_remote_through_virtual_paths() {
    use absinthe_core::host::{Hosts, RoutingFs, virtual_path};
    let Some((conn, _keep)) = connect().await else { return };
    let hosts = Hosts::new();
    hosts.register("sshd", absinthe_remote::host::ssh_host(conn.clone()));
    let fs = RoutingFs(hosts);
    let root = virtual_path("sshd", &format!("/home/dev/r-{}", std::process::id())).unwrap();
    fs.create_dir(&root).await.unwrap();
    let f = root.join("a.txt");
    fs.write_atomic(&f, b"hi").await.unwrap();
    assert_eq!(fs.read(&f).await.unwrap(), b"hi");
    let names: Vec<_> = fs.read_dir(&root).await.unwrap().into_iter().map(|e| e.name).collect();
    assert_eq!(names, ["a.txt"]);
    conn.exec(&format!("rm -rf /home/dev/r-{}", std::process::id())).await.unwrap();
}

#[tokio::test]
#[ignore = "needs ABSINTHE_TEST_SSHD (a Docker sshd)"]
async fn remote_git_and_watch() {
    use absinthe_core::host::{split_virtual, virtual_path};
    use absinthe_git::{GitRunner, Repo};
    let Some((conn, _keep)) = connect().await else { return };
    let base = format!("/home/dev/g-{}", std::process::id());
    conn.exec(&format!("mkdir -p {base} && cd {base} && git init -q && git config user.email a@b && git config user.name t && echo x > a.txt")).await.unwrap();
    let root = virtual_path("sshd", &base).unwrap();
    let runner: Arc<dyn GitRunner> = Arc::new(absinthe_remote::git::RemoteGit { host: "sshd".into(), conn: conn.clone() });
    let repo = Repo::discover(runner, &root).await.unwrap().expect("a repository");
    assert_eq!(split_virtual(&repo.root), Some(("sshd".into(), base.clone())), "the root is a virtual path");
    assert!(split_virtual(&repo.git_dir).is_some());
    // The watcher sees a new file within a few seconds.
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let task = absinthe_remote::watch::spawn(conn.clone(), "sshd".into(), base.clone(), move |p| { let _ = tx.send(p); });
    tokio::time::sleep(std::time::Duration::from_millis(3000)).await;
    conn.exec(&format!("echo y > {base}/b.txt")).await.unwrap();
    let got = tokio::time::timeout(std::time::Duration::from_secs(8), rx.recv()).await.expect("a change within 8 s").unwrap();
    assert!(got.iter().any(|p| p.ends_with("b.txt")), "{got:?}");
    task.abort();
    conn.exec(&format!("rm -rf {base}")).await.unwrap();
}

#[tokio::test]
#[ignore = "needs ABSINTHE_TEST_SSHD (a Docker sshd)"]
async fn remote_search_and_file_list() {
    let Some((conn, _keep)) = connect().await else { return };
    let base = format!("/home/dev/s-{}", std::process::id());
    conn.exec(&format!("mkdir -p {base}/src && cd {base} && git init -q && printf 'fn main() {{}}\nlet é = 1;\n' > src/a.rs && echo 'let é = 2;' > b.txt && echo b.txt > .gitignore")).await.unwrap();
    let q = absinthe_search::Query { pattern: "let".into(), ..Default::default() };
    let (files, summary) = absinthe_remote::search::search(&conn, "sshd", &base, &q).await.unwrap();
    assert_eq!((summary.files, summary.matches), (1, 1), "b.txt is ignored: {files:?}");
    assert_eq!(files[0].matches[0].line, 1);
    assert_eq!(files[0].matches[0].ranges, [(0, 3)]);
    let q = absinthe_search::Query { pattern: "let".into(), include_ignored: true, ..Default::default() };
    assert_eq!(absinthe_remote::search::search(&conn, "sshd", &base, &q).await.unwrap().1.files, 2);
    assert_eq!(absinthe_remote::search::files(&conn, &base).await.unwrap(), ["src/a.rs"]);
    conn.exec(&format!("rm -rf {base}")).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs ABSINTHE_TEST_SSHD (a Docker sshd)"]
async fn remote_terminal_runs_a_shell() {
    use std::io::{Read, Write};
    let Some((conn, _keep)) = connect().await else { return };
    let mut pty = absinthe_remote::pty::open(&conn, "/tmp", &[("VAR".into(), "ok1".into())], 80, 24).await.unwrap();
    pty.writer.write_all(b"echo \"in:$PWD:$VAR\"\n").unwrap();
    (pty.resize)(100, 30).unwrap();
    let mut seen = String::new();
    let mut buf = [0u8; 4096];
    let reading = tokio::task::spawn_blocking(move || {
        while !seen.contains("in:/tmp:ok1\r\n") {
            let n = pty.reader.read(&mut buf).unwrap();
            assert!(n > 0, "the shell ended early: {seen}");
            seen.push_str(&String::from_utf8_lossy(&buf[..n]));
        }
        pty.writer.write_all(b"exit\n").unwrap();
        // The reader ends with the shell.
        while pty.reader.read(&mut buf).unwrap() > 0 {}
        assert_eq!(pty.child.try_wait().unwrap(), Some(true));
    });
    tokio::time::timeout(std::time::Duration::from_secs(10), reading).await.expect("within 10 s").unwrap();
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs ABSINTHE_TEST_SSHD (a Docker sshd)"]
async fn remote_language_server_pipe_translates_uris() {
    use absinthe_lsp::process::Launcher;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let Some((conn, _keep)) = connect().await else { return };
    let launcher = absinthe_remote::lsp::RemoteLauncher { conn };
    let cwd = absinthe_core::host::virtual_path("sshd", "/tmp").unwrap();
    // `cat` is a server that answers each message with itself: what comes back crossed the translation twice.
    let mut p = launcher.launch("cat", &[], &cwd, &Default::default()).unwrap();
    let body = r#"{"uri":"file:///@ssh/sshd/tmp/a.rs"}"#;
    p.stdin.write_all(format!("Content-Length: {}\r\n\r\n{body}", body.len()).as_bytes()).await.unwrap();
    let mut got = vec![0u8; 256];
    let n = tokio::time::timeout(std::time::Duration::from_secs(10), p.stdout.read(&mut got)).await.expect("an answer").unwrap();
    let text = String::from_utf8_lossy(&got[..n]).into_owned();
    assert!(text.ends_with(body), "{text}");
    assert!(text.starts_with(&format!("Content-Length: {}\r\n", body.len())), "{text}");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs ABSINTHE_TEST_SSHD (a Docker sshd)"]
async fn tunnel_reaches_a_port_of_the_host() {
    use absinthe_remote::tunnel::{Target, Tunnel};
    use tokio::io::AsyncReadExt;
    let Some((conn, _keep)) = connect().await else { return };
    // The host's own sshd, reached from the host: its banner comes back through the tunnel.
    let t = Tunnel::open(conn, Target::Tcp("127.0.0.1".into(), 22)).await.unwrap();
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", t.port)).await.unwrap();
    let mut buf = [0u8; 8];
    tokio::time::timeout(std::time::Duration::from_secs(5), s.read_exact(&mut buf)).await.unwrap().unwrap();
    assert_eq!(&buf[..4], b"SSH-");
    // Closing the tunnel stops accepting.
    let port = t.port;
    drop(t);
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert!(tokio::net::TcpStream::connect(("127.0.0.1", port)).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs ABSINTHE_TEST_SSHD (a Docker sshd)"]
async fn proxy_jump_and_reconnection() {
    let Some((conn, dir)) = connect().await else { return };
    // Through the host itself: its own sshd, reached from inside (127.0.0.1:22), as a second hop's target.
    let hop = conn.config.clone();
    let target = HostConfig { alias: "inner".into(), host_name: "127.0.0.1".into(), user: Some("dev".into()), port: 22, proxy_jump: vec![hop], known_hosts_files: vec![dir.path().join("kh2")], identity_agent: Some("none".into()), ..Default::default() };
    let inner = Connection::open(&target, &[], Arc::new(Yes)).await.expect("connect through the jump host");
    assert_eq!(inner.exec("echo via-jump").await.unwrap().stdout_text().trim(), "via-jump");
    // The link drops: the next use connects again by itself.
    conn.close().await;
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert_eq!(conn.status().await, absinthe_remote::connection::Status::Disconnected);
    assert_eq!(conn.exec("echo back").await.unwrap().stdout_text().trim(), "back");
    assert_eq!(conn.status().await, absinthe_remote::connection::Status::Connected);
}
