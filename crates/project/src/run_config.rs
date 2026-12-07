//! `.absinthe/run.toml`: the project's run configurations (`[[run]] name, command, cwd, env, debug`). A configuration
//! the IDE did not write on this machine (a cloned repository's) runs only after its command was shown and allowed:
//! remembered by fingerprint, per project (`persist::RUN_APPROVED`, the same store as `launch.toml`'s).

use absinthe_i18n::tr;
use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use absinthe_core::fs::Fs;
use absinthe_core::persist::{fingerprint, Store, RUN_APPROVED};
use serde::{Deserialize, Serialize};

/// Relative to the project root.
pub const FILE: &str = ".absinthe/run.toml";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct RunConfig {
    pub name: String,
    /// One line for the terminal's shell (PowerShell on Windows, the user's shell elsewhere).
    pub command: String,
    /// Relative to the project root (default: the root).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    /// The `.absinthe/launch.toml` configuration the insect starts for this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub debug: Option<String>,
}

impl RunConfig {
    /// Of what it runs (command, folder, environment): renaming it or linking it to a debug configuration is not
    /// asked again; any other change is.
    pub fn fingerprint(&self) -> String {
        let what = serde_json::json!({ "command": self.command, "cwd": self.cwd, "env": self.env });
        fingerprint(what.to_string().as_bytes())
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct RunConfigs {
    #[serde(default, rename = "run")]
    pub runs: Vec<RunConfig>,
}

impl RunConfigs {
    pub fn parse(text: &str) -> Result<Self, String> {
        toml::from_str(text).map_err(|e| format!("{FILE} : {e}"))
    }

    /// Names written more than once (only the first of each runs): what the window reports.
    pub fn duplicates(&self) -> Vec<&str> {
        let mut out: Vec<&str> = Vec::new();
        for (i, r) in self.runs.iter().enumerate() {
            if self.runs[..i].iter().any(|o| o.name == r.name) && !out.contains(&r.name.as_str()) {
                out.push(&r.name);
            }
        }
        out
    }

    /// The file's text ("" when absent).
    pub async fn read(fs: &dyn Fs, root: &Path) -> Result<String, String> {
        match fs.read(&root.join(FILE)).await {
            Ok(b) => String::from_utf8(b).map_err(|_| tr!("rs.project.run_config.is_not_utf_8", file = FILE)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(String::new()),
            Err(e) => Err(format!("{FILE} : {e}")),
        }
    }

    /// The project's configurations (none without the file).
    pub async fn load(fs: &dyn Fs, root: &Path) -> Result<Self, String> {
        Self::parse(&Self::read(fs, root).await?)
    }

    /// The text `save` writes: the file as it is (comments kept), then `config`. A name already there is refused.
    pub fn appended(current: &str, config: &RunConfig) -> Result<String, String> {
        if Self::parse(current)?.runs.iter().any(|r| r.name == config.name) {
            return Err(tr!("rs.project.run_config.a_configuration_already_exists_in", a0 = config.name, file = FILE));
        }
        let mut text = current.to_string();
        if !text.is_empty() {
            text.push_str(if text.ends_with('\n') { "\n" } else { "\n\n" });
        }
        text.push_str(&toml::to_string(&RunConfigs { runs: vec![config.clone()] }).map_err(|e| e.to_string())?);
        // A file holding `run = [...]` inline is refused rather than broken.
        Self::parse(&text)?;
        Ok(text)
    }

    /// Adds `config` at the end of `.absinthe/run.toml` (created if needed). The caller then approves it: the IDE
    /// wrote it, on the user's request.
    pub async fn save(fs: &dyn Fs, root: &Path, config: &RunConfig) -> Result<(), String> {
        let text = Self::appended(&Self::read(fs, root).await?, config)?;
        let dir = root.join(".absinthe");
        if let Err(e) = fs.create_dir(&dir).await
            && e.kind() != io::ErrorKind::AlreadyExists
        {
            return Err(format!(".absinthe : {e}"));
        }
        fs.write_atomic(&root.join(FILE), text.as_bytes()).await.map_err(|e| format!("{FILE} : {e}"))
    }
}

/// Whether the user allowed what `config` runs in this project (blocking: reads the app's data).
pub fn is_trusted(store: &Store, root: &Path, config: &RunConfig) -> bool {
    store.is_approved(root, RUN_APPROVED, &config.fingerprint())
}

/// Blocking: writes the app's data.
pub fn approve(store: &Store, root: &Path, hash: &str) -> Result<(), String> {
    store.approve(root, RUN_APPROVED, hash).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use absinthe_core::fs::LocalFs;

    fn dev() -> RunConfig {
        RunConfig {
            name: "Serveur".into(),
            command: "pnpm dev --port 5174".into(),
            cwd: Some("ui".into()),
            env: BTreeMap::from([("DEBUG".into(), "1".into())]),
            debug: Some("Chrome".into()),
        }
    }

    #[tokio::test]
    async fn roundtrip_and_trust_by_hash() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("p");
        std::fs::create_dir(&root).unwrap();
        let store = Store::new(dir.path().join("data"));

        // Written by the IDE (folder created), read back as written; comments of a hand-written file survive.
        RunConfigs::save(&LocalFs, &root, &dev()).await.unwrap();
        assert_eq!(RunConfigs::load(&LocalFs, &root).await.unwrap().runs, [dev()]);
        let hand = "# à moi\n[[run]]\nname = \"a\"\ncommand = \"echo a\"\n";
        std::fs::write(root.join(FILE), hand).unwrap();
        RunConfigs::save(&LocalFs, &root, &dev()).await.unwrap();
        let text = std::fs::read_to_string(root.join(FILE)).unwrap();
        assert!(text.starts_with(hand), "{text}");
        assert_eq!(RunConfigs::load(&LocalFs, &root).await.unwrap().runs.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["a", "Serveur"]);
        assert!(RunConfigs::save(&LocalFs, &root, &dev()).await.is_err(), "same name refused");
        assert!(RunConfigs::parse("[[run]]\nname = 1\n").is_err());
        let twice = RunConfigs::parse("[[run]]\nname = \"a\"\ncommand = \"x\"\n[[run]]\nname = \"a\"\ncommand = \"y\"\n").unwrap();
        assert_eq!(twice.duplicates(), ["a"], "a hand-written file can repeat a name");
        assert!(RunConfigs { runs: vec![dev()] }.duplicates().is_empty());

        // Trust: by fingerprint of what runs, per project.
        assert!(!is_trusted(&store, &root, &dev()));
        approve(&store, &root, &dev().fingerprint()).unwrap();
        assert!(is_trusted(&store, &root, &dev()));
        assert!(!is_trusted(&store, &dir.path().join("other"), &dev()), "another project");
        let renamed = RunConfig { name: "Autre nom".into(), debug: None, ..dev() };
        assert!(is_trusted(&store, &root, &renamed), "the name does not change what runs");
        for changed in [
            RunConfig { command: "pnpm dev --port 5175".into(), ..dev() },
            RunConfig { cwd: None, ..dev() },
            RunConfig { env: BTreeMap::from([("DEBUG".into(), "2".into())]), ..dev() },
        ] {
            assert!(!is_trusted(&store, &root, &changed), "{changed:?}");
        }
    }
}
