//! User settings, persisted as `<app_data>/settings.json` and shared by every window.
//! Unknown fields are ignored and missing ones take their default, so a file written by another
//! version still loads.

use std::io;

use serde::{Deserialize, Serialize};

use crate::persist::Store;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub enum Theme {
    #[default]
    Dark,
    Light,
    System,
}

/// Row and code line heights (design jet-01: comfortable 26/21 px, compact 22/19 px).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub enum Density {
    #[default]
    Comfortable,
    Compact,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub theme: Theme,
    pub density: Density,
    /// Types and parameter names shown in the code by the language server.
    pub inlay_hints: bool,
    /// rust-analyzer checks with `cargo clippy` instead of `cargo check`.
    pub clippy_check: bool,
    /// « Formater à l'enregistrement », by language (the editor's groups: `rust`, `typescript`, `css`…).
    pub format_on_save: Vec<String>,
    /// « Réglages › Git » : the `git` to run (empty: the `PATH`'s, then the IDE's MinGit).
    pub git_path: Option<String>,
    /// « Récupérer toutes les n min » (`git fetch`); 0: never (the default).
    pub git_fetch_minutes: u32,
    /// « Toujours --force-with-lease »: Push replaces remote commits (never a bare `--force`), after confirmation.
    pub git_force_with_lease: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: Theme::default(),
            density: Density::default(),
            inlay_hints: true,
            clippy_check: false,
            format_on_save: Vec::new(),
            git_path: None,
            git_fetch_minutes: 0,
            git_force_with_lease: false,
        }
    }
}

impl Store {
    /// Missing file → defaults; unreadable file → set aside as `.bak`, defaults.
    pub fn load_settings(&self) -> Settings {
        let file = self.settings_file();
        let Ok(bytes) = std::fs::read(&file) else { return Settings::default() };
        serde_json::from_slice(&bytes).unwrap_or_else(|_| {
            crate::persist::set_aside(&file);
            Settings::default()
        })
    }

    pub fn save_settings(&self, s: &Settings) -> io::Result<()> {
        crate::persist::write_atomic_sync(&self.settings_file(), &serde_json::to_vec_pretty(s).map_err(io::Error::other)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().to_path_buf());
        let s = Settings { theme: Theme::System, density: Density::Compact, inlay_hints: false, clippy_check: true, format_on_save: vec!["typescript".into()], git_path: Some("C:/Git/cmd/git.exe".into()), git_fetch_minutes: 5, git_force_with_lease: true };
        store.save_settings(&s).unwrap();
        assert_eq!(store.load_settings(), s);
    }

    #[test]
    fn missing_file_gives_defaults() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Store::new(dir.path().to_path_buf()).load_settings(), Settings::default());
    }

    #[test]
    fn missing_and_unknown_fields_are_tolerated() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().to_path_buf());
        std::fs::write(store.settings_file(), r#"{"theme":"light","futureOption":42}"#).unwrap();
        assert_eq!(store.load_settings(), Settings { theme: Theme::Light, ..Settings::default() });
    }

    #[test]
    fn corrupt_settings_fall_back_and_are_kept_aside() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().to_path_buf());
        std::fs::write(store.settings_file(), "{oops").unwrap();
        assert_eq!(store.load_settings(), Settings::default());
        assert!(dir.path().join("settings.json.bak").exists());
    }
}
