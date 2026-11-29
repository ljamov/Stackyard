//! Sleep when idle: a database server or a PHP process that nobody has
//! used for a while is stopped to give its memory back, and started again
//! the moment something connects.
//!
//! While a process may sleep, it listens on a private port and Stackyard
//! holds the usual one (3306, a PHP version's FastCGI port). Each
//! connection is passed through to the process, starting it first when it
//! sleeps, so sites, phpMyAdmin and the Databases screen wake it simply by
//! connecting. The [`crate::supervisor`] puts a process to sleep once no
//! connection has been open for its idle time.

use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::{Error, Result};

/// How long a waking process may take before the connection is given up.
const WAKE_TIMEOUT: Duration = Duration::from_secs(60);

/// Sleep settings of a process; see [`crate::supervisor::ProcessSpec::wake_on`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WakeOn {
    /// The port programs connect to; the process itself listens on its
    /// spec's (private) port.
    pub port: u16,
    /// No connection for this long puts it to sleep.
    pub idle: Duration,
}

/// Starts the process when it sleeps; `false` when it could not start.
pub(crate) type Wake = Box<dyn Fn() -> bool + Send + Sync>;

/// Holds the public port and passes connections to the process.
pub(crate) struct Proxy {
    public: u16,
    target: u16,
    open: AtomicUsize,
    last_used: Mutex<Instant>,
    closed: AtomicBool,
    waking: Mutex<()>,
    accept: Mutex<Option<JoinHandle<()>>>,
}

impl Proxy {
    /// Listens on `public` and passes each connection to `target`, calling
    /// `wake` first so a sleeping process starts.
    pub fn start(public: u16, target: u16, wake: Wake) -> Result<Arc<Proxy>> {
        let listener =
            TcpListener::bind((Ipv4Addr::LOCALHOST, public)).map_err(|_| Error::PortInUse {
                name: "Stackyard".into(),
                port: public,
            })?;
        let proxy = Arc::new(Proxy {
            public,
            target,
            open: AtomicUsize::new(0),
            last_used: Mutex::new(Instant::now()),
            closed: AtomicBool::new(false),
            waking: Mutex::new(()),
            accept: Mutex::new(None),
        });
        let wake: Arc<Wake> = Arc::new(wake);
        let accepting = Arc::clone(&proxy);
        let handle = std::thread::Builder::new()
            .name(format!("stackyard-wake-{public}"))
            .spawn(move || {
                for stream in listener.incoming() {
                    if accepting.closed.load(Ordering::SeqCst) {
                        break;
                    }
                    let Ok(stream) = stream else { continue };
                    let proxy = Arc::clone(&accepting);
                    let wake = Arc::clone(&wake);
                    let _ = std::thread::Builder::new()
                        .name("stackyard-wake-conn".into())
                        .spawn(move || proxy.serve(stream, &wake));
                }
            })
            .map_err(|source| Error::Io {
                path: "wake thread".into(),
                source,
            })?;
        *proxy.accept.lock().unwrap_or_else(|e| e.into_inner()) = Some(handle);
        Ok(proxy)
    }

    /// Connections open right now.
    pub fn open(&self) -> usize {
        self.open.load(Ordering::SeqCst)
    }

    /// How long since the last connection closed (or the proxy started).
    pub fn idle_for(&self) -> Duration {
        self.last_used
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .elapsed()
    }

    /// Counts as used now, e.g. when the process starts.
    pub fn touch(&self) {
        *self.last_used.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
    }

    /// Stops listening and waits until the public port is let go, so the
    /// process (or a new proxy) can take it.
    pub fn close(&self) {
        if self.closed.swap(true, Ordering::SeqCst) {
            return;
        }
        // Wakes the blocked accept so the thread sees `closed` and ends.
        let _ = TcpStream::connect_timeout(
            &SocketAddr::from((Ipv4Addr::LOCALHOST, self.public)),
            Duration::from_secs(1),
        );
        if let Some(handle) = self.accept.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = handle.join();
        }
    }

    fn serve(&self, client: TcpStream, wake: &Wake) {
        if self.closed.load(Ordering::SeqCst) {
            return;
        }
        self.open.fetch_add(1, Ordering::SeqCst);
        let woke = {
            let _one_at_a_time = self.waking.lock().unwrap_or_else(|e| e.into_inner());
            wake()
        };
        if woke {
            if let Some(server) = connect(self.target, WAKE_TIMEOUT) {
                let _ = pipe(client, server);
            }
        }
        self.touch();
        self.open.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Connects to the process, waiting while it starts.
fn connect(port: u16, timeout: Duration) -> Option<TcpStream> {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let deadline = Instant::now() + timeout;
    loop {
        if let Ok(stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(500)) {
            return Some(stream);
        }
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Copies both ways until either side closes.
fn pipe(client: TcpStream, server: TcpStream) -> io::Result<()> {
    let _ = client.set_nodelay(true);
    let _ = server.set_nodelay(true);
    let (mut client_read, mut server_write) = (client.try_clone()?, server.try_clone()?);
    let upload = std::thread::Builder::new()
        .name("stackyard-wake-up".into())
        .spawn(move || {
            let _ = copy(&mut client_read, &mut server_write);
            let _ = server_write.shutdown(Shutdown::Write);
        })?;
    let (mut server_read, mut client_write) = (server, client);
    let _ = copy(&mut server_read, &mut client_write);
    let _ = client_write.shutdown(Shutdown::Both);
    let _ = server_read.shutdown(Shutdown::Both);
    let _ = upload.join();
    Ok(())
}

fn copy(from: &mut TcpStream, to: &mut TcpStream) -> io::Result<()> {
    let mut buf = [0u8; 32 * 1024];
    loop {
        let n = from.read(&mut buf)?;
        if n == 0 {
            return Ok(());
        }
        to.write_all(&buf[..n])?;
    }
}

/// A free port on `127.0.0.1` for a process's private side.
pub fn private_port() -> Option<u16> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).ok()?;
    listener.local_addr().ok().map(|a| a.port())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn echo_server() -> (u16, JoinHandle<()>) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 64];
                if let Ok(n) = stream.read(&mut buf) {
                    let _ = stream.write_all(&buf[..n]);
                }
            }
        });
        (port, handle)
    }

    #[test]
    fn passes_connections_through_and_wakes_first() {
        let (target, server) = echo_server();
        let public = private_port().unwrap();
        let woke = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&woke);
        let proxy = Proxy::start(
            public,
            target,
            Box::new(move || {
                counter.fetch_add(1, Ordering::SeqCst);
                true
            }),
        )
        .unwrap();
        let mut client = TcpStream::connect((Ipv4Addr::LOCALHOST, public)).unwrap();
        client.write_all(b"hello").unwrap();
        let mut got = [0u8; 5];
        client.read_exact(&mut got).unwrap();
        assert_eq!(&got, b"hello");
        drop(client);
        server.join().unwrap();
        assert_eq!(woke.load(Ordering::SeqCst), 1);
        let deadline = Instant::now() + Duration::from_secs(5);
        while proxy.open() > 0 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(proxy.open(), 0);
        proxy.close();
        assert!(TcpListener::bind((Ipv4Addr::LOCALHOST, public)).is_ok());
    }

    #[test]
    fn a_failed_wake_closes_the_connection() {
        let public = private_port().unwrap();
        let proxy = Proxy::start(public, 1, Box::new(|| false)).unwrap();
        let mut client = TcpStream::connect((Ipv4Addr::LOCALHOST, public)).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut buf = [0u8; 4];
        assert_eq!(client.read(&mut buf).unwrap_or(0), 0);
        proxy.close();
    }
}
