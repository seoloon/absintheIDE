//! Why a git call failed, as the UI shows it (banner, « Réessayer dans un terminal »).

use std::io;

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum GitError {
    NotARepo,
    /// No usable `git` (absent or too old).
    Missing,
    /// Another git process holds `index.lock`: never removed by the IDE.
    Locked,
    /// git needs credentials no manager gave: `command` is retried in a visible terminal.
    AuthRequired { command: String },
    Rejected { reason: String },
    Conflict,
    /// Pull on diverged branches without `pull.rebase` / `pull.ff`.
    Diverged,
    /// Push of a branch without upstream.
    NoUpstream,
    Failed { command: String, stderr: String, code: i32 },
    Cancelled,
}

impl GitError {
    /// git could not be run or waited for.
    pub fn io(command: String, e: io::Error) -> Self {
        match e.kind() {
            io::ErrorKind::NotFound => GitError::Missing,
            io::ErrorKind::Interrupted => GitError::Cancelled,
            _ => GitError::Failed { command, stderr: e.to_string(), code: -1 },
        }
    }
}
