//! GitHub (conception §2.7): the remote's web page, and the current branch's pull request through `gh` when the user
//! installed it (never shipped: it keeps its own login, `gh auth`). Other forges: a link only.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt;

use crate::errors::GitError;
use crate::refs::{Remote, redact};
use crate::repo::Repo;

/// « Installer GitHub CLI »: typed in a visible terminal after the user confirmed it.
pub const GH_INSTALL: &str = if cfg!(target_os = "macos") { "brew install gh" } else { "winget install --id GitHub.cli -e" };
/// « Se connecter »: gh asks its questions in a visible terminal.
pub const GH_LOGIN: &str = "gh auth login";

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PullRequest {
    pub number: u64,
    pub draft: bool,
    /// gh's: `OPEN`, `CLOSED` or `MERGED`.
    pub state: String,
    pub url: String,
    pub checks: Checks,
}

#[derive(Serialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Checks {
    pub passed: u32,
    pub failed: u32,
    pub pending: u32,
}

/// The current branch's pull request, as `gh pr view` tells it.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum PrLookup {
    Found { pr: PullRequest },
    /// None for this branch.
    NoPullRequest,
    /// gh is not logged in to the host (« Se connecter »).
    LoggedOut,
    Failed { message: String },
}

/// The web page of a remote (`git@github.com:o/r.git`, `https://…`, `ssh://…` → `https://github.com/o/r`), never with
/// a user or password; `None` for a local one.
pub fn remote_web_url(url: &str) -> Option<String> {
    let url = url.trim();
    let Some((scheme, rest)) = url.split_once("://") else {
        // scp-like `[user@]host:path`; a drive letter (`C:/x`) or a path is local.
        let (host, path) = url.split_once(':')?;
        if host.len() < 2 || host.contains(['/', '\\']) {
            return None;
        }
        return web("https", host.rsplit('@').next()?, path);
    };
    let scheme = scheme.to_ascii_lowercase();
    if !matches!(scheme.as_str(), "http" | "https" | "ssh" | "git" | "git+ssh" | "ssh+git") {
        return None;
    }
    let (authority, path) = rest.split_once('/')?;
    // No user, no password; an ssh or git port is not the web's.
    let host = authority.rsplit('@').next()?;
    let http = scheme == "http" || scheme == "https";
    web(if scheme == "http" { "http" } else { "https" }, if http { host } else { host.split(':').next()? }, path)
}

fn web(scheme: &str, host: &str, path: &str) -> Option<String> {
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path).trim_end_matches('/');
    (!host.is_empty() && !path.is_empty()).then(|| format!("{scheme}://{host}/{path}"))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct View {
    number: u64,
    is_draft: bool,
    state: String,
    url: String,
    status_check_rollup: Option<Vec<Check>>,
}

/// A check run (`status`, `conclusion`) or a commit status (`state`).
#[derive(Deserialize)]
struct Check {
    status: Option<String>,
    conclusion: Option<String>,
    state: Option<String>,
}

/// `gh pr view --json number,isDraft,state,url,statusCheckRollup`.
pub fn parse_pr_view(json: &str) -> Result<PullRequest, String> {
    let view: View = serde_json::from_str(json).map_err(|e| format!("Réponse de gh illisible : {e}"))?;
    let mut checks = Checks::default();
    for c in view.status_check_rollup.unwrap_or_default() {
        let verdict = match (c.status.as_deref(), c.conclusion.as_deref(), c.state.as_deref()) {
            (Some(status), _, _) if status != "COMPLETED" => Some(&mut checks.pending),
            (Some(_), Some("SUCCESS" | "NEUTRAL"), _) | (None, _, Some("SUCCESS")) => Some(&mut checks.passed),
            // Skipped or superseded: neither.
            (Some(_), Some("SKIPPED" | "STALE"), _) => None,
            (Some(_), _, _) | (None, _, Some("FAILURE" | "ERROR")) => Some(&mut checks.failed),
            (None, _, _) => Some(&mut checks.pending),
        };
        if let Some(n) = verdict {
            *n += 1;
        }
    }
    Ok(PullRequest { number: view.number, draft: view.is_draft, state: view.state, url: view.url, checks })
}

