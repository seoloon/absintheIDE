//! AbsintheIDE Git (conception §2): drives the user's `git` command and parses its porcelain output; no library
//! (hooks, signing, credential managers and filters stay git's). No Tauri dependency.

pub mod clone;
pub mod errors;
pub mod forge;
pub mod graph;
pub mod locate;
pub mod log;
pub mod queue;
pub mod refresh;
pub mod refs;
pub mod repo;
pub mod runner;
pub mod status;
pub mod write;

pub use errors::{GitError, classify};
pub use repo::Repo;
pub use runner::{GitOutput, GitRunner, LocalGit};
pub use write::{GitOp, Loss};
