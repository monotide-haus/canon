use std::io::Result as IoResult;
use std::io::{Error, ErrorKind, Read, Write};
use std::net::{Shutdown, SocketAddr};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::connection::Connection;
#[cfg(any(feature = "ssl-openssl", feature = "ssl-rustls"))]
use crate::ssl::SslStream;

/// The longest one read or write of a connection waits.
pub(crate) const IDLE: Duration = Duration::from_secs(30);
/// The longest a request's head takes to arrive.
const HEAD_WAIT: Duration = Duration::from_secs(10);
/// The longest a request's head and body take to arrive.
const WHOLE: Duration = Duration::from_secs(150);
/// The most that is read from one connection unless the server says otherwise ([`crate::ServerConfig::most_bytes`]): the
/// largest body it takes, its head and its framing.
pub(crate) const MOST_BYTES: u64 = 32 * 1024 * 1024;
/// The most the request line and the headers take.
pub(crate) const HEAD_BYTES: usize = 64 * 1024;
/// The most that is read and dropped before a connection closes, and for how long.
pub(crate) const LINGER_BYTES: usize = 256 * 1024;
pub(crate) const LINGER_WAIT: Duration = Duration::from_secs(1);
/// canon-server keeps at most 256 connections.
const MOST_OPEN: usize = 256;
/// Places besides those, kept for health checks.
pub(crate) const SPARE: usize = 16;

/// One of the `MOST_OPEN` places, free again when both halves of its stream are dropped.
pub(crate) struct Open(Arc<AtomicUsize>);

impl Open {
    /// A place, unless all are taken. Only the accept thread takes one.
    pub(crate) fn take(open: &Arc<AtomicUsize>) -> Option<Open> {
        if open.load(Ordering::Acquire) >= MOST_OPEN {
            return None;
        }
        open.fetch_add(1, Ordering::AcqRel);
        Some(Open(Arc::clone(open)))
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

pub(crate) enum Stream {
    Http(Connection),
    #[cfg(any(feature = "ssl-openssl", feature = "ssl-rustls"))]
    Https(SslStream),
}

impl Stream {
    /// A second handle of the same socket.
    fn try_clone(&self) -> IoResult<Stream> {
        Ok(match self {
            Stream::Http(tcp_stream) => Stream::Http(tcp_stream.try_clone()?),
            #[cfg(any(feature = "ssl-openssl", feature = "ssl-rustls"))]
            Stream::Https(ssl_stream) => Stream::Https(ssl_stream.clone()),
        })
    }
}

impl From<Connection> for Stream {
    fn from(tcp_stream: Connection) -> Self {
        Stream::Http(tcp_stream)
    }
}

impl Stream {
    fn secure(&self) -> bool {
        match self {
            Stream::Http(_) => false,
            #[cfg(any(feature = "ssl-openssl", feature = "ssl-rustls"))]
            Stream::Https(_) => true,
        }
    }

    fn peer_addr(&mut self) -> IoResult<Option<SocketAddr>> {
        match self {
            Stream::Http(tcp_stream) => tcp_stream.peer_addr(),
            #[cfg(any(feature = "ssl-openssl", feature = "ssl-rustls"))]
            Stream::Https(ssl_stream) => ssl_stream.peer_addr(),
        }
    }

    fn shutdown(&mut self, how: Shutdown) -> IoResult<()> {
        match self {
            Stream::Http(tcp_stream) => tcp_stream.shutdown(how),
            #[cfg(any(feature = "ssl-openssl", feature = "ssl-rustls"))]
            Stream::Https(ssl_stream) => ssl_stream.shutdown(how),
        }
    }
}

impl Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> IoResult<usize> {
        match self {
            Stream::Http(tcp_stream) => tcp_stream.read(buf),
            #[cfg(any(feature = "ssl-openssl", feature = "ssl-rustls"))]
            Stream::Https(ssl_stream) => ssl_stream.read(buf),
        }
    }
}

impl Write for Stream {
    fn write(&mut self, buf: &[u8]) -> IoResult<usize> {
        match self {
            Stream::Http(tcp_stream) => tcp_stream.write(buf),
            #[cfg(any(feature = "ssl-openssl", feature = "ssl-rustls"))]
            Stream::Https(ssl_stream) => ssl_stream.write(buf),
        }
    }

