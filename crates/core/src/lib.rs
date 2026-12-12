//! AbsintheIDE core. Owns the state of the projects, documents and terminals; the windows only display it.
//! Never depends on the interface: it talks to it through traits.

pub mod app;
pub mod changeset;
pub mod diagnostics;
pub mod document;
pub mod environments;
pub mod events;
pub mod fs;
pub mod host;
pub mod ids;
pub mod logging;
pub mod migrate;
pub mod persist;
pub mod process;
pub mod project;
pub mod quote;
pub mod settings;
pub mod settings_io;
pub mod terminal;
pub mod trust;
pub mod watch;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    #[test]
    fn version_is_the_crate_version() {
        assert_eq!(super::VERSION, env!("CARGO_PKG_VERSION"));
    }
}
