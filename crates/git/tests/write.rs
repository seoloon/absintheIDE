//! Writes on real temporary repositories, with the machine's `git`; a local bare repository (`file://`) as remote.

mod common;

use absinthe_git::{GitError, GitOp, Repo};
use tokio_util::sync::CancellationToken;

async fn apply(repo: &Repo, op: GitOp) -> Result<String, GitError> {
    repo.apply(op, CancellationToken::new()).await
}

mod git {
    use std::ffi::OsString;
    use std::io;
    use std::net::TcpListener;
    use std::path::Path;
    use std::sync::Arc;
    use std::time::Duration;

    use absinthe_git::runner::BoxFuture;
    use absinthe_git::status::RepoState;
    use absinthe_git::write::{GitOp, Loss, PullStrategy, ResetMode, Side};
    use absinthe_git::{GitError, GitOutput, GitRunner, Repo};
    use tokio_util::sync::CancellationToken;

    use super::apply;
    use super::common::{bare, clone, commit, git, init, open, tempdir};

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    /// `origin` (bare, in `dir/remote.git`) holding one commit, cloned as `dir/a` and `dir/b`.
    fn two_clones(dir: &Path) -> (std::path::PathBuf, std::path::PathBuf) {
        let url = bare(&dir.join("remote.git"));
        let (a, b) = (dir.join("a"), dir.join("b"));
        clone(&url, &a);
        commit(&a, "f.txt", "base\n", "base");
        git(&a, &["push", "-q", "-u", "origin", "main"]);
        clone(&url, &b);
        (a, b)
    }

    #[tokio::test]
    async fn stage_single_hunk_by_content() {
        let tmp = tempdir();
        let dir = tmp.path();
        init(dir, false);
        let lines: Vec<String> = (1..=10).map(|n| format!("line {n}\n")).collect();
        commit(dir, "f.sh", &lines.concat(), "base");
        git(dir, &["update-index", "--chmod=+x", "f.sh"]);
        let mut worktree = lines.clone();
        worktree[1] = "line two\n".into();
        worktree[8] = "line nine\n".into();
        std::fs::write(dir.join("f.sh"), worktree.concat()).unwrap();

        // The UI's new index content: the index plus the first block only.
        let mut staged = lines.clone();
        staged[1] = "line two\n".into();
        let repo = open(dir).await;
        apply(&repo, GitOp::StageContent { path: "f.sh".into(), content: staged.concat().into_bytes() }).await.unwrap();

        let cached = git(dir, &["diff", "--cached", "-U0"]);
        assert!(cached.contains("+line two") && !cached.contains("line nine"), "{cached}");
        let unstaged = git(dir, &["diff", "-U0"]);
        assert!(unstaged.contains("+line nine") && !unstaged.contains("line two"), "{unstaged}");
        assert!(git(dir, &["ls-files", "-s", "f.sh"]).starts_with("100755 "), "mode kept");
    }

    #[tokio::test]
    async fn stage_content_applies_clean_filter() {
        let tmp = tempdir();
        let dir = tmp.path();
        init(dir, true);
        commit(dir, "f.txt", "a\r\nb\r\n", "base");
        let repo = open(dir).await;
        // The working copy's line endings, as the UI read them.
        apply(&repo, GitOp::StageContent { path: "f.txt".into(), content: b"a\r\nb\r\nc\r\n".to_vec() }).await.unwrap();
        assert_eq!(git(dir, &["cat-file", "-p", ":f.txt"]), "a\nb\nc\n");
    }

    #[tokio::test]
    async fn stage_content_keeps_an_index_blob_s_crs_as_git_add_does() {
        let tmp = tempdir();
        let dir = tmp.path();
        init(dir, false);
        // Committed with mixed endings, then autocrlf turned on: `git add` keeps them (« safer autocrlf »).
        commit(dir, "m.txt", "a\r\nb\nc\r\n", "mixed");
        git(dir, &["config", "core.autocrlf", "true"]);
        let repo = open(dir).await;
        apply(&repo, GitOp::StageContent { path: "m.txt".into(), content: b"a\r\nB\nc\r\n".to_vec() }).await.unwrap();
        assert_eq!(git(dir, &["cat-file", "-p", ":m.txt"]), "a\r\nB\nc\r\n", "only the staged line changed");
    }