/// `gh` on the PATH (never shipped); on Windows a `gh.cmd` shim too. The first directory holding one wins.
pub fn find_gh() -> Option<PathBuf> {
    let names: &[&str] = if cfg!(windows) { &["gh.exe", "gh.cmd"] } else { &["gh"] };
    std::env::split_paths(&std::env::var_os("PATH")?).find_map(|dir| names.iter().map(|n| dir.join(n)).find(|f| f.is_file()))
}

/// The current branch's pull request (`gh pr view` in `root`).
pub async fn pr_view(gh: &Path, root: &Path, no_hooks: Option<&Path>) -> PrLookup {
    let out = match run_gh(gh, root, no_hooks, &["pr", "view", "--json", "number,isDraft,state,url,statusCheckRollup"], None, Duration::from_secs(30)).await {
        Ok(out) => out,
        Err(message) => return PrLookup::Failed { message },
    };
    if out.status.success() {
        return parse_pr_view(&String::from_utf8_lossy(&out.stdout)).map_or_else(|message| PrLookup::Failed { message }, |pr| PrLookup::Found { pr });
    }
    // gh speaks English only; exit 4: authentication needed.
    let stderr = String::from_utf8_lossy(&out.stderr);
    if stderr.to_lowercase().contains("no pull requests found") {
        PrLookup::NoPullRequest
    } else if out.status.code() == Some(4) || stderr.contains("gh auth login") {
        PrLookup::LoggedOut
    } else {
        PrLookup::Failed { message: redact(stderr.trim()) }
    }
}

/// `gh pr create --title … --body-file - --base … [--draft]`, the body on its input: the new pull request's URL.
pub async fn pr_create(gh: &Path, root: &Path, no_hooks: Option<&Path>, title: &str, body: &str, base: &str, draft: bool) -> Result<String, String> {
    let mut args = vec!["pr", "create", "--title", title, "--body-file", "-", "--base", base];
    args.extend(draft.then_some("--draft"));
    let out = run_gh(gh, root, no_hooks, &args, Some(body.as_bytes().to_vec()), Duration::from_secs(120)).await?;
    if !out.status.success() {
        return Err(redact(String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).lines().rev().find(|l| l.starts_with("http")).unwrap_or_default().trim().to_string())
}

/// gh without a prompt, a spinner, colors or an update notice; killed (with its job) when late or dropped. Restricted
/// mode (`no_hooks`): the git commands gh runs get `LocalGit`'s settings, through git's environment.
async fn run_gh(gh: &Path, root: &Path, no_hooks: Option<&Path>, args: &[&str], stdin: Option<Vec<u8>>, limit: Duration) -> Result<std::process::Output, String> {
    let mut cmd = absinthe_core::process::command(gh);
    cmd.args(args).current_dir(root);
    if let Some(empty) = no_hooks {
        cmd.env("GIT_CONFIG_COUNT", "2").env("GIT_CONFIG_KEY_0", "core.hooksPath").env("GIT_CONFIG_VALUE_0", empty);
        cmd.env("GIT_CONFIG_KEY_1", "core.fsmonitor").env("GIT_CONFIG_VALUE_1", "false");
    }
    cmd.env("GH_PROMPT_DISABLED", "1").env("GH_NO_UPDATE_NOTIFIER", "1").env("GH_SPINNER_DISABLED", "1").env("NO_COLOR", "1");
    cmd.stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| spawn_error(gh, &e))?;
    let _job = absinthe_core::process::hold(&child);
    let pipe = child.stdin.take();
    // The input written within the same limit: a gh that does not read it cannot hold the IDE.
    let run = async move {
        if let (Some(mut pipe), Some(input)) = (pipe, stdin) {
            // gh may exit before reading it all: its exit code tells.
            let _ = pipe.write_all(&input).await;
        }
        child.wait_with_output().await
    };
    match tokio::time::timeout(limit, run).await {
        Ok(out) => out.map_err(|e| format!("gh : {e}")),
        Err(_) => Err(format!("gh n’a pas répondu en {} s.", limit.as_secs())),
    }
}

