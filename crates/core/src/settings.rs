//! User settings, persisted as `<app_data>/settings.json` and shared by every window.
//! Unknown fields are ignored and missing ones take their default, so a file written by another
//! version still loads.

use absinthe_i18n::tr;
use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::fs::Fs;
use crate::persist::Store;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub enum Theme {
    #[default]
    Dark,
    Light,
    System,
}

/// Which releases « Mises à jour » follows: `Beta` also sees `-beta.N` versions.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum UpdateChannel {
    Stable,
    Beta,
}

/// A pre-release build follows the pre-releases, until the user chooses otherwise.
impl Default for UpdateChannel {
    fn default() -> Self {
        if env!("CARGO_PKG_VERSION").contains('-') { Self::Beta } else { Self::Stable }
    }
}

pub const SETTINGS_VERSION: u32 = 1;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Of the file's format.
    pub version: u32,
    /// Fields this version does not know (written by a newer one): kept as they are.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
    /// « Langue » : `system`, `fr`, `en` (`absinthe_i18n::set_language`).
    pub language: String,
    pub theme: Theme,
    /// A theme of a plugin (`<plugin>/<theme>`), applied over `theme`.
    pub plugin_theme: Option<String>,
    /// « Taille de l'interface »: the whole interface's zoom factor (0.5 to 2, 1 by default).
    pub ui_scale: f64,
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
    /// « Intégration du shell » : new terminals mark their prompt and commands (OSC 633); off: started as in Phase 1.
    pub shell_integration: bool,
    /// « Shell » : the program of new terminals (`launch::shells`); `None`: the default one.
    pub terminal_shell: Option<String>,
    /// « Suggestions » of the terminals (their menu, `Ctrl+Espace`); off: every key goes to the shell.
    pub terminal_suggestions: bool,
    /// « Journal » : `error`, `warn`, `info` or `debug` (`ABSINTHE_LOG` wins).
    pub log_level: String,
    /// The tool bar's order (`|`: a separator); empty: the first one.
    pub toolbar_order: Vec<String>,
    /// The tools left off the bar.
    pub toolbar_hidden: Vec<String>,
    /// « Canal » of the IDE's updates.
    pub update_channel: UpdateChannel,
    /// « Rechercher les mises à jour automatiquement » (60 s after startup, then every 24 h); the only automatic network access.
    pub update_auto_check: bool,
    /// « Agent par défaut » (Réglages › Agents): the one « Corriger avec l'agent » and « Demander… » start; `None`: the first installed.
    pub default_agent: Option<String>,
    /// « Mémoire d'un serveur de langage »: past this many MiB a server is restarted (0: no ceiling).
    pub lsp_memory_mb: u32,
    /// « Discord »: the project and language shown as the user's activity.
    pub discord_presence: bool,
    /// Minutes a project stays in the background before its language servers stop (0: never).
    pub lsp_background_minutes: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            version: SETTINGS_VERSION,
            extra: Default::default(),
            language: "system".into(),
            theme: Theme::default(),
            plugin_theme: None,
            ui_scale: 1.0,
            inlay_hints: true,
            clippy_check: false,
            format_on_save: Vec::new(),
            git_path: None,
            git_fetch_minutes: 0,
            git_force_with_lease: false,
            shell_integration: true,
            terminal_shell: None,
            terminal_suggestions: true,
            log_level: "info".into(),
            toolbar_order: Vec::new(),
            toolbar_hidden: Vec::new(),
            update_channel: UpdateChannel::default(),
            update_auto_check: true,
            default_agent: None,
            discord_presence: false,
            lsp_background_minutes: 10,
            lsp_memory_mb: 4096,
        }
    }
}

impl Store {
    /// Missing file → defaults; unreadable file → set aside as `.bak`, defaults.
    pub fn load_settings(&self) -> Settings {
        let file = self.settings_file();
        let Ok(bytes) = std::fs::read(&file) else { return Settings::default() };
        // An older format is kept as it was before the next save rewrites it.
        if let Ok(old) = serde_json::from_slice::<serde_json::Value>(&bytes) {
            let version = old["version"].as_u64().unwrap_or(0);
            let kept = file.with_file_name(format!("settings.v{version}.json.bak"));
            if version < u64::from(SETTINGS_VERSION) && !kept.exists() {
                let _ = std::fs::write(kept, &bytes);
            }
        }
        serde_json::from_slice(&bytes).unwrap_or_else(|_| {
            crate::persist::set_aside(&file);
            Settings::default()
        })
    }

