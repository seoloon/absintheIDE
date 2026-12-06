//! Reads on real temporary repositories, with the machine's `git`.

mod common;

use absinthe_git::log::{LogQuery, RefKind, RefLabel};
use absinthe_git::refs::Rev;
use absinthe_git::status::{Change, ConflictKind, RepoState};
use absinthe_git::{GitError, Repo};
use common::{commit, git, git_in, init, open, runner, same, tempdir};

#[tokio::test]
async fn status_detects_rebase_in_progress() {
    let tmp = tempdir();
    let dir = tmp.path();
    init(dir, false);
    commit(dir, "f.txt", "base\n", "base");
    git(dir, &["checkout", "-q", "-b", "feature"]);
    commit(dir, "f.txt", "feature\n", "feature");
    git(dir, &["checkout", "-q", "main"]);
    commit(dir, "f.txt", "main\n", "main");
    git(dir, &["checkout", "-q", "feature"]);
    git_in(dir, &["rebase", "main"], true);

    let repo = open(dir).await;
    let status = repo.status().await.unwrap();
    assert_eq!(status.state, RepoState::Rebasing { step: 1, total: 1 });
    assert_eq!(status.branch, None);
    let conflicts: Vec<_> = status.entries.iter().map(|e| (e.path.as_str(), e.conflict)).collect();
    assert_eq!(conflicts, [("f.txt", Some(ConflictKind::BothModified))]);
    // While rebasing, « ours » is the branch rebased onto.
    assert_eq!(repo.file_at(Rev::Stage(2), "f.txt").await.unwrap().as_deref(), Some(&b"main\n"[..]));
    assert_eq!(repo.file_at(Rev::Stage(3), "f.txt").await.unwrap().as_deref(), Some(&b"feature\n"[..]));
}

#[tokio::test]
async fn changed_from_lists_files_differing_from_a_branch() {
    let tmp = tempdir();
    let dir = tmp.path();
    init(dir, false);
    commit(dir, "a.txt", "1\n", "one");
    git(dir, &["branch", "old"]);
    commit(dir, "b é.txt", "b\n", "two");
    std::fs::write(dir.join("a.txt"), "changed\n").unwrap();

    let repo = open(dir).await;
    assert_eq!(repo.changed_from("old").await.unwrap(), ["a.txt", "b é.txt"]);
    assert_eq!(repo.changed_from("HEAD").await.unwrap(), ["a.txt"]);
    assert!(repo.changed_from("--output=x").await.is_err());
}

#[tokio::test]
async fn status_on_detached_head() {
    let tmp = tempdir();
    let dir = tmp.path();
    init(dir, false);
    commit(dir, "a.txt", "1\n", "one");
    let first = git(dir, &["rev-parse", "HEAD"]).trim().to_string();
    commit(dir, "a.txt", "2\n", "two");
    git(dir, &["checkout", "-q", "--detach", "HEAD~1"]);
    std::fs::write(dir.join("a.txt"), "changed\n").unwrap();
    std::fs::write(dir.join("new é.txt"), "").unwrap();

    let repo = open(dir).await;
    let status = repo.status().await.unwrap();
    assert_eq!((status.branch, status.oid.as_deref(), status.state), (None, Some(first.as_str()), RepoState::Clean));
    let entries: Vec<_> = status.entries.iter().map(|e| (e.path.as_str(), e.index, e.worktree)).collect();
    assert_eq!(entries, [("a.txt", Change::None, Change::Modified), ("new é.txt", Change::None, Change::Untracked)]);

    let log = repo.log(LogQuery { all: true, limit: 10, ..LogQuery::default() }).await.unwrap();
    let subjects: Vec<_> = log.iter().map(|c| (c.subject.as_str(), c.refs.clone())).collect();
    let label = |name: &str, kind| vec![RefLabel { name: name.into(), kind }];
    assert_eq!(subjects, [("two", label("main", RefKind::Branch)), ("one", label("HEAD", RefKind::Head))]);
    assert_eq!(log[0].parents, [first]);
}