/// Why gh did not start. Through a `.cmd` shim, Rust refuses arguments cmd.exe could misread (`"`, `%`, line breaks…).
fn spawn_error(gh: &Path, e: &std::io::Error) -> String {
    let batch = gh.extension().is_some_and(|x| x.eq_ignore_ascii_case("cmd") || x.eq_ignore_ascii_case("bat"));
    if batch && e.kind() == std::io::ErrorKind::InvalidInput {
        return format!("Titre ou branche refusés par {} : un script batch ne peut pas recevoir certains caractères (guillemets, %, retours à la ligne). Simplifiez le titre ou installez gh.exe.", gh.display());
    }
    format!("gh : {e}")
}

impl Repo {
    /// The remote a pull request goes to: the current branch's (`branch.<b>.remote`), else `origin`, else the first.
    pub async fn forge_remote(&self) -> Result<Option<Remote>, GitError> {
        let mut remotes = self.remotes().await?;
        let branch = self.output(&["symbolic-ref", "--short", "-q", "HEAD"], true).await?;
        let branch = String::from_utf8_lossy(&branch.stdout).trim().to_string();
        let tracked = if branch.is_empty() { None } else { self.config(&format!("branch.{branch}.remote")).await? };
        let i = [tracked.as_deref(), Some("origin")].into_iter().flatten().find_map(|name| remotes.iter().position(|r| r.name == name)).unwrap_or(0);
        Ok((i < remotes.len()).then(|| remotes.swap_remove(i)))
    }

    /// The branch a pull request targets by default: the one `<remote>/HEAD` names (`main` when unknown).
    pub async fn default_base(&self, remote: &str) -> String {
        let out = self.output(&["symbolic-ref", "--short", "-q", &format!("refs/remotes/{remote}/HEAD")], true).await;
        let full = out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
        full.strip_prefix(&format!("{remote}/")).filter(|b| !b.is_empty()).unwrap_or("main").to_string()
    }

