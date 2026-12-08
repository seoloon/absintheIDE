//! The session copy (conception §4): a worktree without any commit, the user's state copied in, or a folder copy
//! outside Git. Temporary repositories only, with their own config (`common`).

mod common;

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use absinthe_agents::workspace::{CopyError, CopyKind, SessionCopy, Snapshot, watch};
use common::*;

/// Every file under `dir` but `.git`, with its bytes.
fn files_of(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let e = e.unwrap();
            if e.file_name() == ".git" {
                continue;
            }
            if e.file_type().unwrap().is_dir() {
                stack.push(e.path());
            } else {
                let rel = e.path().strip_prefix(dir).unwrap().to_string_lossy().replace('\\', "/");
                out.insert(rel, std::fs::read(e.path()).unwrap());
            }
        }
    }
    out
}

/// The commit objects of the repository, and its refs but the agents' branches.
fn commits_and_refs(dir: &Path) -> (usize, Vec<String>) {
    let objects = git(dir, &["cat-file", "--batch-all-objects", "--batch-check=%(objecttype)"]);
    let refs = git(dir, &["for-each-ref", "--format=%(refname) %(objectname)"]);
    (objects.lines().filter(|t| *t == "commit").count(), refs.lines().filter(|r| !r.starts_with("refs/heads/agent/")).map(String::from).collect())
}

/// A repository with `a.txt`, `b.txt`, `c.txt` committed and a `.gitignore` for `.env` and `target/`.
fn project(tmp: &Path) -> std::path::PathBuf {
    let dir = tmp.join("project");
    init(&dir);
    write(&dir, ".gitignore", ".env\ntarget/\n");
    write(&dir, "a.txt", "a\n");
    write(&dir, "b.txt", "b\n");
    commit(&dir, "c.txt", "c\n", "base");
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "all"]);
    dir
}