#[tokio::test]
async fn file_at_applies_eol_filters() {
    let tmp = tempdir();
    let dir = tmp.path();
    init(dir, true);
    commit(dir, "f.txt", "a\r\nb\r\n", "crlf");
    // Stored with LF: without the filters, HEAD would differ from the working copy on every line.
    assert_eq!(git(dir, &["cat-file", "-p", "HEAD:f.txt"]), "a\nb\n");

    let repo = open(dir).await;
    let working = std::fs::read(dir.join("f.txt")).unwrap();
    assert_eq!(repo.file_at(Rev::Head, "f.txt").await.unwrap(), Some(working.clone()));
    assert_eq!(repo.file_at(Rev::Index, "f.txt").await.unwrap(), Some(working));
    assert_eq!(repo.file_at(Rev::Head, "absent.txt").await.unwrap(), None);
    assert_eq!(repo.file_at(Rev::Stage(2), "f.txt").await.unwrap(), None);
    // An unknown commit is an error, not « absent ».
    for oid in ["0".repeat(40), "-x".into()] {
        let read = repo.file_at(Rev::Commit(oid), "f.txt").await;
        assert!(matches!(read, Err(GitError::Failed { .. })), "{read:?}");
    }
    // The left side of a root commit's diff: absent, not an error; a later commit's parent has the file.
    let root = git(dir, &["rev-parse", "HEAD"]).trim().to_string();
    assert_eq!(repo.file_at(Rev::Commit(format!("{root}^")), "f.txt").await.unwrap(), None);
    commit(dir, "f.txt", "c\n", "second");
    assert!(repo.file_at(Rev::Commit("HEAD^".into()), "f.txt").await.unwrap().is_some());
}

#[tokio::test]
async fn file_at_reports_a_failing_filter() {
    let tmp = tempdir();
    let dir = tmp.path();
    init(dir, false);
    git(dir, &["config", "filter.broken.clean", "cat"]);
    git(dir, &["config", "filter.broken.smudge", "false"]);
    git(dir, &["config", "filter.broken.required", "true"]);
    commit(dir, ".gitattributes", "f.txt filter=broken\n", "attributes");
    commit(dir, "f.txt", "content\n", "f");

    let read = open(dir).await.file_at(Rev::Head, "f.txt").await;
    assert!(matches!(&read, Err(GitError::Failed { stderr, .. }) if !stderr.is_empty()), "{read:?}");
}

#[tokio::test]
async fn status_detects_merge_conflict() {
    let tmp = tempdir();
    let dir = tmp.path();
    init(dir, false);
    commit(dir, "f.txt", "base\n", "base");
    git(dir, &["checkout", "-q", "-b", "other"]);
    commit(dir, "f.txt", "other\n", "other");
    git(dir, &["checkout", "-q", "main"]);
    commit(dir, "f.txt", "main\n", "main");
    git_in(dir, &["merge", "other"], true);

    let status = open(dir).await.status().await.unwrap();
    assert_eq!((status.state, status.branch.as_deref()), (RepoState::Merging, Some("main")));
    let conflicts: Vec<_> = status.entries.iter().map(|e| (e.path.as_str(), e.conflict)).collect();
    assert_eq!(conflicts, [("f.txt", Some(ConflictKind::BothModified))]);
}

#[tokio::test]
async fn status_lists_ignored_paths_with_ignored_folders_collapsed() {
    let tmp = tempdir();
    let dir = tmp.path();
    init(dir, false);
    commit(dir, ".gitignore", "/target/\n*.log\n", "ignore");
    std::fs::write(dir.join(".git/info/exclude"), "secret.txt\n").unwrap();
    for f in ["target/debug/a.o", "target/debug/b.o", "src/x.log", "secret.txt", "src/kept.rs"] {
        std::fs::create_dir_all(dir.join(f).parent().unwrap()).unwrap();
        std::fs::write(dir.join(f), "").unwrap();
    }

    let status = open(dir).await.status().await.unwrap();
    // `target/` once, not its files; `.git/info/exclude` counts; ignored files are not changes.
    assert_eq!(status.ignored, ["secret.txt", "src/x.log", "target/"]);
    let entries: Vec<_> = status.entries.iter().map(|e| e.path.as_str()).collect();
    assert_eq!(entries, ["src/kept.rs"]);
}

