//! What a database connection offers, whatever the engine: run a statement (streamed), list what it holds, describe a
//! table. One session per console; the core holds them (ADR 0002).
use async_trait::async_trait;
use serde::Serialize;

use crate::result::QueryHandle;
use crate::Dialect;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct DbError {
    pub message: String,
    /// Byte offset of the error in the statement, when the server says.
    pub position: Option<usize>,
}

impl std::fmt::Display for DbError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for DbError {}

impl DbError {
    pub fn new(message: impl Into<String>) -> Self {
        Self { message: message.into(), position: None }
    }
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum NodeKind {
    Database,
    Schema,
    Folder,
    Table,
    View,
    Function,
    Sequence,
    Trigger,
    Column,
}

/// One entry of the explorer's tree: `path` leads to it from the connection (`["public", "Tables", "projects"]`).
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Node {
    pub path: Vec<String>,
    pub kind: NodeKind,
    pub label: String,
    pub detail: Option<String>,
    pub count: Option<u64>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct ColumnInfo {
    pub name: String,
    pub ty: String,
    pub nullable: bool,
    pub default: Option<String>,
    pub pk: bool,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct IndexInfo {
    pub name: String,
    pub unique: bool,
    pub columns: Vec<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ForeignKey {
    pub columns: Vec<String>,
    pub target: String,
    pub target_columns: Vec<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TableInfo {
    pub columns: Vec<ColumnInfo>,
    pub indexes: Vec<IndexInfo>,
    pub foreign_keys: Vec<ForeignKey>,
    pub ddl: String,
}

#[async_trait]
pub trait DbSession: Send + Sync {
    fn dialect(&self) -> Dialect;
    /// Runs one statement (the caller splits scripts with `sql::split`), the result streaming. Starting a statement
    /// stops the one this session still holds paused.
    async fn execute(&self, sql: &str) -> Result<QueryHandle, DbError>;
    /// What is under `path` (`[]`: the connection's top level).
    async fn children(&self, path: &[String]) -> Result<Vec<Node>, DbError>;
    async fn table(&self, path: &[String]) -> Result<TableInfo, DbError>;
}