    async fn config(&self, key: &str) -> Result<Option<String>, GitError> {
        let out = self.output(&["config", "--get", key], true).await?;
        Ok((out.status == 0).then(|| String::from_utf8_lossy(&out.stdout).trim().to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_url_from_ssh_https_and_scp_remotes() {
        let web = |u: &str| remote_web_url(u);
        assert_eq!(web("git@github.com:o/r.git").as_deref(), Some("https://github.com/o/r"));
        assert_eq!(web("https://github.com/o/r.git").as_deref(), Some("https://github.com/o/r"));
        assert_eq!(web("https://github.com/o/r").as_deref(), Some("https://github.com/o/r"));
        assert_eq!(web("https://me:ghp_secret@github.com/o/r.git/").as_deref(), Some("https://github.com/o/r"), "no credential");
        assert_eq!(web("ssh://git@github.com/o/r.git").as_deref(), Some("https://github.com/o/r"));
        assert_eq!(web("ssh://git@github.com:22/o/r.git").as_deref(), Some("https://github.com/o/r"), "the ssh port is not the web's");
        assert_eq!(web("git://github.com/o/r.git").as_deref(), Some("https://github.com/o/r"));
        assert_eq!(web("https://gitlab.example.com:8443/g/sub/r.git").as_deref(), Some("https://gitlab.example.com:8443/g/sub/r"), "another forge: a link");
        for local in ["file:///C:/x/remote.git", "C:/x/remote.git", "C:\\x\\remote.git", "/srv/r.git", "../r.git", "", "git@github.com:"] {
            assert_eq!(web(local), None, "{local}");
        }
    }

    #[test]
    fn parses_pr_view_with_checks() {
        let pr = parse_pr_view(include_str!("../tests/fixtures/gh-pr-view.json")).unwrap();
        assert_eq!((pr.number, pr.draft, pr.state.as_str(), pr.url.as_str()), (12, true, "OPEN", "https://github.com/seoloon/absintheIDE/pull/12"));
        // build + ci/legacy passed; clippy failed; the running test and the pending status; a skipped job counts for none.
        assert_eq!(pr.checks, Checks { passed: 2, failed: 1, pending: 2 });
        let bare = parse_pr_view(r#"{"isDraft":false,"number":3,"state":"MERGED","statusCheckRollup":null,"url":"u"}"#).unwrap();
        assert_eq!((bare.draft, bare.state.as_str(), bare.checks), (false, "MERGED", Checks::default()));
        assert!(parse_pr_view("not json").is_err());
    }

    /// A stub `gh` (never the real one: it would use the machine's GitHub login) printing `stdout` / `stderr` and
    /// exiting with `code`.
    fn stub_gh(dir: &Path, name: &str, stdout: &str, stderr: &str, code: i32) -> PathBuf {
        std::fs::write(dir.join(format!("{name}.out")), stdout).unwrap();
        std::fs::write(dir.join(format!("{name}.err")), stderr).unwrap();
        if cfg!(windows) {
            let script = dir.join(format!("{name}.cmd"));
            std::fs::write(&script, format!("@echo off\r\ntype \"%~dp0{name}.out\"\r\ntype \"%~dp0{name}.err\" 1>&2\r\nexit /b {code}\r\n")).unwrap();
            script
        } else {
            let script = dir.join(name);
            std::fs::write(&script, format!("#!/bin/sh\ncat \"$(dirname \"$0\")/{name}.out\"\ncat \"$(dirname \"$0\")/{name}.err\" >&2\nexit {code}\n")).unwrap();
            #[cfg(unix)]
            std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
            script
        }
    }

    #[tokio::test]
    async fn pr_view_tells_found_none_and_logged_out() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let found = stub_gh(dir, "found", include_str!("../tests/fixtures/gh-pr-view.json"), "", 0);
        assert!(matches!(pr_view(&found, dir, None).await, PrLookup::Found { pr } if pr.number == 12));
        let none = stub_gh(dir, "none", "", "no pull requests found for branch \"feat/x\"\n", 1);
        assert_eq!(pr_view(&none, dir, None).await, PrLookup::NoPullRequest);
        let out = stub_gh(dir, "out", "", "To get started with GitHub CLI, please run:  gh auth login\n", 4);
        assert_eq!(pr_view(&out, dir, None).await, PrLookup::LoggedOut);
        let other = stub_gh(dir, "other", "", "fatal: https://me:ghp_secret@github.com/o/r unreachable\n", 1);
        assert_eq!(pr_view(&other, dir, None).await, PrLookup::Failed { message: "fatal: https://•••@github.com/o/r unreachable".into() });
    }

    /// A title a `.cmd` shim cannot receive is refused by Rust before any process starts: said in French.
    #[cfg(windows)]
    #[tokio::test]
    async fn a_title_refused_by_a_batch_shim_is_explained() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let gh = stub_gh(dir, "create", "https://github.com/o/r/pull/1\n", "", 0);
        let refused = pr_create(&gh, dir, None, "fix \"quoted\" 100%\nsecond line", "body", "main", false).await;
        assert!(refused.as_ref().is_err_and(|e| e.contains("script batch")), "{refused:?}");
        assert_eq!(pr_create(&gh, dir, None, "fix", "body", "main", true).await.as_deref(), Ok("https://github.com/o/r/pull/1"));
    }

    /// Restricted mode: the git commands gh runs in the repository get no hook and no fsmonitor either.
    #[tokio::test]
    async fn restricted_gh_runs_git_without_hooks() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let gh = if cfg!(windows) {
            let script = dir.join("env.cmd");
            std::fs::write(&script, "@echo off
echo %GIT_CONFIG_COUNT% %GIT_CONFIG_KEY_0%=%GIT_CONFIG_VALUE_0% %GIT_CONFIG_KEY_1%=%GIT_CONFIG_VALUE_1% 1>&2
exit /b 1
").unwrap();
            script
        } else {
            let script = dir.join("env");
            std::fs::write(&script, "#!/bin/sh
echo \"$GIT_CONFIG_COUNT $GIT_CONFIG_KEY_0=$GIT_CONFIG_VALUE_0 $GIT_CONFIG_KEY_1=$GIT_CONFIG_VALUE_1\" >&2
exit 1
").unwrap();
            #[cfg(unix)]
            std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
            script
        };
        let empty = dir.join("no-hooks");
        let PrLookup::Failed { message } = pr_view(&gh, dir, Some(&empty)).await else { panic!("the stub fails") };
        assert_eq!(message, format!("2 core.hooksPath={} core.fsmonitor=false", empty.display()));
    }
}