    pub fn save_settings(&self, s: &Settings) -> io::Result<()> {
        crate::persist::write_atomic_sync(&self.settings_file(), &serde_json::to_vec_pretty(s).map_err(io::Error::other)?)
    }
}

/// The user's shortcuts file, in the config folder (conception phase 3 §5).
pub const KEYBINDINGS: &str = "keybindings.json";

/// `keybindings.json`: shortcut id → combination (`""` disables it), over the interface's defaults. Values are kept as
/// written: the interface checks them and says what it ignored.
pub type Keybindings = BTreeMap<String, serde_json::Value>;

/// The user's shortcuts. Missing file → none; unreadable or not a JSON object → none, and why (for « Sortie »). The
/// file is left as it is: the user fixes it.
pub async fn load_keybindings(fs: &dyn Fs, file: &Path) -> (Keybindings, Option<String>) {
    let bytes = match fs.read(file).await {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return (Keybindings::new(), None),
        Err(e) => return (Keybindings::new(), Some(tr!("rs.core.settings.unreadable_the_default_shortcuts_are", a0 = file.display(), e = e))),
    };
    match serde_json::from_slice(&bytes) {
        Ok(k) => (k, None),
        Err(e) => (Keybindings::new(), Some(tr!("rs.core.settings.invalid_the_default_shortcuts_are", a0 = file.display(), e = e))),
    }
}

/// Writes the user's shortcuts (its folder created if needed). Refused over a file that does not parse: its entries
/// would be lost (the user fixes it first).
pub async fn save_keybindings(fs: &dyn Fs, file: &Path, k: &Keybindings) -> io::Result<()> {
    if let Ok(bytes) = fs.read(file).await
        && serde_json::from_slice::<Keybindings>(&bytes).is_err()
    {
        return Err(io::Error::new(io::ErrorKind::InvalidData, tr!("rs.core.settings.is_invalid_fix_it_first", a0 = file.display())));
    }
    if let Some(dir) = file.parent() {
        match fs.create_dir(dir).await {
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
            _ => {}
        }
    }
    fs.write_atomic(file, &serde_json::to_vec_pretty(k).map_err(io::Error::other)?).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs::LocalFs;

    #[test]
    fn settings_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().to_path_buf());
        let s = Settings { version: SETTINGS_VERSION, extra: Default::default(), language: "en".into(), theme: Theme::System, plugin_theme: Some("a.b/c".into()), ui_scale: 1.25, inlay_hints: false, clippy_check: true, format_on_save: vec!["typescript".into()], git_path: Some("C:/Git/cmd/git.exe".into()), git_fetch_minutes: 5, git_force_with_lease: true, shell_integration: false, terminal_shell: Some("C:/Program Files/Git/bin/bash.exe".into()), terminal_suggestions: false, log_level: "debug".into(), toolbar_order: vec!["git".into(), "|".into()], toolbar_hidden: vec!["db".into()], update_channel: UpdateChannel::Beta, update_auto_check: false, default_agent: Some("codex".into()), lsp_memory_mb: 2048, discord_presence: true, lsp_background_minutes: 30 };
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
        let extra = [("futureOption".to_string(), 42.into())].into_iter().collect();
        assert_eq!(store.load_settings(), Settings { theme: Theme::Light, extra, ..Settings::default() });
    }

    #[tokio::test]
    async fn keybindings_roundtrip_missing_and_invalid() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("config").join(KEYBINDINGS);
        assert_eq!(load_keybindings(&LocalFs, &file).await, (Keybindings::new(), None), "missing: none");
        let k = Keybindings::from([("palette".to_string(), serde_json::json!("Ctrl+Maj+J")), ("quickOpen".to_string(), serde_json::json!(""))]);
        save_keybindings(&LocalFs, &file, &k).await.unwrap();
        assert_eq!(load_keybindings(&LocalFs, &file).await, (k, None), "written in a folder created for it");
        std::fs::write(&file, "{ \"palette\": ").unwrap();
        let (none, error) = load_keybindings(&LocalFs, &file).await;
        assert!(none.is_empty());
        assert!(error.unwrap().contains("keybindings.json"), "says which file, for « Sortie »");
        assert!(file.exists(), "an invalid file is left for the user to fix");
        let other = Keybindings::from([("save".to_string(), serde_json::json!("Ctrl+Maj+S"))]);
        assert!(save_keybindings(&LocalFs, &file, &other).await.is_err(), "never written over");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ \"palette\": ", "the user's text is kept");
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
