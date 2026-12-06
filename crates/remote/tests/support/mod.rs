//! A small SSH server for the tests: one host key, one password, `exec` answering `out:<command>`.
use std::net::SocketAddr;
use std::sync::Arc;

use russh::keys::{Algorithm, PrivateKey};
use russh::server::{self, Auth, Msg, Session};
use russh::{Channel, ChannelId};
use tokio::net::TcpListener;

pub struct TestServer {
    pub port: u16,
}

#[derive(Clone)]
struct Handler {
    password: String,
}

impl server::Server for Handler {
    type Handler = Handler;
    fn new_client(&mut self, _: Option<SocketAddr>) -> Handler {
        self.clone()
    }
}

impl server::Handler for Handler {
    type Error = russh::Error;

    async fn auth_password(&mut self, _user: &str, password: &str) -> Result<Auth, Self::Error> {
        Ok(if password == self.password { Auth::Accept } else { Auth::reject() })
    }

    async fn channel_open_session(&mut self, _channel: Channel<Msg>, reply: server::ChannelOpenHandle, _session: &mut Session) -> Result<(), Self::Error> {
        reply.accept().await;
        Ok(())
    }

    async fn exec_request(&mut self, channel: ChannelId, data: &[u8], session: &mut Session) -> Result<(), Self::Error> {
        session.channel_success(channel)?;
        session.data(channel, format!("out:{}", String::from_utf8_lossy(data)).into_bytes())?;
        session.exit_status_request(channel, 3)?;
        session.eof(channel)?;
        session.close(channel)?;
        Ok(())
    }
}

pub async fn start(password: &str) -> TestServer {
    let host_key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
    let config = Arc::new(server::Config { keys: vec![host_key.clone()], auth_rejection_time: std::time::Duration::from_millis(1), auth_rejection_time_initial: Some(std::time::Duration::ZERO), ..Default::default() });
    let socket = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = socket.local_addr().unwrap().port();
    let mut handler = Handler { password: password.to_string() };
    tokio::spawn(async move {
        let _ = server::Server::run_on_socket(&mut handler, config, &socket).await;
    });
    TestServer { port }
}
