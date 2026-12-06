//! A project on an SSH host: its files (SFTP) and its processes (SSH channels) as the core's `ProjectHost`.
use std::sync::Arc;

use absinthe_core::host::{HostId, ProjectHost};

use crate::connection::Connection;
use crate::exec::SshExec;
use crate::fs::RemoteFs;

static CONNECTIONS: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, Arc<Connection>>>> = std::sync::LazyLock::new(Default::default);

/// The live connection to `alias` (Git, tunnels and Docker run their commands on it).
pub fn connection(alias: &str) -> Option<Arc<Connection>> {
    CONNECTIONS.lock().unwrap().get(alias).cloned()
}

/// The aliases of the hosts connected now.
pub fn connected() -> Vec<String> {
    let mut v: Vec<String> = CONNECTIONS.lock().unwrap().keys().cloned().collect();
    v.sort();
    v
}

pub fn forget(alias: &str) {
    CONNECTIONS.lock().unwrap().remove(alias);
}

pub fn ssh_host(conn: Arc<Connection>) -> Arc<ProjectHost> {
    CONNECTIONS.lock().unwrap().insert(conn.config.alias.clone(), conn.clone());
    Arc::new(ProjectHost { id: HostId::Ssh(conn.config.alias.clone()), fs: Arc::new(RemoteFs::new(conn.clone())), exec: Arc::new(SshExec::new(conn)) })
}
