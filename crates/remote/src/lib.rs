//! AbsintheIDE remote development (conception phase 5 §4): the user's OpenSSH configuration read as OpenSSH reads it,
//! the `known_hosts` check, SSH connections and what runs over them. No Tauri dependency.

pub mod config;
pub mod connection;
pub mod exec;
pub mod fs;
pub mod git;
pub mod host;
pub mod known_hosts;
pub mod inspect;
pub mod lsp;
pub mod pty;
pub mod search;
pub mod tunnel;
pub mod uri;
pub mod watch;