#[tokio::test]
async fn ignored_among_checks_paths_on_disk_or_not() {
    let tmp = tempdir();
    let dir = tmp.path();
    init(dir, false);
    commit(dir, "kept.log", "", "a tracked file is never ignored");
    commit(dir, ".gitignore", "/target/\n*.log\n", "ignore");
    let repo = open(dir).await;
    let paths = ["target/new/gen.rs", "src/a.log", "src/a.rs", "kept.log"].map(String::from);
    assert_eq!(repo.ignored_among(&paths).await.unwrap(), ["target/new/gen.rs", "src/a.log"]);
    assert_eq!(repo.ignored_among(&["src/a.rs".to_string()]).await.unwrap(), Vec::<String>::new());
    assert_eq!(repo.ignored_among(&[]).await.unwrap(), Vec::<String>::new());
}

#[tokio::test]
async fn log_of_an_unborn_branch_is_empty() {
    let tmp = tempdir();
    let dir = tmp.path();
    init(dir, false);
    let repo = open(dir).await;
    let subjects = async |all| repo.log(LogQuery { all, limit: 10, ..LogQuery::default() }).await.unwrap().into_iter().map(|c| c.subject).collect::<Vec<_>>();
    assert_eq!(subjects(false).await, Vec::<String>::new());
    assert_eq!(subjects(true).await, Vec::<String>::new());

    // Another branch has commits: « Toutes les branches » shows them.
    commit(dir, "a.txt", "1\n", "one");
    git(dir, &["checkout", "-q", "--orphan", "new"]);
    assert_eq!(subjects(false).await, Vec::<String>::new());
    assert_eq!(subjects(true).await, ["one"]);
}

#[tokio::test]
async fn worktrees_and_stashes_are_listed() {
    let tmp = tempdir();
    let (dir, wt) = (tmp.path().join("main"), tmp.path().join("wt"));
    init(&dir, false);
    commit(&dir, "a.txt", "1\n", "one");
    git(&dir, &["worktree", "add", "-q", "-b", "feat", "../wt"]);
    git(&dir, &["worktree", "lock", "../wt"]);
    git(&dir, &["branch", "-q", "-u", "main", "feat"]);
    commit(&dir, "a.txt", "2\n", "two");
    std::fs::write(dir.join("a.txt"), "3\n").unwrap();
    git(&dir, &["stash", "push", "-q", "-m", "wip one"]);
    git(&dir, &["remote", "add", "origin", "https://example.invalid/repo.git"]);
    git(&dir, &["remote", "set-url", "--push", "origin", "https://example.invalid/push.git"]);

    let repo = open(&dir).await;
    let worktrees = repo.worktrees().await.unwrap();
    let summary: Vec<_> = worktrees.iter().map(|w| (w.branch.as_deref(), w.locked, w.prunable, w.current)).collect();
    assert_eq!(summary, [(Some("main"), false, false, true), (Some("feat"), true, false, false)]);
    assert!(same(&worktrees[1].path, &wt));
    assert_eq!(worktrees[0].head.as_deref(), Some(git(&dir, &["rev-parse", "HEAD"]).trim()));

    let stashes = repo.stashes().await.unwrap();
    assert_eq!(stashes.len(), 1);
    assert_eq!((stashes[0].index, stashes[0].message.as_str(), stashes[0].oid.len()), (0, "On main: wip one", 40));

    let branches = repo.branches().await.unwrap();
    let summary: Vec<_> = branches.iter().map(|b| (b.name.as_str(), b.upstream.as_deref(), b.ahead, b.behind, b.head)).collect();
    assert_eq!(summary, [("feat", Some("main"), 0, 1, false), ("main", None, 0, 0, true)]);
    assert!(branches[1].last_commit_time > 0);

    git(&dir, &["tag", "v1"]);
    assert_eq!(repo.tags().await.unwrap(), ["v1"]);

    let remotes = repo.remotes().await.unwrap();
    assert_eq!(remotes.len(), 1);
    let r = &remotes[0];
    assert_eq!((r.name.as_str(), r.fetch_url.as_str(), r.push_url.as_str()), ("origin", "https://example.invalid/repo.git", "https://example.invalid/push.git"));
}

