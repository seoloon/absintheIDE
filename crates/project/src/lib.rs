//! AbsintheIDE project (conception phase 3 §6): what a project is made of, detected by reading its manifests through
//! `Fs` (nothing is ever run to find out), its tasks (detected scripts and `.absinthe/run.toml` configurations, run in
//! a visible terminal of the core), and the pages of its Next.js apps. No Tauri dependency.

pub mod complete;
pub mod deps;
pub mod detect;
pub mod next_routes;
pub mod run_config;
pub mod tasks;
pub mod url;

pub use detect::{detect, ProjectProfile};
