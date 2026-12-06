//! AbsintheIDE Docker (conception Phase 5 §2): the engine API through `bollard` for state, events, logs, statistics
//! and `exec`; the user's `docker` command for Compose. No Tauri dependency.

pub mod completion;
pub mod compose;
pub mod detect;
pub mod dial;
pub mod engine;
pub mod logs;
pub mod model;
pub mod provision;
pub mod watch;

pub use detect::{DetectEnv, DockerState, Os};
pub use engine::{Action, Engine};
pub use model::{DockerError, DockerSnapshot};