#[tokio::test]
async fn discover_from_subfolder_and_from_worktree() {
    let tmp = tempdir();
    let (dir, wt) = (tmp.path().join("main"), tmp.path().join("wt"));
    init(&dir, false);
    std::fs::create_dir(dir.join("sub")).unwrap();
    commit(&dir, "sub/a.txt", "1\n", "one");
    git(&dir, &["worktree", "add", "-q", "-b", "feat", "../wt"]);

    let repo = open(&dir.join("sub")).await;
    assert!(same(&repo.root, &dir) && same(&repo.git_dir, &dir.join(".git")) && same(&repo.common_dir, &dir.join(".git")));

    let linked = open(&wt).await;
    assert!(same(&linked.root, &wt));
    assert!(same(&linked.git_dir, &dir.join(".git/worktrees/wt")));
    assert!(same(&linked.common_dir, &dir.join(".git")));

    let outside = tempdir();
    assert!(Repo::discover(runner().await, outside.path()).await.unwrap().is_none());
    // A repository git refuses is not « no repository »: git's own message is kept for the UI.
    let broken = tempdir();
    std::fs::write(broken.path().join(".git"), "gitdir: nowhere\n").unwrap();
    let refused = Repo::discover(runner().await, broken.path()).await.err();
    assert!(matches!(&refused, Some(GitError::Failed { stderr, .. }) if !stderr.is_empty()), "{refused:?}");

    // A commit's message body and files.
    git(&dir, &["mv", "sub/a.txt", "sub/b.txt"]);
    git(&dir, &["commit", "-q", "-m", "move", "-m", "why it moved"]);
    let detail = repo.show("HEAD").await.unwrap();
    assert_eq!(detail.body, "why it moved");
    let files: Vec<_> = detail.files.iter().map(|f| (f.path.as_str(), f.orig_path.as_deref(), f.added, f.removed, f.binary)).collect();
    assert_eq!(files, [("sub/b.txt", Some("sub/a.txt"), 0, 0, false)]);
}

mod git {
    use absinthe_git::graph::layout;
    use absinthe_git::log::{LogPages, LogQuery};

    use super::common::{commit, git, init, open, tempdir};

