//! AbsintheIDE language servers (ADR 0007). The core is the only client of each server process and
//! multiplexes it to every window's `@codemirror/lsp-client`. No Tauri dependency: the UI is reached
//! through `absinthe_core::events::EventSink`.

pub mod bundled_update;
pub mod cargo;
pub mod channel;
pub mod config;
pub mod edit;
pub mod framing;
pub mod mux;
pub mod prettier;
pub mod process;
pub mod resolve;
pub mod root;
pub mod supervisor;
pub mod symbols;
pub mod text;
pub mod uri;

/// Moved to `absinthe_core::process` (Phase 3).
pub use absinthe_core::process as job;
pub use supervisor::{BoxFuture, EditHandler, Lsp, ServerKey};
