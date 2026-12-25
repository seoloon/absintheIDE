//! A plugin's connections (TCP or UDP): what arrives goes to its `Inbox` as it comes, they close with it.

use std::collections::HashMap;
use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::SyncSender;
use std::time::{Duration, Instant};

use crate::inbox::{Inbox, Source};
use crate::process::{queue, writer};

/// Open at once, at most.
pub(crate) const SOCKETS: usize = 16;
/// To reach the other end, at most.
const CONNECT: Duration = Duration::from_secs(10);
/// A write the other end does not take for this long ends the connection.
const WRITE_WAIT: Duration = Duration::from_secs(10);
/// How soon a closed UDP connection's reader notices (a UDP socket cannot be shut down).
const UDP_POLL: Duration = Duration::from_millis(200);

struct Open {
    /// To its writer thread.
    send: SyncSender<Vec<u8>>,
    /// Stops its reader: the plugin closed it or stopped.
    stop: Arc<AtomicBool>,
    /// Shut down at once when dropped (the plugin stopped); `None` once closed by the plugin, whose writes go first.
    tcp: Option<Arc<TcpStream>>,
    /// Its writer has finished (all sent, or it could not).
    written: Arc<AtomicBool>,
}

/// The writer's end of a TCP connection: shut down once what was sent is written (or could not be).
struct Closer(Arc<TcpStream>, Arc<AtomicBool>);

impl Drop for Closer {
    fn drop(&mut self) {
        let _ = self.0.shutdown(Shutdown::Both);
        self.1.store(true, Ordering::Relaxed);
    }
}

/// Closed by the plugin, still sending what it was given: it keeps its place among `SOCKETS` until done, `WRITE_WAIT` at
/// most, and is shut down when the plugin stops.
struct Draining {
    tcp: Arc<TcpStream>,
    written: Arc<AtomicBool>,
    since: Instant,
}

impl Drop for Draining {
    fn drop(&mut self) {
        let _ = self.tcp.shutdown(Shutdown::Both);
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(tcp) = &self.tcp {
            let _ = tcp.shutdown(Shutdown::Both);
        }
    }
}

#[derive(Default)]
pub(crate) struct Sockets {
    next: u32,
    open: HashMap<u32, Open>,
    /// Ended by the other end or an error: their reader has told the plugin.
    ended: Arc<std::sync::Mutex<Vec<u32>>>,
    draining: Vec<Draining>,
}

impl Sockets {
    /// Connects to the first of `addrs` that answers; `None` when `SOCKETS` are already open.
    pub(crate) fn connect(&mut self, udp: bool, addrs: &[SocketAddr], inbox: &Inbox) -> Option<std::io::Result<u32>> {
        for id in std::mem::take(&mut *self.ended.lock().unwrap()) {
            self.open.remove(&id);
        }
        self.draining.retain(|d| !d.written.load(Ordering::Relaxed) && d.since.elapsed() < WRITE_WAIT);
        if self.open.len() + self.draining.len() >= SOCKETS {
            return None;
        }
        let id = self.next + 1;
        let stop = Arc::new(AtomicBool::new(false));
        let written = Arc::new(AtomicBool::new(false));
        let opened = if udp { open_udp(id, addrs, inbox, &stop, &self.ended) } else { open_tcp(id, addrs, inbox, &stop, &self.ended, &written) };
        Some(opened.map(|(send, tcp)| {
            self.next = id;
            self.open.insert(id, Open { send, stop, tcp, written });
            id
        }))
    }

    /// TCP: more of the stream; UDP: one datagram. `None`: no such connection.
    pub(crate) fn send(&mut self, id: u32, data: &[u8]) -> Option<std::io::Result<()>> {
        let open = self.open.get(&id)?;
        Some(queue(&open.send, data, absinthe_i18n::tr!("rs.plugins.host.send_full")))
    }

    /// What was sent still goes, then it ends. `false`: no such connection.
    pub(crate) fn close(&mut self, id: u32) -> bool {
        let Some(mut open) = self.open.remove(&id) else { return false };
        if let Some(tcp) = open.tcp.take() {
            self.draining.push(Draining { tcp, written: open.written.clone(), since: Instant::now() });
        }
        true
    }
}

