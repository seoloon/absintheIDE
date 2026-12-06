//! A project on an SSH host: its files (SFTP) and its processes (SSH channels) as the core's `ProjectHost`.
use std::sync::Arc;

use absinthe_core::host::{HostId, ProjectHost};

use crate::connection::Connection;
use crate::exec::SshExec;
use crate::fs::RemoteFs;

pub fn ssh_host(conn: Arc<Connection>) -> Arc<ProjectHost> {
    Arc::new(ProjectHost { id: HostId::Ssh(conn.config.alias.clone()), fs: Arc::new(RemoteFs::new(conn.clone())), exec: Arc::new(SshExec::new(conn)) })
}
