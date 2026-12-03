//! AbsintheIDE debugging (conception §9). The core is the only DAP client: sessions are tokio tasks of the core, not
//! of a window, and reach the windows through `absinthe_core::events::EventSink`. The framing (`Content-Length`) and
//! the way adapters start (`Launcher`) are `absinthe_lsp`'s. No Tauri dependency.

pub mod breakpoints;
pub mod launch;
pub mod session;

pub use breakpoints::{Breakpoint, Breakpoints};
pub use session::{Adapter, Dap, SessionInfo, Start};
