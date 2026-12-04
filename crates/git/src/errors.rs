//! Why a git call failed, as the UI shows it (banner, « Réessayer dans un terminal »).

use std::io;

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum GitError {
    NotARepo,
    /// No usable `git` (absent or too old).
    Missing,
    /// Another git process holds `index.lock`: never removed by the IDE. `output`: git's, empty when the IDE saw
    /// the lock before starting git (« Sortie › Git »).
    Locked { output: String },
    /// git needs credentials no manager gave: `command` is retried in a visible terminal.
    AuthRequired { command: String, output: String },
    /// git's whole output.
    Rejected { reason: String },
    Conflict { output: String },
    /// Pull on diverged branches without `pull.rebase` / `pull.ff`.
    Diverged,
    /// Push of a branch without upstream.
    NoUpstream,
    Failed { command: String, stderr: String, code: i32 },
    Cancelled,
}

impl GitError {
    /// The same error without any password of a URL it quotes (the IDE shows and logs errors).
    pub fn redacted(self) -> Self {
        use crate::refs::redact;
        match self {
            GitError::Locked { output } => GitError::Locked { output: redact(&output) },
            GitError::AuthRequired { command, output } => GitError::AuthRequired { command: redact(&command), output: redact(&output) },
            GitError::Rejected { reason } => GitError::Rejected { reason: redact(&reason) },
            GitError::Conflict { output } => GitError::Conflict { output: redact(&output) },
            GitError::Failed { command, stderr, code } => GitError::Failed { command: redact(&command), stderr: redact(&stderr), code },
            other => other,
        }
    }

    /// git could not be run or waited for.
    pub fn io(command: String, e: io::Error) -> Self {
        match e.kind() {
            io::ErrorKind::NotFound => GitError::Missing,
            io::ErrorKind::Interrupted => GitError::Cancelled,
            _ => GitError::Failed { command, stderr: e.to_string(), code: -1 },
        }
    }
}

/// What a failed write means, from git's output (`stdout` then `stderr`: a merge prints its conflicts on stdout).
/// `command`: the line « Réessayer dans un terminal » types.
pub fn classify(output: &str, code: i32, command: String) -> GitError {
    let has = |needles: &[&str]| needles.iter().any(|n| output.contains(n));
    if has(&["terminal prompts disabled", "could not read Username", "Permission denied (publickey)", "Host key verification failed"]) {
        GitError::AuthRequired { command, output: output.to_string() }
    } else if has(&["index.lock': File exists"]) {
        GitError::Locked { output: output.to_string() }
    } else if has(&["[rejected]", "non-fast-forward", "fetch first"]) {
        GitError::Rejected { reason: output.trim().to_string() }
    } else if has(&["CONFLICT", "Automatic merge failed"]) {
        GitError::Conflict { output: output.to_string() }
    } else {
        GitError::Failed { command, stderr: output.to_string(), code }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Real output of git 2.45.1.windows.1.
    const AUTH_HTTP: &str = "fatal: could not read Username for 'http://127.0.0.1:52311': terminal prompts disabled\n";
    const AUTH_SSH: &str = "git@github.com: Permission denied (publickey).\r\nfatal: Could not read from remote repository.\n\nPlease make sure you have the correct access rights\nand the repository exists.\n";
    const HOST_KEY: &str = "Host key verification failed.\r\nfatal: Could not read from remote repository.\n";
    const REFUSED: &str = "ssh: connect to host 127.0.0.1 port 1: Connection refused\r\nfatal: Could not read from remote repository.\n\nPlease make sure you have the correct access rights\nand the repository exists.\n";
    const REJECTED: &str = "To file://C:/tmp/remote.git\n ! [rejected]        main -> main (fetch first)\nerror: failed to push some refs to 'file://C:/tmp/remote.git'\nhint: Updates were rejected because the remote contains work that you do not\nhint: have locally. This is usually caused by another repository pushing to\nhint: the same ref. If you want to integrate the remote changes, use\nhint: 'git pull' before pushing again.\nhint: See the 'Note about fast-forwards' in 'git push --help' for details.\n";
    const CONFLICT: &str = "Auto-merging f\nCONFLICT (content): Merge conflict in f\nAutomatic merge failed; fix conflicts and then commit the result.\n";
    const LOCKED: &str = "fatal: Unable to create 'C:/tmp/a/.git/index.lock': File exists.\n\nAnother git process seems to be running in this repository, e.g.\nan editor opened by 'git commit'. Please make sure all processes\nare terminated then try again. If it still fails, a git process\nmay have crashed in this repository earlier:\nremove the file manually to continue.\n";

    #[test]
    fn classifies_auth_rejected_conflict_and_lock() {
        let classify = |output: &str, code| classify(output, code, "git push".into());
        let auth = |output: &str| GitError::AuthRequired { command: "git push".into(), output: output.into() };
        assert_eq!(classify(AUTH_HTTP, 128), auth(AUTH_HTTP));
        assert_eq!(classify(AUTH_SSH, 128), auth(AUTH_SSH));
        assert_eq!(classify(HOST_KEY, 128), auth(HOST_KEY));
        assert_eq!(classify(REJECTED, 1), GitError::Rejected { reason: REJECTED.trim().into() });
        assert_eq!(classify(CONFLICT, 1), GitError::Conflict { output: CONFLICT.into() });
        assert_eq!(classify(LOCKED, 128), GitError::Locked { output: LOCKED.into() });
        let leaked = GitError::Failed { command: "git remote add o https://u:tok@h/r".into(), stderr: "fatal: 'https://u:tok@h/r' x".into(), code: 1 };
        assert_eq!(leaked.redacted(), GitError::Failed { command: "git remote add o https://•••@h/r".into(), stderr: "fatal: 'https://•••@h/r' x".into(), code: 1 });
        // A server that cannot be reached is not a question of credentials.
        assert_eq!(classify(REFUSED, 128), GitError::Failed { command: "git push".into(), stderr: REFUSED.into(), code: 128 });
    }
}