type Ended = Arc<std::sync::Mutex<Vec<u32>>>;

/// Reads with `read` until it ends, handing each piece over; then tells the plugin, once.
fn reader(id: u32, join: bool, inbox: &Inbox, stop: &Arc<AtomicBool>, ended: &Ended, mut read: impl FnMut(&mut [u8]) -> Option<usize> + Send + 'static) {
    let (inbox, stop, ended) = (inbox.clone(), stop.clone(), ended.clone());
    std::thread::spawn(move || {
        let mut buf = vec![0; 64 << 10];
        while !stop.load(Ordering::Relaxed) {
            match read(&mut buf) {
                Some(0) => continue,
                Some(n) => {
                    inbox.socket_data(id, buf[..n].to_vec(), join);
                    inbox.wait_room(Source::Socket(id));
                }
                None => break,
            }
        }
        ended.lock().unwrap().push(id);
        inbox.socket_closed(id);
    });
}

/// What writes to a socket, and the stream to shut down with it.
type Writer = (SyncSender<Vec<u8>>, Option<Arc<TcpStream>>);

fn open_tcp(id: u32, addrs: &[SocketAddr], inbox: &Inbox, stop: &Arc<AtomicBool>, ended: &Ended, written: &Arc<AtomicBool>) -> std::io::Result<Writer> {
    let mut last = std::io::Error::from(ErrorKind::AddrNotAvailable);
    let stream = addrs.iter().find_map(|a| TcpStream::connect_timeout(a, CONNECT).map_err(|e| last = e).ok()).ok_or(last)?;
    stream.set_write_timeout(Some(WRITE_WAIT))?;
    // One socket, shared, never a clone: on Windows a shutdown through a clone sometimes fails (`WSAENOTCONN`).
    let stream = Arc::new(stream);
    let (read, write) = (stream.clone(), Closer(stream.clone(), written.clone()));
    // The end of the stream ends it: `Some(0)` would mean "nothing yet" to the reader.
    reader(id, true, inbox, stop, ended, move |buf| (&*read).read(buf).ok().filter(|n| *n > 0));
    Ok((writer(move |data| (&*write.0).write_all(data)), Some(stream)))
}

fn open_udp(id: u32, addrs: &[SocketAddr], inbox: &Inbox, stop: &Arc<AtomicBool>, ended: &Ended) -> std::io::Result<Writer> {
    let to = *addrs.first().ok_or(ErrorKind::AddrNotAvailable)?;
    let socket = UdpSocket::bind(if to.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" })?;
    socket.connect(to)?;
    socket.set_read_timeout(Some(UDP_POLL))?;
    let (read, write) = (socket.try_clone()?, socket);
    reader(id, false, inbox, stop, ended, move |buf| match read.recv(buf) {
        Ok(n) => Some(n),
        // Nothing yet, or the other end is not listening (yet): UDP has no connection to lose.
        Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::ConnectionReset | ErrorKind::ConnectionRefused) => Some(0),
        Err(_) => None,
    });
    // A datagram that cannot go is lost, as UDP's are.
    Ok((writer(move |data| write.send(data).map(|_| ()).or(Ok(()))), None))
}

#[cfg(test)]
mod tests {
    use std::io::Read;
    use std::time::Duration;

    use super::Sockets;
    use crate::inbox::Inbox;

    /// On Windows a shutdown through a cloned socket sometimes fails: once in some hundreds, hence the number.
    #[test]
    fn a_closed_connection_always_ends_for_the_other_side() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addrs = [listener.local_addr().unwrap()];
        let inbox = Inbox::new(|| {});
        let mut sockets = Sockets::default();
        for n in 0..3000 {
            let id = sockets.connect(false, &addrs, &inbox).unwrap().unwrap();
            let (mut server, _) = listener.accept().unwrap();
            server.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            assert!(sockets.close(id));
            let read = server.read(&mut [0; 8]);
            assert!(!matches!(&read, Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut)), "connection {n} stayed open: {read:?}");
            inbox.take();
        }
    }
}