    /// Two pages of 3 of a history with merges: the second page's graph continues the first's, as one layout of the
    /// six commits; a page asked out of turn (another pager, skip 3 first) is laid out the same.
    #[tokio::test]
    async fn log_pages_continue_the_graph() {
        let tmp = tempdir();
        let dir = tmp.path();
        init(dir, false);
        commit(dir, "a.txt", "1\n", "c1");
        git(dir, &["branch", "f"]);
        commit(dir, "a.txt", "2\n", "c2");
        git(dir, &["checkout", "-q", "f"]);
        commit(dir, "f.txt", "1\n", "f1");
        commit(dir, "f.txt", "2\n", "f2");
        git(dir, &["checkout", "-q", "main"]);
        git(dir, &["merge", "-q", "--no-ff", "-m", "m1", "f"]);
        git(dir, &["branch", "g"]);
        commit(dir, "a.txt", "3\n", "c3");
        git(dir, &["checkout", "-q", "g"]);
        commit(dir, "g.txt", "1\n", "g1");
        git(dir, &["checkout", "-q", "main"]);
        git(dir, &["merge", "-q", "--no-ff", "-m", "m2", "g"]);
        let repo = open(dir).await;
        let query = |skip, limit| LogQuery { all: true, skip, limit, ..LogQuery::default() };

        let all = repo.log(query(0, 6)).await.unwrap();
        assert_eq!(all.len(), 6);
        let rows = layout(&all);
        assert!(rows.iter().any(|r| r.lane > 0), "the merges open a second lane");

        let mut pages = LogPages::default();
        let first = pages.page(&repo, query(0, 3)).await.unwrap();
        let second = pages.page(&repo, query(3, 3)).await.unwrap();
        assert_eq!([first.commits, second.commits.clone()].concat(), all);
        assert_eq!([first.graph, second.graph.clone()].concat(), rows);

        let out_of_turn = LogPages::default().page(&repo, query(3, 3)).await.unwrap();
        assert_eq!((out_of_turn.commits, out_of_turn.graph), (second.commits, second.graph));

        // The history moves between two pages (a commit on another branch, as a fetch would bring): the next page
        // says so instead of overlapping, and a read from the first commit starts again.
        assert!(!pages.page(&repo, query(6, 3)).await.unwrap().stale);
        git(dir, &["checkout", "-q", "-b", "later", "f"]);
        commit(dir, "l.txt", "1\n", "later");
        git(dir, &["checkout", "-q", "main"]);
        let moved = pages.page(&repo, query(8, 3)).await.unwrap();
        assert!(moved.stale && moved.commits.is_empty());
        let again = pages.page(&repo, query(0, 3)).await.unwrap();
        assert!(!again.stale);
        assert_eq!(again.commits[0].subject, "later", "the newest tip first");

        // One file's history: one straight lane, whatever its commits' parents.
        let file = LogPages::default().page(&repo, LogQuery { path: Some("a.txt".into()), limit: 10, ..LogQuery::default() }).await.unwrap();
        assert_eq!(file.commits.iter().map(|c| c.subject.as_str()).collect::<Vec<_>>(), ["c3", "c2", "c1"]);
        assert!(file.graph.iter().all(|r| r.lane == 0));
        assert_eq!(file.graph[0].edges.len(), 0);
        assert_eq!(file.graph[2].edges.len(), 1);
    }
}

#[tokio::test]
async fn files_at_reads_many_files_like_file_at() {
    let tmp = tempdir();
    let dir = tmp.path();
    init(dir, true);
    for i in 0..12 {
        std::fs::write(dir.join(format!("f{i}.txt")), format!("one {i}\n")).unwrap();
    }
    git(dir, &["add", "."]);
    git(dir, &["commit", "-q", "-m", "files"]);
    let oid = git(dir, &["rev-parse", "HEAD"]).trim().to_string();
    let repo = open(dir).await;
    let mut paths: Vec<String> = (0..12).map(|i| format!("f{i}.txt")).collect();
    paths.insert(3, "absent.txt".into());
    paths.push("sub/missing.txt".into());
    let got = repo.files_at(&oid, &paths).await.unwrap();
    assert_eq!(got.len(), paths.len());
    for (path, text) in paths.iter().zip(&got) {
        assert_eq!(text, &repo.file_at(Rev::Commit(oid.clone()), path).await.unwrap(), "{path}");
    }
    assert_eq!(got[3], None);
    assert!(matches!(repo.files_at("-x", &paths).await, Err(GitError::Failed { .. })));
}

#[tokio::test]
async fn staged_diff_shows_the_index_and_is_cut_on_a_line() {
    let tmp = tempdir();
    let dir = tmp.path();
    init(dir, true);
    commit(dir, "a.txt", "one\n", "first");
    std::fs::write(dir.join("a.txt"), "one\ntwo\n").unwrap();
    git(dir, &["add", "a.txt"]);
    let repo = open(dir).await;
    let full = repo.staged_diff(10_000).await.unwrap();
    assert!(full.contains("+two"), "{full}");
    let cut = repo.staged_diff(60).await.unwrap();
    assert!(cut.ends_with("(patch tronqué)\n") && cut.len() < full.len() + 30, "{cut}");
}