    #[tokio::test]
    async fn amend_keeps_author() {
        let tmp = tempdir();
        let dir = tmp.path();
        init(dir, false);
        std::fs::write(dir.join("f.txt"), "1\n").unwrap();
        git(dir, &["add", "f.txt"]);
        git(dir, &["commit", "-q", "-m", "first", "--author", "Other <other@example.invalid>"]);

        let repo = open(dir).await;
        let message = "Reworded\n\nWith a body: it's \"quoted\".\n".to_string();
        apply(&repo, GitOp::Commit { message, amend: true, sign_off: true }).await.unwrap();
        let log = git(dir, &["log", "--format=%an|%ae|%cn|%B"]);
        assert_eq!(log.trim(), "Other|other@example.invalid|Test|Reworded\n\nWith a body: it's \"quoted\".\n\nSigned-off-by: Test <test@example.invalid>");
    }

    #[tokio::test]
    async fn commit_hook_failure_is_reported() {
        let tmp = tempdir();
        let dir = tmp.path();
        init(dir, false);
        commit(dir, "f.txt", "1\n", "base");
        git(dir, &["config", "core.hooksPath", ".git/hooks"]);
        std::fs::create_dir_all(dir.join(".git/hooks")).unwrap();
        // Words git uses for conflicts and rejections, printed by the hook: still the hook's failure.
        let hook = dir.join(".git/hooks/pre-commit");
        std::fs::write(&hook, "#!/bin/sh\necho 'lint: 2 problems (CONFLICT, non-fast-forward)' >&2\nexit 1\n").unwrap();
        #[cfg(unix)]
        std::fs::set_permissions(&hook, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        std::fs::write(dir.join("f.txt"), "2\n").unwrap();
        git(dir, &["add", "f.txt"]);

        let repo = open(dir).await;
        let err = apply(&repo, GitOp::Commit { message: "two".into(), amend: false, sign_off: false }).await.unwrap_err();
        let GitError::Failed { stderr, code, .. } = err else { panic!("{err:?}") };
        assert!(stderr.contains("lint: 2 problems") && code == 1, "{stderr}");
        assert_eq!(git(dir, &["log", "--format=%s"]), "base\n");
    }

    /// Restricted mode: a commit runs none of the repository's hooks (here a `pre-commit` writing a witness file),
    /// which stay as they are; the same commit in a trusted project runs it.
    #[tokio::test]
    async fn restricted_writes_skip_hooks() {
        let tmp = tempdir();
        let (dir, empty) = (tmp.path().join("repo"), tmp.path().join("no-hooks"));
        init(&dir, false);
        commit(&dir, "f.txt", "1
", "base");
        // As husky sets it: a hooks folder of the working tree.
        git(&dir, &["config", "core.hooksPath", ".githooks"]);
        let hook = dir.join(".githooks").join("pre-commit");
        std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
        std::fs::create_dir_all(&empty).unwrap();
        std::fs::write(&hook, "#!/bin/sh
echo ran >> hook-ran.txt
").unwrap();
        #[cfg(unix)]
        std::fs::set_permissions(&hook, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let found = absinthe_git::locate::find_git(None, Path::new("no-modules")).await.unwrap();
        let restricted = Repo::discover(Arc::new(absinthe_git::LocalGit { program: found.program.clone(), no_hooks: Some(empty.clone()) }), &dir).await.unwrap().unwrap();
        std::fs::write(dir.join("f.txt"), "2
").unwrap();
        apply(&restricted, GitOp::Stage { paths: strings(&["f.txt"]) }).await.unwrap();
        apply(&restricted, GitOp::Commit { message: "restreint".into(), amend: false, sign_off: false }).await.unwrap();
        assert_eq!(git(&dir, &["log", "-1", "--format=%s"]), "restreint
");
        assert!(!dir.join("hook-ran.txt").exists(), "no hook in restricted mode");
        assert!(hook.is_file() && std::fs::read_dir(&empty).unwrap().next().is_none(), "the hooks are left as they are");

        let trusted = open(&dir).await;
        std::fs::write(dir.join("f.txt"), "3
").unwrap();
        apply(&trusted, GitOp::Stage { paths: strings(&["f.txt"]) }).await.unwrap();
        apply(&trusted, GitOp::Commit { message: "confiance".into(), amend: false, sign_off: false }).await.unwrap();
        assert!(dir.join("hook-ran.txt").exists(), "the hook runs in a trusted project");
    }

    /// `f.txt` changed on `main` and on `feature`; `main` checked out.
    fn diverging(dir: &Path) {
        init(dir, false);
        commit(dir, "f.txt", "base\n", "base");
        git(dir, &["checkout", "-q", "-b", "feature"]);
        commit(dir, "f.txt", "feature\n", "feature");
        git(dir, &["checkout", "-q", "main"]);
        commit(dir, "f.txt", "main\n", "main");
    }

    #[tokio::test]
    async fn merge_conflict_then_abort() {
        let tmp = tempdir();
        let dir = tmp.path();
        diverging(dir);
        let repo = open(dir).await;
        assert!(matches!(apply(&repo, GitOp::Merge { from: "feature".into() }).await, Err(GitError::Conflict { .. })));
        assert_eq!(repo.status().await.unwrap().state, RepoState::Merging);

        apply(&repo, GitOp::Abort).await.unwrap();
        assert_eq!(repo.status().await.unwrap().state, RepoState::Clean);
        assert_eq!(std::fs::read_to_string(dir.join("f.txt")).unwrap(), "main\n");
    }

    #[tokio::test]
    async fn rebase_conflict_take_theirs_and_continue() {
        let tmp = tempdir();
        let dir = tmp.path();
        diverging(dir);
        git(dir, &["checkout", "-q", "feature"]);
        let repo = open(dir).await;
        assert!(matches!(apply(&repo, GitOp::Rebase { onto: "main".into() }).await, Err(GitError::Conflict { .. })));
        assert!(matches!(repo.status().await.unwrap().state, RepoState::Rebasing { .. }));

        // While rebasing, « theirs » is the commit being replayed.
        let paths = strings(&["f.txt"]);
        apply(&repo, GitOp::TakeSide { paths: paths.clone(), side: Side::Theirs }).await.unwrap();
        apply(&repo, GitOp::MarkResolved { paths }).await.unwrap();
        apply(&repo, GitOp::Continue).await.unwrap();
        assert_eq!(repo.status().await.unwrap().state, RepoState::Clean);
        assert_eq!(git(dir, &["log", "--format=%s"]), "feature\nmain\nbase\n");
        assert_eq!(std::fs::read_to_string(dir.join("f.txt")).unwrap(), "feature\n");
    }

    #[tokio::test]
    async fn taking_a_side_names_the_working_copy_it_replaces() {
        let tmp = tempdir();
        let dir = tmp.path();
        diverging(dir);
        let repo = open(dir).await;
        assert!(matches!(apply(&repo, GitOp::Merge { from: "feature".into() }).await, Err(GitError::Conflict { .. })));
        let take = |side| GitOp::TakeSide { paths: strings(&["f.txt"]), side };

        // The markers (or a resolution saved meanwhile) would be replaced: named.
        let loss = repo.loss(&take(Side::Theirs)).await.unwrap().unwrap();
        assert_eq!(loss.files, strings(&["f.txt"]));
        assert!(loss.description.contains("leur"), "{}", loss.description);
        // The working copy already holds ours: nothing lost by taking ours, the rest by taking theirs.
        std::fs::write(dir.join("f.txt"), "main\n").unwrap();
        assert_eq!(repo.loss(&take(Side::Ours)).await.unwrap(), None);
        assert!(repo.loss(&take(Side::Theirs)).await.unwrap().is_some());
    }

    /// « Réinitialiser la branche courante ici »: the commits left behind are named (soft, mixed and hard), the files
    /// too (hard); pushed commits are kept by the remote branch. Removing a remote names it.
    #[tokio::test]
    async fn reset_names_the_commits_it_leaves_and_removing_a_remote_is_confirmed() {
        let tmp = tempdir();
        let (a, _) = two_clones(tmp.path());
        let repo = open(&a).await;
        let base = git(&a, &["rev-parse", "HEAD"]).trim().to_string();
        commit(&a, "f.txt", "two\n", "two");
        commit(&a, "f.txt", "three\n", "three");
        let reset = |mode| GitOp::Reset { to: base.clone(), mode };
        for mode in [ResetMode::Soft, ResetMode::Mixed] {
            let loss = repo.loss(&reset(mode)).await.unwrap().unwrap();
            assert_eq!((loss.commits, loss.files.len()), (2, 0), "{}", loss.description);
        }
        std::fs::write(a.join("f.txt"), "edited\n").unwrap();
        let hard = repo.loss(&reset(ResetMode::Hard)).await.unwrap().unwrap();
        assert_eq!((hard.commits, hard.files.clone()), (2, strings(&["f.txt"])));
        assert!(hard.description.contains("1 fichier") && hard.description.contains("2 commit"), "{}", hard.description);
        // Pushed: origin/main keeps them; a soft reset loses nothing.
        git(&a, &["checkout", "-q", "--", "f.txt"]);
        git(&a, &["push", "-q", "origin", "main"]);
        assert_eq!(repo.loss(&reset(ResetMode::Soft)).await.unwrap(), None);
        assert!(repo.loss(&GitOp::Reset { to: "--all".into(), mode: ResetMode::Soft }).await.is_err(), "not an option");

        let removal = repo.loss(&GitOp::RemoveRemote { name: "origin".into() }).await.unwrap().unwrap();
        assert!(removal.description.contains("« origin »") && removal.description.contains("remote.git"), "{}", removal.description);
    }

    #[tokio::test]
    async fn stash_roundtrip() {
        let tmp = tempdir();
        let dir = tmp.path();
        init(dir, false);
        commit(dir, "f.txt", "1\n", "base");
        std::fs::write(dir.join("f.txt"), "2\n").unwrap();
        std::fs::write(dir.join("new.txt"), "new\n").unwrap();
        let repo = open(dir).await;

        apply(&repo, GitOp::StashPush { message: Some("wip".into()), include_untracked: true, paths: Vec::new() }).await.unwrap();
        assert!(repo.status().await.unwrap().entries.is_empty());
        let stashes = repo.stashes().await.unwrap();
        assert!(stashes.len() == 1 && stashes[0].message.contains("wip"), "{stashes:?}");

        apply(&repo, GitOp::StashApply { index: 0, pop: false }).await.unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("f.txt")).unwrap(), "2\n");
        assert!(dir.join("new.txt").exists());
        assert_eq!(repo.stashes().await.unwrap().len(), 1);
        apply(&repo, GitOp::StashDrop { index: 0 }).await.unwrap();
        assert!(repo.stashes().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn worktree_add_and_remove() {
        let tmp = tempdir();
        let dir = tmp.path().join("repo");
        init(&dir, false);
        commit(&dir, "f.txt", "1\n", "base");
        let path = tmp.path().join("wt");
        let repo = open(&dir).await;

        apply(&repo, GitOp::WorktreeAdd { path: path.clone(), branch: "wt".into(), create: true }).await.unwrap();
        assert_eq!(std::fs::read_to_string(path.join("f.txt")).unwrap(), "1\n");
        let worktrees = repo.worktrees().await.unwrap();
        assert_eq!(worktrees.iter().map(|w| w.branch.as_deref()).collect::<Vec<_>>(), [Some("main"), Some("wt")]);

        apply(&repo, GitOp::WorktreeRemove { path: path.clone(), force: false }).await.unwrap();
        assert_eq!(repo.worktrees().await.unwrap().len(), 1);
        assert!(!path.exists());
    }

    #[tokio::test]
    async fn push_rejected_is_reported() {
        let tmp = tempdir();
        let (a, b) = two_clones(tmp.path());
        commit(&b, "f.txt", "b\n", "b");
        git(&b, &["push", "-q"]);
        commit(&a, "f.txt", "a\n", "a");

        let repo = open(&a).await;
        let err = apply(&repo, GitOp::Push { remote: None, set_upstream: false, force_with_lease: false }).await.unwrap_err();
        let GitError::Rejected { reason } = err else { panic!("{err:?}") };
        assert!(reason.contains("[rejected]"), "{reason}");
    }

    #[tokio::test]
    async fn push_without_upstream_is_reported() {
        let tmp = tempdir();
        let (a, _) = two_clones(tmp.path());
        // Whatever the machine's config says.
        git(&a, &["config", "push.autoSetupRemote", "false"]);
        git(&a, &["checkout", "-q", "-b", "feature"]);
        commit(&a, "f.txt", "feature\n", "feature");

        let repo = open(&a).await;
        let push = |set_upstream| GitOp::Push { remote: None, set_upstream, force_with_lease: false };
        assert_eq!(apply(&repo, push(false)).await, Err(GitError::NoUpstream));
        apply(&repo, push(true)).await.unwrap();
        assert_eq!(repo.status().await.unwrap().upstream.as_deref(), Some("origin/feature"));
        git(&a, &["checkout", "-q", "--detach"]);
        let detached = apply(&repo, push(false)).await;
        assert!(matches!(detached, Err(GitError::Failed { .. })), "{detached:?}");
    }

    /// Answers each command (its arguments, joined) from a script: exit code and stdout.
    struct Scripted {
        root: std::path::PathBuf,
        script: fn(&str) -> (i32, &'static str),
    }

    impl GitRunner for Scripted {
        fn run(&self, _: &Path, args: &[OsString], _: Option<Vec<u8>>, _: bool, _: CancellationToken) -> BoxFuture<'static, io::Result<GitOutput>> {
            let line = args.iter().map(|a| a.to_string_lossy()).collect::<Vec<_>>().join(" ");
            let (status, stdout) = if line.contains("--show-toplevel") {
                let (root, git_dir) = (self.root.to_string_lossy(), self.root.join(".git").to_string_lossy().into_owned());
                (0, format!("{root}\n{git_dir}\n{git_dir}\n{git_dir}\n"))
            } else {
                let (status, stdout) = (self.script)(&line);
                (status, stdout.to_string())
            };
            Box::pin(async move { Ok(GitOutput { status, stdout: stdout.into_bytes(), stderr: String::new() }) })
        }
    }

    #[tokio::test]
    async fn conflict_in_another_language_is_recognized() {
        let tmp = tempdir();
        // A git translated in French, scripted: its conflict is read from the index, not from its words.
        let script = |line: &str| match line {
            l if l.starts_with("merge") || l.starts_with("commit") => (1, "CONFLIT (contenu) : Conflit de fusion dans f.txt\n"),
            l if l.starts_with("ls-files -u") => (0, "100644 0123 1\tf.txt\0"),
            _ => (0, ""),
        };
        let runner = Arc::new(Scripted { root: tmp.path().to_path_buf(), script });
        let repo = Repo::discover(runner, tmp.path()).await.unwrap().unwrap();
        let merge = apply(&repo, GitOp::Merge { from: "feature".into() }).await;
        assert!(matches!(&merge, Err(GitError::Conflict { output }) if output.contains("CONFLIT")), "{merge:?}");
        // Not an operation that merges: a plain failure.
        let commit = apply(&repo, GitOp::Commit { message: "m".into(), amend: false, sign_off: false }).await;
        assert!(matches!(commit, Err(GitError::Failed { .. })), "{commit:?}");
    }

    #[tokio::test]
    async fn pull_on_diverged_branches_asks_for_a_strategy() {
        let tmp = tempdir();
        let (a, b) = two_clones(tmp.path());
        commit(&b, "b.txt", "b\n", "b");
        git(&b, &["push", "-q"]);
        commit(&a, "a.txt", "a\n", "a");
        git(&a, &["fetch", "-q"]);
        let repo = open(&a).await;
        let pull = |strategy| GitOp::Pull { remote: None, strategy };

        // Diverged already, but the remote cannot be reached: not a question of strategy.
        let url = git(&a, &["remote", "get-url", "origin"]);
        git(&a, &["remote", "set-url", "origin", &format!("{}-missing", url.trim())]);
        let unreachable = apply(&repo, pull(None)).await;
        assert!(matches!(unreachable, Err(GitError::Failed { .. })), "{unreachable:?}");
        git(&a, &["remote", "set-url", "origin", url.trim()]);

        assert_eq!(apply(&repo, pull(None)).await, Err(GitError::Diverged));
        apply(&repo, pull(Some(PullStrategy::Merge))).await.unwrap();
        assert_eq!(git(&a, &["log", "-1", "--format=%P"]).split(' ').count(), 2, "a merge commit");
    }

    #[tokio::test]
    async fn skip_and_continue_each_operation() {
        let tmp = tempdir();
        let dir = tmp.path();
        diverging(dir);
        let repo = open(dir).await;
        let theirs = |paths: &[&str]| GitOp::TakeSide { paths: strings(paths), side: Side::Theirs };

        let feature = git(dir, &["rev-parse", "feature"]).trim().to_string();

        // Rebase: the conflicting commit skipped, the next one replayed.
        git(dir, &["checkout", "-q", "feature"]);
        commit(dir, "g.txt", "g\n", "g");
        assert!(matches!(apply(&repo, GitOp::Rebase { onto: "main".into() }).await, Err(GitError::Conflict { .. })));
        apply(&repo, GitOp::Skip).await.unwrap();
        assert_eq!(repo.status().await.unwrap().state, RepoState::Clean);
        assert_eq!(git(dir, &["log", "--format=%s"]), "g\nmain\nbase\n");

        // Cherry-pick: conflict, theirs, continue (no editor, whatever GIT_EDITOR says).
        git(dir, &["checkout", "-q", "main"]);
        assert!(matches!(apply(&repo, GitOp::CherryPick { oid: feature }).await, Err(GitError::Conflict { .. })));
        assert_eq!(repo.status().await.unwrap().state, RepoState::CherryPicking);
        apply(&repo, theirs(&["f.txt"])).await.unwrap();
        apply(&repo, GitOp::MarkResolved { paths: strings(&["f.txt"]) }).await.unwrap();
        apply(&repo, GitOp::Continue).await.unwrap();
        assert_eq!(git(dir, &["log", "--format=%s"]), "feature\nmain\nbase\n");

        // Revert of `main` under `feature`'s content: conflict, theirs (main's parent), continue.
        assert!(matches!(apply(&repo, GitOp::Revert { oid: "HEAD~1".into() }).await, Err(GitError::Conflict { .. })));
        assert_eq!(repo.status().await.unwrap().state, RepoState::Reverting);
        apply(&repo, theirs(&["f.txt"])).await.unwrap();
        apply(&repo, GitOp::MarkResolved { paths: strings(&["f.txt"]) }).await.unwrap();
        apply(&repo, GitOp::Continue).await.unwrap();
        assert_eq!(repo.status().await.unwrap().state, RepoState::Clean);
        assert_eq!(std::fs::read_to_string(dir.join("f.txt")).unwrap(), "base\n");
    }

    /// The arguments `line` gives `git` in the terminal's shell, with `git` a shell function that prints them.
    fn words_in_shell(line: &str) -> Vec<String> {
        let tmp = tempdir();
        #[cfg(windows)]
        let out = {
            let script = tmp.path().join("line.ps1");
            // PowerShell 5.1 reads a script as UTF-8 only with a BOM. Each argument as its UTF-16 code units.
            let function = "function git { foreach ($a in $args) { ($a.ToCharArray() | ForEach-Object { [int]$_ }) -join ',' } }";
            std::fs::write(&script, format!("\u{feff}{function}\n{line}\n")).unwrap();
            let out = std::process::Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"]).arg(&script).output().unwrap();
            let codes = String::from_utf8_lossy(&out.stdout).into_owned();
            codes.lines().map(|l| char::decode_utf16(l.split(',').filter(|n| !n.is_empty()).map(|n| n.parse().unwrap())).map(Result::unwrap).collect()).collect()
        };
        #[cfg(not(windows))]
        let out = {
            let _ = &tmp;
            let script = format!("git() {{ for a in \"$@\"; do printf '%s\\n' \"$a\"; done; }}\n{line}\n");
            let out = std::process::Command::new("sh").args(["-c", &script]).output().unwrap();
            String::from_utf8_lossy(&out.stdout).lines().map(String::from).collect()
        };
        out
    }

    #[tokio::test]
    async fn command_line_keeps_each_argument_one_word() {
        let tmp = tempdir();
        let dir = tmp.path();
        init(dir, false);
        let repo = open(dir).await;
        // ’ closes a quoted word in PowerShell: an injected `calc` if it were not doubled.
        let line = repo.command_line(&GitOp::Merge { from: "fix l’erreur; calc; ’".into() }).await.unwrap();
        assert_eq!(words_in_shell(&line), ["merge", "--no-edit", "fix l’erreur; calc; ’"]);
        let line = repo.command_line(&GitOp::Push { remote: Some("origin".into()), set_upstream: false, force_with_lease: false }).await.unwrap();
        assert_eq!(line, "git push origin");
        let line = repo.command_line(&GitOp::DeleteRemoteBranch { remote: "origin".into(), name: "l’essai".into() }).await.unwrap();
        assert_eq!(words_in_shell(&line), ["push", "origin", "--delete", "l’essai"]);
        // The message is written in the editor: never typed on the command line.
        let commit = GitOp::Commit { message: "line\nbreak".into(), amend: true, sign_off: false };
        assert_eq!(repo.command_line(&commit).await.unwrap(), "git commit --amend");
        let stash = GitOp::StashPush { message: Some("line\nbreak".into()), include_untracked: false, paths: Vec::new() };
        assert!(repo.command_line(&stash).await.is_err(), "a control character is refused");
    }

    /// An HTTP remote that asks for credentials on every request.
    fn asks_for_credentials() -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut request = [0; 4096];
                let _ = std::io::Read::read(&mut stream, &mut request);
                let response = "HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"test\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                let _ = std::io::Write::write_all(&mut stream, response.as_bytes());
            }
        });
        port
    }

    #[tokio::test]
    async fn auth_prompt_fails_fast_with_auth_required() {
        let tmp = tempdir();
        let dir = tmp.path();
        init(dir, false);
        let port = asks_for_credentials();
        git(dir, &["remote", "add", "origin", &format!("http://127.0.0.1:{port}/x.git")]);

        let repo = open(dir).await;
        let fetch = apply(&repo, GitOp::Fetch { remote: Some("origin".into()), prune: false });
        // No prompt waited for: well under the bound.
        let result = tokio::time::timeout(Duration::from_secs(5), fetch).await.expect("no wait for a prompt");
        let Err(GitError::AuthRequired { command, output }) = result else { panic!("{result:?}") };
        assert_eq!(command, "git fetch origin");
        assert!(output.contains("could not read Username"), "git's output kept: {output}");
    }

    #[tokio::test]
    async fn loss_lists_files_and_commits() {
        let tmp = tempdir();
        let (a, b) = two_clones(tmp.path());
        commit(&a, "g.txt", "1\n", "g");
        git(&a, &["checkout", "-q", "-b", "gone"]);
        commit(&a, "h.txt", "1\n", "h1");
        commit(&a, "h.txt", "2\n", "h2");
        git(&a, &["checkout", "-q", "main"]);
        commit(&a, "a1.txt", "1\n", "a1");
        commit(&a, "a[1].txt", "1\n", "a[1]");
        std::fs::write(a.join("f.txt"), "changed\n").unwrap();
        std::fs::write(a.join("g.txt"), "staged\n").unwrap();
        git(&a, &["add", "g.txt"]);
        std::fs::write(a.join("untracked.txt"), "\n").unwrap();
        std::fs::write(a.join("a1.txt"), "changed\n").unwrap();
        std::fs::write(a.join("a[1].txt"), "changed\n").unwrap();
        let repo = open(&a).await;

        let hard = repo.loss(&GitOp::Reset { to: "HEAD".into(), mode: ResetMode::Hard }).await.unwrap().unwrap();
        assert_eq!((hard.files, hard.commits), (strings(&["a1.txt", "a[1].txt", "f.txt", "g.txt"]), 0));
        // A mixed reset keeps the files; the commit it leaves behind (on no other branch) is named.
        let mixed = repo.loss(&GitOp::Reset { to: "HEAD~1".into(), mode: ResetMode::Mixed }).await.unwrap().unwrap();
        assert_eq!((mixed.files.len(), mixed.commits), (0, 1));
        let discard = repo.loss(&GitOp::Discard { paths: strings(&["f.txt", "g.txt"]) }).await.unwrap().unwrap();
        // The staged change of g.txt stays.
        assert_eq!(discard.files, strings(&["f.txt"]));
        // Paths, not patterns: `a[1].txt` is not `a1.txt`; `.` is everything.
        let one = GitOp::Discard { paths: strings(&["a[1].txt"]) };
        assert_eq!(repo.loss(&one).await.unwrap().unwrap().files, strings(&["a[1].txt"]));
        let all = repo.loss(&GitOp::Discard { paths: strings(&["."]) }).await.unwrap().unwrap();
        assert_eq!(all.files, strings(&["a1.txt", "a[1].txt", "f.txt"]));
        super::apply(&repo, one).await.unwrap();
        assert_eq!(std::fs::read_to_string(a.join("a1.txt")).unwrap(), "changed\n", "the other file kept");
        assert_eq!(std::fs::read_to_string(a.join("a[1].txt")).unwrap(), "1\n");

        let branch = repo.loss(&GitOp::DeleteBranch { name: "gone".into(), force: true }).await.unwrap().unwrap();
        assert_eq!((branch.files.len(), branch.commits), (0, 2));
        assert_eq!(repo.loss(&GitOp::DeleteBranch { name: "gone".into(), force: false }).await.unwrap(), None);

        // Someone else pushed one commit: a forced push would replace it.
        commit(&b, "f.txt", "b\n", "b");
        git(&b, &["push", "-q"]);
        git(&a, &["fetch", "-q"]);
        let push = repo.loss(&GitOp::Push { remote: None, set_upstream: false, force_with_lease: true }).await.unwrap();
        assert!(matches!(push, Some(Loss { commits: 1, .. })), "{push:?}");
        let named = repo.loss(&GitOp::Push { remote: Some("origin".into()), set_upstream: false, force_with_lease: true }).await.unwrap();
        assert!(matches!(named, Some(Loss { commits: 1, .. })), "{named:?}");
        assert_eq!(repo.loss(&GitOp::Push { remote: None, set_upstream: false, force_with_lease: false }).await.unwrap(), None);

        // A detached HEAD is announced; a branch, local or from one remote, is not.
        git(&b, &["push", "-q", "origin", "HEAD:refs/heads/other"]);
        git(&a, &["fetch", "-q"]);
        let checkout = |target: &str| GitOp::Checkout { target: target.into(), create: None };
        assert!(repo.loss(&checkout("origin/main")).await.unwrap().is_some());
        assert!(repo.loss(&checkout("HEAD~1")).await.unwrap().is_some());
        assert_eq!(repo.loss(&checkout("gone")).await.unwrap(), None);
        assert_eq!(repo.loss(&checkout("other")).await.unwrap(), None);

        // A stash that is not there is an error, not an empty name.
        assert!(matches!(repo.loss(&GitOp::StashDrop { index: 3 }).await, Err(GitError::Failed { .. })));
    }
}

mod queue {
    use std::ffi::OsString;
    use std::io;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use absinthe_git::runner::BoxFuture;
    use absinthe_git::{GitError, GitOp, GitOutput, GitRunner, Repo};
    use tokio_util::sync::CancellationToken;

    use super::apply;
    use super::common::{commit, init, open, tempdir};

    /// Counts the reads and the writes running at once.
    #[derive(Default)]
    struct Counts {
        reads: AtomicUsize,
        writes: AtomicUsize,
        max_reads: AtomicUsize,
        max_writes: AtomicUsize,
    }

    struct Slow {
        root: PathBuf,
        counts: Arc<Counts>,
    }

    impl GitRunner for Slow {
        fn run(&self, _: &Path, args: &[OsString], _: Option<Vec<u8>>, read_only: bool, _: CancellationToken) -> BoxFuture<'static, io::Result<GitOutput>> {
            let discover = args.iter().any(|a| a == "--show-toplevel");
            let git_dir = self.root.join(".git").to_string_lossy().into_owned();
            let root = self.root.to_string_lossy().into_owned();
            let counts = self.counts.clone();
            Box::pin(async move {
                if discover {
                    let stdout = format!("{root}\n{git_dir}\n{git_dir}\n{git_dir}\n").into_bytes();
                    return Ok(GitOutput { status: 0, stdout, stderr: String::new() });
                }
                let (running, max) = if read_only { (&counts.reads, &counts.max_reads) } else { (&counts.writes, &counts.max_writes) };
                max.fetch_max(running.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(100)).await;
                running.fetch_sub(1, Ordering::SeqCst);
                Ok(GitOutput { status: 0, stdout: Vec::new(), stderr: String::new() })
            })
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn writes_are_serialized_reads_are_not() {
        let tmp = tempdir();
        let counts = Arc::new(Counts::default());
        let runner = Arc::new(Slow { root: tmp.path().to_path_buf(), counts: counts.clone() });
        // Two values of the same repository, as two windows hold.
        let one = Repo::discover(runner.clone(), tmp.path()).await.unwrap().unwrap();
        let two = Repo::discover(runner, tmp.path()).await.unwrap().unwrap();

        let (w1, w2, w3, r1, r2, r3) = tokio::join!(
            apply(&one, GitOp::StageAll),
            apply(&two, GitOp::UnstageAll),
            apply(&one, GitOp::StageAll),
            one.stashes(),
            two.stashes(),
            one.stashes(),
        );
        assert!(w1.is_ok() && w2.is_ok() && w3.is_ok() && r1.is_ok() && r2.is_ok() && r3.is_ok());
        assert_eq!(counts.max_writes.load(Ordering::SeqCst), 1);
        assert_eq!(counts.max_reads.load(Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn foreign_index_lock_is_reported() {
        let tmp = tempdir();
        let dir = tmp.path();
        init(dir, false);
        commit(dir, "f.txt", "1\n", "base");
        std::fs::write(dir.join("f.txt"), "2\n").unwrap();
        let lock = dir.join(".git/index.lock");
        std::fs::write(&lock, "").unwrap();

        let repo = open(dir).await;
        assert!(matches!(apply(&repo, GitOp::StageAll).await, Err(GitError::Locked { .. })));
        assert!(lock.exists(), "never removed");
        // Reads still work.
        assert_eq!(repo.status().await.unwrap().entries.len(), 1);
    }
}
