//! An engine reached through connections the application opens itself (an SSH channel to the host's Docker socket):
//! no listener on this machine, nothing for another local process to connect to. An endpoint `dial://<name>` asks the
//! dialer registered under `<name>` for each new connection.
use std::collections::HashMap;
use std::future::Future;
use std::io;
use std::pin::Pin;
use std::sync::{Arc, LazyLock, Mutex};
use std::task::{Context, Poll};

use hyper::rt::{Read, ReadBufCursor, Write};
use hyper_util::client::legacy::connect::{Connected, Connection};
use hyper_util::rt::TokioIo;
use tokio::io::{AsyncRead, AsyncWrite};

pub trait Stream: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Stream for T {}

pub type Dial = Arc<dyn Fn() -> Pin<Box<dyn Future<Output = io::Result<Box<dyn Stream>>> + Send>> + Send + Sync>;

static DIALERS: LazyLock<Mutex<HashMap<String, Dial>>> = LazyLock::new(Default::default);

/// `dial://<name>` connects through `dial` from now on.
pub fn register(name: &str, dial: Dial) {
    DIALERS.lock().unwrap().insert(name.to_string(), dial);
}

pub fn unregister(name: &str) {
    DIALERS.lock().unwrap().remove(name);
}

pub(crate) fn find(name: &str) -> Option<Dial> {
    DIALERS.lock().unwrap().get(name).cloned()
}

pub(crate) struct Conn(TokioIo<Box<dyn Stream>>);

impl Read for Conn {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: ReadBufCursor<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_read(cx, buf)
    }
}

impl Write for Conn {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.0).poll_write(cx, buf)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_shutdown(cx)
    }
}

impl Connection for Conn {
    fn connected(&self) -> Connected {
        Connected::new()
    }
}

#[derive(Clone)]
pub(crate) struct Connector(pub Dial);

impl tower_service::Service<http::Uri> for Connector {
    type Response = Conn;
    type Error = io::Error;
    type Future = Pin<Box<dyn Future<Output = io::Result<Conn>> + Send>>;

    fn poll_ready(&mut self, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, _: http::Uri) -> Self::Future {
        let dial = self.0.clone();
        Box::pin(async move { Ok(Conn(TokioIo::new(dial().await?))) })
    }
}
