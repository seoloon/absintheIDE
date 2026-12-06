//! AbsintheIDE databases (conception Phase 5 §3): native drivers in text protocol behind one trait, results streamed
//! with pause and cancel, statements classified before they run. No Tauri dependency.

pub mod detect;
pub mod driver;
pub mod envfile;
pub mod export;
pub mod history;
pub mod mysql;
pub mod policy;
pub mod postgres;
pub mod profile;
pub mod redis_kv;
pub mod result;
pub mod sql;
pub mod sqlite;
pub mod tls;

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum Dialect {
    Postgres,
    MySql,
    MariaDb,
    Sqlite,
}
