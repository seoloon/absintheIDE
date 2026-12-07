//! Secrets (agents' API keys, MCP values; conception §8): in the system's credential store only — Windows Credential
//! Manager, macOS Keychain — under the app's identifier as the service and the secret's name as the account
//! (preflight F14: the verification instance never touches the author's entries). Never in a settings file, a journal
//! or a trace; never sent to a window: `get` is for the core (an agent's environment at launch).

use absinthe_i18n::tr;
use std::sync::Arc;

use keyring_core::{CredentialStore, Entry, Error};
use tauri::State;

pub struct Secrets {
    store: Option<Arc<CredentialStore>>,
    service: String,
    /// The service of the previous identifier: a secret found only there is copied under `service` when it is read.
    legacy: Option<String>,
}

impl Secrets {
    /// The system's store; `None` where there is none (a secret is then refused, never written elsewhere).
    pub fn system(service: &str, legacy: Option<&str>) -> Secrets {
        #[cfg(windows)]
        let store: Option<Arc<CredentialStore>> = windows_native_keyring_store::Store::new().ok().map(|s| s as Arc<CredentialStore>);
        #[cfg(target_os = "macos")]
        let store: Option<Arc<CredentialStore>> = apple_native_keyring_store::keychain::Store::new().ok().map(|s| s as Arc<CredentialStore>);
        #[cfg(not(any(windows, target_os = "macos")))]
        let store: Option<Arc<CredentialStore>> = None;
        Secrets { store, service: service.into(), legacy: legacy.map(String::from) }
    }

    #[cfg(test)]
    pub fn with_store(store: Arc<CredentialStore>, service: &str, legacy: Option<&str>) -> Secrets {
        Secrets { store: Some(store), service: service.into(), legacy: legacy.map(String::from) }
    }

    fn entry_in(&self, service: &str, name: &str) -> Result<Entry, String> {
        if name.trim().is_empty() {
            return Err(tr!("rs.app.secrets.empty_secret_name").into());
        }
        let store = self.store.as_ref().ok_or(tr!("rs.app.secrets.no_system_keychain_is_available"))?;
        Entry::new_in_store(store, service, name).map_err(|e| format!("trousseau : {e}"))
    }

    fn entry(&self, name: &str) -> Result<Entry, String> {
        self.entry_in(&self.service, name)
    }

    pub fn set(&self, name: &str, value: &str) -> Result<(), String> {
        self.entry(name)?.set_password(value).map_err(|e| format!("trousseau : {e}"))
    }

    /// `None`: no such secret.
    pub fn get(&self, name: &str) -> Result<Option<String>, String> {
        match self.entry(name)?.get_password() {
            Ok(v) => return Ok(Some(v)),
            Err(Error::NoEntry) => {}
            Err(e) => return Err(format!("trousseau : {e}")),
        }
        // Saved under the previous identifier: copied here (the old entry stays), then used as if it had always been here.
        let Some(old) = &self.legacy else { return Ok(None) };
        match self.entry_in(old, name)?.get_password() {
            Ok(v) => {
                self.set(name, &v)?;
                Ok(Some(v))
            }
            Err(Error::NoEntry) => Ok(None),
            Err(e) => Err(format!("trousseau : {e}")),
        }
    }

    /// Deleted under both services: a secret the user removed must not come back from the previous identifier.
    pub fn delete(&self, name: &str) -> Result<(), String> {
        let old = self.legacy.as_ref().map(|l| self.entry_in(l, name)).transpose()?;
        for e in std::iter::once(self.entry(name)?).chain(old) {
            match e.delete_credential() {
                Ok(()) | Err(Error::NoEntry) => {}
                Err(e) => return Err(format!("trousseau : {e}")),
            }
        }
        Ok(())
    }
}

/// The secret holding an agent's API key (`ANTHROPIC_API_KEY` of `claude-code`): « Réglages › Agents » writes it, the
/// agent's process gets it at launch.
pub fn api_key_name(agent: &str, var: &str) -> String {
    format!("agent:{agent}:{var}")
}

// The credential store blocks (Credential Manager, Keychain prompts): never on the async threads.
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn secret_set(secrets: State<'_, Arc<Secrets>>, name: String, value: String) -> Result<(), String> {
    let s = secrets.inner().clone();
    blocking(move || s.set(&name, &value)).await
}

#[tauri::command]
pub async fn secret_delete(secrets: State<'_, Arc<Secrets>>, name: String) -> Result<(), String> {
    let s = secrets.inner().clone();
    blocking(move || s.delete(&name)).await
}

/// Whether it is set (« Réglages › Agents » shows « enregistrée »); the value never leaves the core.
#[tauri::command]
pub async fn secret_exists(secrets: State<'_, Arc<Secrets>>, name: String) -> Result<bool, String> {
    let s = secrets.inner().clone();
    blocking(move || s.get(&name).map(|v| v.is_some())).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use absinthe_core::persist::Store;

    #[test]
    fn value_never_in_settings_file() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().to_path_buf());
        store.save_settings(&store.load_settings()).unwrap();
        // The mock store, never the author's Credential Manager (preflight F14).
        let secrets = Secrets::with_store(keyring_core::mock::Store::new().unwrap(), "com.seoloon.absinthe.test", None);
        let name = api_key_name("claude-code", "ANTHROPIC_API_KEY");
        assert_eq!(secrets.get(&name).unwrap(), None);
        secrets.set(&name, "sk-ant-secret-value-42").unwrap();
        assert_eq!(secrets.get(&name).unwrap().as_deref(), Some("sk-ant-secret-value-42"));
        // Nothing the core writes in its folders holds the value.
        for e in walk(dir.path()) {
            let bytes = std::fs::read(&e).unwrap();
            assert!(!String::from_utf8_lossy(&bytes).contains("sk-ant-secret-value-42"), "{}", e.display());
        }
        assert!(store.settings_file().is_file());
        secrets.delete(&name).unwrap();
        assert_eq!(secrets.get(&name).unwrap(), None);
        secrets.delete(&name).unwrap();
        assert!(secrets.set(" ", "x").is_err());
        assert!(Secrets { store: None, service: "x".into(), legacy: None }.set(&name, "x").is_err(), "no store: refused, never written elsewhere");
    }

    fn walk(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
        std::fs::read_dir(dir).unwrap().flatten().flat_map(|e| if e.path().is_dir() { walk(&e.path()) } else { vec![e.path()] }).collect()
    }

    #[test]
    fn secret_saved_under_the_previous_identifier_is_copied_on_read_and_deleted_everywhere() {
        let store: Arc<CredentialStore> = keyring_core::mock::Store::new().unwrap();
        let old = Secrets::with_store(store.clone(), "dev.old", None);
        old.set("agent:x:KEY", "sk-1").unwrap();
        let new = Secrets::with_store(store.clone(), "com.new", Some("dev.old"));
        assert_eq!(new.get("agent:x:KEY").unwrap().as_deref(), Some("sk-1"));
        assert_eq!(Secrets::with_store(store.clone(), "com.new", None).get("agent:x:KEY").unwrap().as_deref(), Some("sk-1"), "now under the new service");
        assert_eq!(new.get("other").unwrap(), None);
        new.delete("agent:x:KEY").unwrap();
        assert_eq!(new.get("agent:x:KEY").unwrap(), None, "a deleted secret does not come back from the old service");
    }
}
