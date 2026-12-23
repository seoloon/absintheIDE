//! AbsintheIDE plugins (conception phase 6 §3). Everything a plugin ships is untrusted input: validated here.

pub mod contributions;
pub mod host;
pub mod inbox;
pub mod index;
pub mod manifest;
pub mod media;
mod process;
mod socket;
pub mod resolve;
pub mod store;
pub mod tools;
pub mod view;