#[tokio::test(flavor = "multi_thread")]
async fn snapshot_includes_dirty_and_unsaved_excludes_ignored() {
    let tmp = tempdir();
    let dir = project(tmp.path());
    write(&dir, "a.txt", "a modifié\n");
    write(&dir, "src/new.txt", "nouveau\n");
    std::fs::remove_file(dir.join("c.txt")).unwrap();
    write(&dir, ".env", "SECRET=1\n");
    write(&dir, "target/debug/out.bin", "build\n");
    let repo = open(&dir).await;

    let unsaved = vec![("b.txt".to_string(), b"b non enregistre\n".to_vec()), (".env".to_string(), b"SECRET=2\n".to_vec())];
    let snapshot = Snapshot::take(&dir, Some(&repo), unsaved).await.unwrap();
    let copy = SessionCopy::create(&dir, Some(&repo), "s1", "Snapshot", snapshot, &tmp.path().join("data")).await.unwrap();

    assert!(matches!(&copy.kind, CopyKind::Worktree { branch: Some(b), .. } if b == "agent/snapshot"), "{:?}", copy.kind);
    let files = files_of(&copy.root);
    assert_eq!(files["a.txt"], b"a modifi\xc3\xa9\n", "modified file");
    assert_eq!(files["src/new.txt"], b"nouveau\n", "untracked file");
    assert_eq!(files["b.txt"], b"b non enregistre\n", "unsaved document");
    assert!(!files.contains_key("c.txt"), "deleted by the user");
    assert!(!files.contains_key(".env"), "ignored, even unsaved");
    assert!(!files.keys().any(|f| f.starts_with("target/")), "ignored build output");

    // The base is the user's state: nothing changed yet.
    assert_eq!(copy.base("a.txt").await.unwrap().as_deref(), Some(&b"a modifi\xc3\xa9\n"[..]));
    assert_eq!(copy.base("c.txt").await.unwrap(), None);
    assert_eq!(copy.base(".gitignore").await.unwrap().as_deref(), Some(&b".env\ntarget/\n"[..]), "HEAD");
    assert_eq!(copy.changed_files().await.unwrap(), Vec::<String>::new());
    assert!(copy.base("../outside").await.is_err(), "a path never leaves the copy");
    // Nor an absolute one: `proposals_file` reads the user's file only once these accepted its path.
    assert!(copy.bases(&["/etc/passwd".to_string()]).await.is_err() && copy.current("/etc/passwd").is_err());
    copy.close(Some(&repo)).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn untracked_nested_repository_does_not_block_the_session() {
    let tmp = tempdir();
    let dir = project(tmp.path());
    // A cloned library: `git status` lists it as one entry, `sub/`.
    init(&dir.join("sub"));
    commit(&dir.join("sub"), "lib.rs", "lib\n", "lib");
    let repo = open(&dir).await;

    let snapshot = Snapshot::take(&dir, Some(&repo), Vec::new()).await.unwrap();
    assert!(snapshot.files.iter().all(|(p, _)| !p.starts_with("sub")), "{:?}", snapshot.files);
    let copy = SessionCopy::create(&dir, Some(&repo), "s1", "nested", snapshot, &tmp.path().join("data")).await.unwrap();
    // The agent clones a repository in its copy too.
    init(&copy.root.join("vendor"));
    commit(&copy.root.join("vendor"), "v.rs", "v\n", "v");
    write(&copy.root, "a.txt", "agent\n");
    assert_eq!(copy.changed_files().await.unwrap(), ["a.txt"]);
    copy.close(Some(&repo)).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn ignored_unsaved_documents_never_reach_the_copy_in_git() {
    let tmp = tempdir();
    let dir = project(tmp.path());
    write(&dir, ".gitignore", ".env\ntarget/\nkeys/\n*.log\n");
    git(&dir, &["commit", "-q", "-am", "ignore"]);
    // Past the 5 000 ignored paths `git status` reports: the rule must not depend on that list.
    for n in 0..5_001 {
        std::fs::write(dir.join(format!("{n:05}.log")), "").unwrap();
    }
    write(&dir, "zzzzz.log", "log\n");
    let repo = open(&dir).await;
    let doc = |p: &str| (p.to_string(), b"secret\n".to_vec());
    let unsaved = vec![doc("zzzzz.log"), doc("keys/id.pem"), doc("target/gen.rs"), doc("a.txt")];

    let snapshot = Snapshot::take(&dir, Some(&repo), unsaved).await.unwrap();
    assert_eq!(snapshot.files.iter().map(|(p, _)| p.as_str()).collect::<Vec<_>>(), ["a.txt"]);
    let mut copy = SessionCopy::create(&dir, Some(&repo), "s1", "ignored", snapshot, &tmp.path().join("data")).await.unwrap();

    let user = [(String::from("keys/id.pem"), Some(b"secret\n".to_vec())), (String::from(".env.local"), Some(b"secret\n".to_vec())), (String::from("b.txt"), Some(b"b2\n".to_vec()))];
    assert_eq!(copy.sync_from_user(&user).await.unwrap(), Vec::<String>::new());
    assert_eq!(copy.current("keys/id.pem").unwrap(), None, "ignored: never synced");
    assert_eq!(copy.current(".env.local").unwrap(), None);
    assert_eq!(copy.current("b.txt").unwrap().as_deref(), Some(&b"b2\n"[..]));
    copy.close(Some(&repo)).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn unsaved_documents_in_a_submodule_or_past_a_link_are_left_out() {
    let tmp = tempdir();
    let dir = project(tmp.path());
    // A repository added as a gitlink (what `git submodule add` registers): `check-ignore` dies on a path inside it.
    init(&dir.join("sub"));
    commit(&dir.join("sub"), "lib.rs", "lib\n", "lib");
    git_in(&dir, &["add", "sub"], true);
    git(&dir, &["commit", "-q", "-m", "gitlink"]);
    std::fs::create_dir_all(dir.join("real")).unwrap();
    // A folder link needs a privilege on Windows: a junction then (none needed); the case is skipped if neither works.
    #[cfg(windows)]
    let linked = std::os::windows::fs::symlink_dir(dir.join("real"), dir.join("link")).is_ok()
        || std::process::Command::new("cmd").args(["/C", "mklink", "/J", "link", "real"]).current_dir(&dir).output().is_ok_and(|o| o.status.success());
    #[cfg(unix)]
    let linked = std::os::unix::fs::symlink(dir.join("real"), dir.join("link")).is_ok();
    let repo = open(&dir).await;
    let doc = |p: &str| (p.to_string(), b"text\n".to_vec());
    let mut unsaved = vec![doc("sub/lib.rs"), doc("a.txt"), doc(".env")];
    if linked {
        unsaved.push(doc("link/x.rs"));
    } else {
        eprintln!("no folder link could be made here: the link case is skipped");
    }

    let snapshot = Snapshot::take(&dir, Some(&repo), unsaved).await.unwrap();
    assert_eq!(snapshot.files.iter().map(|(p, _)| p.as_str()).collect::<Vec<_>>(), ["a.txt"], "link made: {linked}");
    let mut copy = SessionCopy::create(&dir, Some(&repo), "s1", "sub", snapshot, &tmp.path().join("data")).await.unwrap();
    let user = [doc("sub/lib.rs"), doc("link/x.rs"), doc("b.txt")].map(|(p, t)| (p, Some(t)));
    assert_eq!(copy.sync_from_user(&user).await.unwrap(), Vec::<String>::new());
    assert_eq!(copy.current("b.txt").unwrap().as_deref(), Some(&b"text\n"[..]), "the other paths are still synced");
    assert_eq!(copy.current("link/x.rs").unwrap(), None);
    copy.close(Some(&repo)).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_untracked_file_link_is_not_read_through() {
    let tmp = tempdir();
    let dir = project(tmp.path());
    write(tmp.path(), "outside/id.pem", "secret\n");
    write(&dir, "new.txt", "new\n");
    // A file link needs a privilege on Windows (developer mode): the case is skipped without it.
    let link = |name: &str| {
        #[cfg(windows)]
        let made = std::os::windows::fs::symlink_file(tmp.path().join("outside/id.pem"), dir.join(name));
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(tmp.path().join("outside/id.pem"), dir.join(name));
        made.is_ok()
    };
    if !link("key.pem") {
        eprintln!("no file link could be made here: skipped");
        return;
    }
    let repo = open(&dir).await;
    let snapshot = Snapshot::take(&dir, Some(&repo), Vec::new()).await.unwrap();
    assert_eq!(snapshot.files.iter().map(|(p, _)| p.as_str()).collect::<Vec<_>>(), ["new.txt"], "the link's target stays out");

    // A file whose base the copy keeps, then replaced by a link: the sync does not read it either.
    write(&dir, "a.txt", "a modifié\n");
    let snapshot = Snapshot::take(&dir, Some(&repo), Vec::new()).await.unwrap();
    let copy = SessionCopy::create(&dir, Some(&repo), "s-link", "Link", snapshot, &tmp.path().join("data")).await.unwrap();
    std::fs::remove_file(dir.join("a.txt")).unwrap();
    assert!(link("a.txt"));
    let changes = copy.user_changes(Vec::new()).await.unwrap();
    assert!(changes.iter().all(|(_, b)| b.as_deref() != Some(&b"secret\n"[..])), "{changes:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn ignored_unsaved_documents_never_reach_the_copy_outside_git() {
    let tmp = tempdir();
    let dir = tmp.path().join("plain");
    write(&dir, ".gitignore", "*.key\n");
    write(&dir, "notes.txt", "notes\n");
    write(&dir, "secret.key", "k\n");
    write(&dir, ".npmrc", "token\n");
    write(&dir, "target/x.rs", "x\n");
    let doc = |p: &str| (p.to_string(), b"secret\n".to_vec());
    let unsaved = vec![doc("secret.key"), doc(".npmrc"), doc("target/x.rs"), doc("notes.txt")];

    let snapshot = Snapshot::take(&dir, None, unsaved).await.unwrap();
    assert_eq!(snapshot.files.iter().map(|(p, _)| p.as_str()).collect::<Vec<_>>(), ["notes.txt"]);
    let mut copy = SessionCopy::create(&dir, None, "s1", "plain", snapshot, &tmp.path().join("data")).await.unwrap();
    assert_eq!(files_of(&copy.root).into_keys().collect::<Vec<_>>(), ["notes.txt"]);

    let user = [doc("secret.key"), doc(".npmrc"), doc("target/x.rs"), (String::from("notes.txt"), b"notes 2\n".to_vec())].map(|(p, t)| (p, Some(t)));
    assert_eq!(copy.sync_from_user(&user).await.unwrap(), Vec::<String>::new());
    assert_eq!(files_of(&copy.root).into_keys().collect::<Vec<_>>(), ["notes.txt"], "hidden, ignored and build files never synced");
    assert_eq!(copy.current("notes.txt").unwrap().as_deref(), Some(&b"notes 2\n"[..]));
    copy.close(None).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn command_written_file_is_a_proposal_not_a_write() {
    let tmp = tempdir();
    let dir = project(tmp.path());
    write(&dir, "a.txt", "a de l'utilisateur\n");
    let before = files_of(&dir);
    let repo = open(&dir).await;
    let snapshot = Snapshot::take(&dir, Some(&repo), Vec::new()).await.unwrap();
    let copy = SessionCopy::create(&dir, Some(&repo), "s1", "cmd", snapshot, &tmp.path().join("data")).await.unwrap();

    // A program the agent runs in its copy: relative paths land there.
    let status = if cfg!(windows) {
        std::process::Command::new("cmd").args(["/C", "echo genere> out.txt && echo change> a.txt"]).current_dir(&copy.root).status()
    } else {
        std::process::Command::new("sh").args(["-c", "echo genere > out.txt && echo change > a.txt"]).current_dir(&copy.root).status()
    };
    assert!(status.unwrap().success());

    assert_eq!(copy.changed_files().await.unwrap(), ["a.txt", "out.txt"]);
    assert_eq!(copy.base("out.txt").await.unwrap(), None, "created by the agent");
    assert!(copy.current("out.txt").unwrap().is_some());
    assert_eq!(files_of(&dir), before, "the project is unchanged, byte for byte");
    copy.close(Some(&repo)).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn creates_no_commit_object() {
    let tmp = tempdir();
    let dir = project(tmp.path());
    write(&dir, "a.txt", "modifié\n");
    write(&dir, "new.txt", "nouveau\n");
    std::fs::remove_file(dir.join("b.txt")).unwrap();
    git(&dir, &["add", "new.txt"]);
    let before = commits_and_refs(&dir);
    let repo = open(&dir).await;

    let snapshot = Snapshot::take(&dir, Some(&repo), vec![("c.txt".into(), b"non enregistre\n".to_vec())]).await.unwrap();
    let mut copy = SessionCopy::create(&dir, Some(&repo), "s1", "no-commit", snapshot, &tmp.path().join("data")).await.unwrap();
    write(&copy.root, "agent.txt", "agent\n");
    copy.sync_from_user(&[("a.txt".into(), Some(b"encore\n".to_vec()))]).await.unwrap();
    copy.changed_files().await.unwrap();
    copy.base("a.txt").await.unwrap();
    assert_eq!(commits_and_refs(&dir), before, "no commit object, no ref but refs/heads/agent/*");
    copy.close(Some(&repo)).await.unwrap();
    assert_eq!(commits_and_refs(&dir), before);
}

#[tokio::test(flavor = "multi_thread")]
async fn close_keeps_branch_with_commits() {
    let tmp = tempdir();
    let dir = project(tmp.path());
    let repo = open(&dir).await;
    let copy = SessionCopy::create(&dir, Some(&repo), "s1", "kept", Snapshot::default(), &tmp.path().join("data")).await.unwrap();
    // The agent commits in its branch (a command, so a permission).
    commit(&copy.root, "agent.txt", "agent\n", "agent");
    let root = copy.root.clone();

    let outcome = copy.close(Some(&repo)).await.unwrap();
    assert!(outcome.branch_kept);
    assert!(!root.exists(), "the copy is removed");
    assert!(git(&dir, &["branch", "--list", "agent/kept"]).contains("agent/kept"), "the branch and its commit stay");
    assert_eq!(repo.worktrees().await.unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn close_removes_worktree_and_empty_branch() {
    let tmp = tempdir();
    let dir = project(tmp.path());
    let repo = open(&dir).await;
    let data = tmp.path().join("data");
    let copy = SessionCopy::create(&dir, Some(&repo), "s1", "gone", Snapshot::default(), &data).await.unwrap();
    write(&copy.root, "a.txt", "changé, jamais commité\n");
    let root = copy.root.clone();

    let outcome = copy.close(Some(&repo)).await.unwrap();
    assert!(!outcome.branch_kept);
    assert!(!root.exists());
    assert_eq!(git(&dir, &["branch", "--list", "agent/*"]), "");
    assert_eq!(repo.worktrees().await.unwrap().len(), 1);
    assert!(!data.join("agents/sessions/s1/base").exists(), "the base goes with the copy");
}

#[tokio::test(flavor = "multi_thread")]
async fn sync_copies_user_changes_not_touched_by_agent() {
    let tmp = tempdir();
    let dir = project(tmp.path());
    let repo = open(&dir).await;
    let mut copy = SessionCopy::create(&dir, Some(&repo), "s1", "sync", Snapshot::default(), &tmp.path().join("data")).await.unwrap();
    write(&copy.root, "a.txt", "a de l'agent\n");

    let user = [
        ("a.txt".to_string(), Some(b"a de l'utilisateur\n".to_vec())),
        ("b.txt".to_string(), Some(b"b de l'utilisateur\n".to_vec())),
        ("c.txt".to_string(), None),
        ("d.txt".to_string(), Some(b"nouveau\n".to_vec())),
    ];
    let both = copy.sync_from_user(&user).await.unwrap();
    assert_eq!(both, ["a.txt"], "touched on both sides: left as it is, reported");
    assert_eq!(copy.current("a.txt").unwrap().as_deref(), Some(&b"a de l'agent\n"[..]));
    assert_eq!(copy.current("b.txt").unwrap().as_deref(), Some(&b"b de l'utilisateur\n"[..]));
    assert_eq!(copy.base("b.txt").await.unwrap().as_deref(), Some(&b"b de l'utilisateur\n"[..]), "its base moves");
    assert_eq!(copy.current("c.txt").unwrap(), None, "a deletion is copied too");
    assert_eq!(copy.base("c.txt").await.unwrap(), None);
    assert_eq!(copy.current("d.txt").unwrap().as_deref(), Some(&b"nouveau\n"[..]));
    assert_eq!(copy.changed_files().await.unwrap(), ["a.txt"], "only the agent's change is a proposal");
    copy.close(Some(&repo)).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn folder_copy_skips_hidden_and_build_folders() {
    let tmp = tempdir();
    let dir = tmp.path().join("plain");
    write(&dir, "src/main.rs", "fn main() {}\n");
    write(&dir, "notes.txt", "notes\n");
    write(&dir, ".env.local", "SECRET=1\n");
    write(&dir, "target/debug/x", "build\n");
    write(&dir, "web/node_modules/m/index.js", "module\n");
    let snapshot = Snapshot::take(&dir, None, vec![("notes.txt".into(), b"non enregistre\n".to_vec())]).await.unwrap();
    let mut copy = SessionCopy::create(&dir, None, "s1", "plain", snapshot, &tmp.path().join("data")).await.unwrap();

    assert_eq!(copy.kind, CopyKind::Folder);
    assert_eq!(files_of(&copy.root).into_keys().collect::<Vec<_>>(), ["notes.txt", "src/main.rs"]);
    assert_eq!(copy.current("notes.txt").unwrap().as_deref(), Some(&b"non enregistre\n"[..]), "unsaved document");
    assert_eq!(copy.changed_files().await.unwrap(), Vec::<String>::new());

    write(&copy.root, "src/main.rs", "fn main() { agent() }\n");
    write(&copy.root, "src/lib.rs", "pub fn agent() {}\n");
    std::fs::remove_file(copy.root.join("notes.txt")).unwrap();
    assert_eq!(copy.changed_files().await.unwrap(), ["notes.txt", "src/lib.rs", "src/main.rs"]);
    assert_eq!(copy.base("src/main.rs").await.unwrap().as_deref(), Some(&b"fn main() {}\n"[..]));
    assert_eq!(copy.sync_from_user(&[("src/main.rs".into(), Some(b"// user\n".to_vec()))]).await.unwrap(), ["src/main.rs"]);
    let root = copy.root.clone();
    assert!(!copy.close(None).await.unwrap().branch_kept);
    assert!(!root.exists());
    assert!(dir.join("notes.txt").exists(), "the project is never touched");
}

#[tokio::test(flavor = "multi_thread")]
async fn folder_copy_refuses_too_large() {
    let tmp = tempdir();
    let dir = tmp.path().join("big");
    write(&dir, "small.txt", "x\n");
    // Past 500 MB without writing them: a file's length is all the cap reads.
    std::fs::File::create(dir.join("huge.bin")).unwrap().set_len(500 * 1024 * 1024 + 1).unwrap();
    let data = tmp.path().join("data");

    let err = SessionCopy::create(&dir, None, "s1", "big", Snapshot::default(), &data).await.err().expect("refused");
    let CopyError::TooLarge { bytes, .. } = err else { panic!("{err:?}") };
    assert!(bytes > 500 * 1024 * 1024);
    assert!(!data.join("agents").exists(), "nothing copied");
}

#[tokio::test(flavor = "multi_thread")]
async fn name_collision_gets_suffix() {
    let tmp = tempdir();
    let dir = project(tmp.path());
    git(&dir, &["branch", "agent/fix-2"]);
    let repo = open(&dir).await;
    let data = tmp.path().join("data");

    let first = SessionCopy::create(&dir, Some(&repo), "s1", "Fix", Snapshot::default(), &data).await.unwrap();
    let second = SessionCopy::create(&dir, Some(&repo), "s2", "fix", Snapshot::default(), &data).await.unwrap();
    assert_eq!(first.root.file_name().unwrap(), "fix");
    // `fix-2` is taken by a branch: the next free name.
    assert_eq!(second.root.file_name().unwrap(), "fix-3");
    assert!(matches!(&second.kind, CopyKind::Worktree { branch: Some(b), .. } if b == "agent/fix-3"));
    first.close(Some(&repo)).await.unwrap();
    second.close(Some(&repo)).await.unwrap();
    assert!(git(&dir, &["branch", "--list", "agent/fix-2"]).contains("agent/fix-2"), "a branch the IDE did not make stays");
}

#[tokio::test(flavor = "multi_thread")]
async fn detached_head_while_merging() {
    let tmp = tempdir();
    let dir = project(tmp.path());
    git(&dir, &["checkout", "-q", "-b", "other"]);
    commit(&dir, "a.txt", "other\n", "other");
    git(&dir, &["checkout", "-q", "main"]);
    commit(&dir, "a.txt", "main\n", "main");
    git_in(&dir, &["merge", "other"], true);
    assert!(dir.join(".git/MERGE_HEAD").exists());
    let repo = open(&dir).await;

    let snapshot = Snapshot::take(&dir, Some(&repo), Vec::new()).await.unwrap();
    let copy = SessionCopy::create(&dir, Some(&repo), "s1", "merge", snapshot, &tmp.path().join("data")).await.unwrap();
    assert!(matches!(&copy.kind, CopyKind::Worktree { branch: None, .. }), "{:?}", copy.kind);
    assert!(String::from_utf8(copy.current("a.txt").unwrap().unwrap()).unwrap().contains("<<<<<<<"), "the user's state, markers included");
    assert!(copy.close(Some(&repo)).await.is_ok());
    assert_eq!(git(&dir, &["branch", "--list", "agent/*"]), "");
}

#[tokio::test(flavor = "multi_thread")]
async fn watch_reports_changed_files() {
    let tmp = tempdir();
    let dir = tmp.path().join("w");
    std::fs::create_dir_all(dir.join("target")).unwrap();
    let (_watch, mut batches) = watch(&dir).unwrap();
    write(&dir, "target/x", "ignored\n");
    write(&dir, "src/a.rs", "a\n");
    let batch = tokio::time::timeout(Duration::from_secs(10), batches.recv()).await.unwrap().unwrap();
    assert!(batch.contains(&"src/a.rs".to_string()), "{batch:?}");
    assert!(!batch.iter().any(|p| p.starts_with("target")), "{batch:?}");
}

#[test]
fn session_env_shares_one_cargo_target_per_project() {
    let env = absinthe_agents::workspace::session_env("abc", Path::new("/data"));
    assert_eq!(env, [("CARGO_TARGET_DIR".to_string(), Path::new("/data").join("agents").join("target").join("abc").to_string_lossy().into_owned())]);
}

/// Step 2 measurement (Task 11 budget, conception §4.2: « création < 3 s pour AbsintheIDE »). Never run by default:
/// `ABSINTHE_MEASURE_PROJECT=<a scratch clone> cargo test -p absinthe-agents --test workspace measure -- --ignored --nocapture`.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn measure_create_on_a_clone() {
    let dir = std::path::PathBuf::from(std::env::var("ABSINTHE_MEASURE_PROJECT").expect("ABSINTHE_MEASURE_PROJECT"));
    let data = tempdir();
    let repo = open(&dir).await;
    let started = std::time::Instant::now();
    let snapshot = Snapshot::take(&dir, Some(&repo), Vec::new()).await.unwrap();
    let taken = started.elapsed();
    let copy = SessionCopy::create(&dir, Some(&repo), "m", "measure", snapshot, data.path()).await.unwrap();
    let created = started.elapsed();
    let changed = copy.changed_files().await.unwrap();
    let listed = started.elapsed() - created;
    let closing = std::time::Instant::now();
    copy.close(Some(&repo)).await.unwrap();
    println!("snapshot {taken:?}, snapshot + create {created:?}, changed_files {listed:?} ({} files), close {:?}", changed.len(), closing.elapsed());
}

#[tokio::test(flavor = "multi_thread")]
async fn reverted_file_is_synced_and_deletions_survive_reopen() {
    let tmp = tempdir();
    let dir = project(tmp.path());
    let data = tmp.path().join("data");
    let repo = open(&dir).await;
    write(&dir, "a.txt", "a modifié\n");
    std::fs::remove_file(dir.join("b.txt")).unwrap();
    let snapshot = Snapshot::take(&dir, Some(&repo), vec![]).await.unwrap();
    let copy = SessionCopy::create(&dir, Some(&repo), "s-revert", "Revert", snapshot, &data).await.unwrap();
    let (root, kind) = (copy.root.clone(), copy.kind.clone());
    drop(copy);

    // After a restart: the user's deletion is still the base of `b.txt`.
    let mut copy = SessionCopy::reopen(&dir, Some(&repo), "s-revert", root.clone(), kind, &data).await.unwrap();
    assert_eq!(copy.base("b.txt").await.unwrap(), None);
    assert!(copy.changed_files().await.unwrap().is_empty());

    // The user goes back to HEAD: `git status` no longer lists the files, the sync still sees them.
    git(&dir, &["checkout", "--", "a.txt", "b.txt"]);
    let changes = copy.user_changes(vec![]).await.unwrap();
    assert_eq!(changes, [("a.txt".to_string(), Some(b"a\n".to_vec())), ("b.txt".to_string(), Some(b"b\n".to_vec()))]);
    assert!(copy.sync_from_user(&changes).await.unwrap().is_empty());
    assert_eq!(copy.current("a.txt").unwrap().as_deref(), Some(&b"a\n"[..]));
    assert_eq!(copy.current("b.txt").unwrap().as_deref(), Some(&b"b\n"[..]));
    assert!(copy.changed_files().await.unwrap().is_empty());
    copy.close_keeping(Some(&repo), true).await.unwrap();
    assert!(git(&dir, &["branch", "--list", "agent/revert"]).contains("agent/revert"), "kept on request");
    assert!(!data.join("agents/sessions/s-revert").exists());
}
