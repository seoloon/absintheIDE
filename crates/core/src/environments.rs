//! A project's environments (« dev », « test »…, conception phase 5 §3.9): named sets of variables, some secret
//! (kept in the keychain, only a reference here), and the connection and services that go with them. They live in the
//! IDE's data folder, never in the repository.
use absinthe_i18n::tr;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::persist::Store;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Value {
    Plain { value: String },
    /// A keychain entry's name: the value never sits here.
    Secret { reference: String },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ServiceRef {
    Compose { file: String, service: String },
    Container { id: String },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Environment {
    pub name: String,
    #[serde(default)]
    pub vars: Vec<(String, Value)>,
    #[serde(default)]
    pub services: Vec<ServiceRef>,
    /// The database connection (its id) this environment points at.
    #[serde(default)]
    pub connection: Option<String>,
}

pub const DEV: &str = "dev";
const FOLDER: &str = "environments";

/// `KEY=value` lines of a `.env` file (comments, blank lines and `export ` skipped; quotes removed).
pub fn parse_dotenv(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|l| {
            let l = l.trim();
            let l = l.strip_prefix("export ").unwrap_or(l);
            let (k, v) = l.split_once('=')?;
            let k = k.trim();
            (!k.is_empty() && !l.starts_with('#') && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')).then(|| (k.to_string(), v.trim().trim_matches(['"', '\'']).to_string()))
        })
        .collect()
}

/// The saved environments of `root`, with `dev` always first (its variables are the project's `.env`, read now).
pub fn load(store: &Store, root: &Path) -> Vec<Environment> {
    let mut all: Vec<Environment> = store.load_project(root, FOLDER).unwrap_or_default();
    let dotenv = std::fs::read_to_string(root.join(".env")).map(|t| parse_dotenv(&t)).unwrap_or_default();
    let dev = Environment { name: DEV.into(), vars: dotenv.into_iter().map(|(k, v)| (k, Value::Plain { value: v })).collect(), ..Default::default() };
    all.retain(|e| e.name != DEV);
    all.insert(0, dev);
    all
}

/// `dev` is not saved (it is the `.env`); an environment's name is one word.
pub fn save(store: &Store, root: &Path, envs: &[Environment]) -> Result<(), String> {
    for e in envs {
        if e.name.trim().is_empty() || e.name.chars().any(|c| c.is_whitespace() || c == '/' || c == '\\') {
            return Err(tr!("rs.core.environments.environment_name_refused", a0 = format!("{:?}", e.name)));
        }
    }
    let kept: Vec<&Environment> = envs.iter().filter(|e| e.name != DEV).collect();
    store.save_project(root, FOLDER, &kept).map_err(|e| e.to_string())
}

/// The variables to give a shell: plain values, secrets resolved by `secret` (a name the keychain does not know is
/// left out, not empty).
pub fn resolve(env: &Environment, secret: &dyn Fn(&str) -> Option<String>) -> Vec<(String, String)> {
    env.vars
        .iter()
        .filter_map(|(k, v)| match v {
            Value::Plain { value } => Some((k.clone(), value.clone())),
            Value::Secret { reference } => secret(reference).map(|s| (k.clone(), s)),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::Terminals;
    use crate::events::RecordingSink;
    use crate::ids::WorkspaceId;
    use std::sync::Arc;

    #[test]
    fn stored_outside_repo() {
        let (data, repo) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        std::fs::write(repo.path().join(".env"), "# c\nDATABASE_URL=\"postgres://x\"\nexport PORT=3000\n").unwrap();
        let store = Store::new(data.path().to_path_buf());
        let mut envs = load(&store, repo.path());
        assert_eq!((envs[0].name.as_str(), envs[0].vars.len()), ("dev", 2), "dev: the .env");
        envs.push(Environment { name: "test".into(), vars: vec![("TOKEN".into(), Value::Secret { reference: "env/test/TOKEN".into() })], ..Default::default() });
        save(&store, repo.path(), &envs).unwrap();
        // Nothing was written in the repository; the data folder holds it, without any secret value.
        let in_repo: Vec<_> = std::fs::read_dir(repo.path()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(in_repo, [".env"]);
        let back = load(&store, repo.path());
        assert_eq!(back.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["dev", "test"]);
        assert!(save(&store, repo.path(), &[Environment { name: "a b".into(), ..Default::default() }]).is_err());
        let got = resolve(&back[1], &|r| (r == "env/test/TOKEN").then(|| "s3".to_string()));
        assert_eq!(got, [("TOKEN".to_string(), "s3".to_string())]);
        assert!(resolve(&back[1], &|_| None).is_empty(), "an unknown secret is left out");
    }

    #[test]
    fn switch_affects_new_terminals_only() {
        let t = Terminals::new(Arc::new(RecordingSink::default()), tempfile::tempdir().unwrap().path().to_path_buf());
        let ws = WorkspaceId(1);
        assert!(t.env_of(ws).is_empty());
        t.set_env(ws, vec![("DATABASE_URL".into(), "postgres://test".into())]);
        assert_eq!(t.env_of(ws), [("DATABASE_URL".to_string(), "postgres://test".to_string())]);
        // Another project is not touched.
        assert!(t.env_of(WorkspaceId(2)).is_empty());
        t.set_env(ws, vec![]);
        assert!(t.env_of(ws).is_empty());
    }
}