    fn flush(&mut self) -> IoResult<()> {
        match self {
            Stream::Http(tcp_stream) => tcp_stream.flush(),
            #[cfg(any(feature = "ssl-openssl", feature = "ssl-rustls"))]
            Stream::Https(ssl_stream) => ssl_stream.flush(),
        }
    }
}

pub struct RefinedTcpStream {
    stream: Stream,
    close_read: bool,
    close_write: bool,
    /// Reading ends here, and after this many bytes.
    until: Instant,
    left: u64,
    /// The end of the request's whole time, which `until` moves to once the head is read.
    whole: Instant,
    /// None on a place kept for health checks. Declared after `stream`, so that the socket closes first.
    place: Option<Arc<Open>>,
}

impl RefinedTcpStream {
    pub(crate) fn new<S>(
        stream: S,
        place: Option<Open>,
        most_bytes: u64,
    ) -> IoResult<(RefinedTcpStream, RefinedTcpStream)>
    where
        S: Into<Stream>,
    {
        let stream: Stream = stream.into();

        let (read, write) = (stream.try_clone()?, stream);
        let now = Instant::now();
        let (until, whole) = (now + HEAD_WAIT, now + WHOLE);
        let place = place.map(Arc::new);

        let read = RefinedTcpStream {
            stream: read,
            close_read: true,
            close_write: false,
            until,
            left: most_bytes,
            whole,
            place: place.clone(),
        };

        let write = RefinedTcpStream {
            stream: write,
            close_read: false,
            close_write: true,
            until,
            left: 0,
            whole,
            place,
        };

        Ok((read, write))
    }

    /// Returns true on a place kept for health checks.
    pub(crate) fn spare(&self) -> bool {
        self.place.is_none()
    }

    /// The head is read: reading may go on until the request's whole time is over.
    pub(crate) fn head_is_read(&mut self) {
        self.until = self.whole;
        self.one_read_waits(IDLE);
    }

    /// From now on, reading ends within `time`.
    pub(crate) fn only_for(&mut self, time: Duration) {
        self.until = self.until.min(Instant::now() + time);
    }

    fn one_read_waits(&self, time: Duration) {
        if let Stream::Http(connection) = &self.stream {
            // without it the wait stays as it was, `IDLE` at most
            let _ = connection.read_waits(time);
        }
    }

    /// Returns true if this struct wraps around a secure connection.
    #[inline]
    pub(crate) fn secure(&self) -> bool {
        self.stream.secure()
    }

    pub(crate) fn peer_addr(&mut self) -> IoResult<Option<SocketAddr>> {
        self.stream.peer_addr()
    }
}

impl Drop for RefinedTcpStream {
    fn drop(&mut self) {
        if self.close_read {
            self.stream.shutdown(Shutdown::Read).ok();
        }

        if self.close_write {
            self.stream.shutdown(Shutdown::Write).ok();
        }
    }
}

impl Read for RefinedTcpStream {
    fn read(&mut self, buf: &mut [u8]) -> IoResult<usize> {
        let time = self.until.saturating_duration_since(Instant::now());
        if time.is_zero() {
            return Err(Error::new(ErrorKind::TimedOut, "the request took too long"));
        }
        if self.left == 0 {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "the request is too large",
            ));
        }
        // the last read ends with the time too
        if time < IDLE {
            self.one_read_waits(time);
        }
        let most = buf.len().min(self.left.min(MOST_BYTES) as usize);
        let read = self.stream.read(&mut buf[..most])?;
        self.left -= read as u64;
        Ok(read)
    }
}

impl Write for RefinedTcpStream {
    fn write(&mut self, buf: &[u8]) -> IoResult<usize> {
        self.stream.write(buf)
    }

    fn flush(&mut self) -> IoResult<()> {
        self.stream.flush()
    }
}
