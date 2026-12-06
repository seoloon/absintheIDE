//! Port forwarding (`ssh -L`): a loopback listener whose connections go, through the SSH connection, to a TCP port or a
//! Unix socket of the remote machine (a database, the Docker engine). Dropping the `Tunnel` closes it.
use std::sync::Arc;

use crate::connection::Connection;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Tcp(String, u16),
    Unix(String),
}

pub struct Tunnel {
    /// The loopback port to connect to.
    pub port: u16,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Tunnel {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Tunnel {
    pub async fn open(conn: Arc<Connection>, target: Target) -> std::io::Result<Self> {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
        let port = listener.local_addr()?.port();
        let task = tokio::spawn(async move {
            while let Ok((mut socket, from)) = listener.accept().await {
                let (conn, target) = (conn.clone(), target.clone());
                tokio::spawn(async move {
                    let Ok(channel) = conn.open_forward(&target, &from.ip().to_string(), from.port()).await else { return };
                    let mut stream = channel.into_stream();
                    let _ = tokio::io::copy_bidirectional(&mut socket, &mut stream).await;
                });
            }
        });
        Ok(Self { port, task })
    }
}
