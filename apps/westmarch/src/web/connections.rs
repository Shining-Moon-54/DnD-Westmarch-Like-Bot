//! Limits for connections from the internet, so that strangers cannot use up
//! the memory of a small computer.
use axum_server::accept::Accept;
use std::{
    collections::HashMap,
    future::Future,
    io::{self, ErrorKind, IoSlice},
    net::{IpAddr, Ipv6Addr},
    pin::Pin,
    sync::{Arc, Mutex, PoisonError},
    task::{Context, Poll},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    net::TcpStream,
    time::{sleep, Instant, Sleep},
};

/// A browser needs one connection, or up to six without HTTP/2.
const MAX_PER_VISITOR: usize = 32;
const MAX_CONNECTIONS: usize = 256;
/// Connections without any traffic end after this time; browsers simply open a
/// new one. Must be longer than loading a character takes.
const MAX_SILENCE: Duration = Duration::from_secs(90);

/// The address by which a visitor is counted.
///
/// NOTE: Every home gets a whole IPv6 network, so single addresses mean
/// nothing: somebody could use a new one for each attempt.
pub fn visitor(ip: IpAddr) -> IpAddr {
    match ip.to_canonical() {
        IpAddr::V6(ip) => Ipv6Addr::from_bits(ip.to_bits() & !u128::from(u64::MAX)).into(),
        ip => ip,
    }
}

#[derive(Clone, Default)]
struct Counter(Arc<Mutex<HashMap<IpAddr, usize>>>);

impl Counter {
    /// `None` if there are already too many connections.
    fn enter(&self, ip: IpAddr) -> Option<Place> {
        let ip = visitor(ip);
        let mut open = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let own = open.get(&ip).copied().unwrap_or(0);
        if own >= MAX_PER_VISITOR || open.values().sum::<usize>() >= MAX_CONNECTIONS {
            return None;
        }
        open.insert(ip, own + 1);
        let counter = self.clone();
        Some(Place { counter, ip })
    }
}

/// One counted connection, until it is dropped.
struct Place {
    counter: Counter,
    ip: IpAddr,
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut open = self
            .counter
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(own) = open.get_mut(&self.ip) {
            *own -= 1;
            if *own == 0 {
                open.remove(&self.ip);
            }
        }
    }
}

/// Lets only a limited number of connections through to `inner`.
#[derive(Clone)]
pub struct Limited<A> {
    inner: A,
    counter: Counter,
}

impl<A> Limited<A> {
    pub fn new(inner: A) -> Self {
        let counter = Counter::default();
        Self { inner, counter }
    }
}

impl<A, S> Accept<TcpStream, S> for Limited<A>
where
    A: Accept<TcpStream, S>,
    A::Future: Send + 'static,
    A::Stream: Send,
    A::Service: Send,
{
    type Stream = Watched<A::Stream>;
    type Service = A::Service;
    type Future = Pin<Box<dyn Future<Output = io::Result<(Self::Stream, A::Service)>> + Send>>;

    fn accept(&self, stream: TcpStream, service: S) -> Self::Future {
        let place = stream.peer_addr().ok();
        let place = place.and_then(|address| self.counter.enter(address.ip()));
        let Some(place) = place else {
            return Box::pin(async { Err(ErrorKind::ConnectionRefused.into()) });
        };
        let accepted = self.inner.accept(stream, service);
        Box::pin(async move {
            let (stream, service) = accepted.await?;
            Ok((Watched::new(stream, place), service))
        })
    }
}

/// A connection that ends itself after `MAX_SILENCE`.
pub struct Watched<S> {
    stream: S,
    silence: Pin<Box<Sleep>>,
    _place: Place,
}

impl<S> Watched<S> {
    fn new(stream: S, place: Place) -> Self {
        Self {
            stream,
            silence: Box::pin(sleep(MAX_SILENCE)),
            _place: place,
        }
    }

    /// Start counting again after traffic; give up after a long silence.
    fn watch<T>(&mut self, cx: &mut Context, result: Poll<io::Result<T>>) -> Poll<io::Result<T>> {
        if result.is_ready() {
            self.silence.as_mut().reset(Instant::now() + MAX_SILENCE);
            return result;
        }
        let silence = self.silence.as_mut().poll(cx);
        silence.map(|()| Err(ErrorKind::TimedOut.into()))
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for Watched<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context,
        buffer: &mut ReadBuf,
    ) -> Poll<io::Result<()>> {
        let result = Pin::new(&mut self.stream).poll_read(cx, buffer);
        self.watch(cx, result)
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Watched<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context,
        data: &[u8],
    ) -> Poll<io::Result<usize>> {
        let result = Pin::new(&mut self.stream).poll_write(cx, data);
        self.watch(cx, result)
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        cx: &mut Context,
        data: &[IoSlice],
    ) -> Poll<io::Result<usize>> {
        let result = Pin::new(&mut self.stream).poll_write_vectored(cx, data);
        self.watch(cx, result)
    }

    fn is_write_vectored(&self) -> bool {
        self.stream.is_write_vectored()
    }

    // NOTE: Flushing has often nothing to do, so its success is no traffic.
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncReadExt;

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[test]
    fn visitors_are_counted_by_home() {
        assert_eq!(visitor(ip("::ffff:203.0.113.5")), ip("203.0.113.5"));
        assert_eq!(visitor(ip("2001:db8:1:2:3:4:5:6")), ip("2001:db8:1:2::"));
        assert_ne!(
            visitor(ip("2001:db8:1:3::1")),
            visitor(ip("2001:db8:1:2::1"))
        );
    }

    #[test]
    fn connections_are_limited_per_visitor_and_in_total() {
        let counter = Counter::default();
        let mut places: Vec<_> = (0..MAX_PER_VISITOR)
            .map(|_| counter.enter(ip("203.0.113.5")).unwrap())
            .collect();
        assert!(counter.enter(ip("203.0.113.5")).is_none());
        places.pop();
        places.push(counter.enter(ip("203.0.113.5")).unwrap());
        for number in places.len()..MAX_CONNECTIONS {
            let other = Ipv6Addr::from_bits((number as u128) << 64);
            places.push(counter.enter(other.into()).unwrap());
        }
        assert!(counter.enter(ip("203.0.113.6")).is_none());
        drop(places);
        assert!(counter.0.lock().unwrap().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn silent_connections_end() {
        let (_other, stream) = tokio::io::duplex(10);
        let place = Counter::default().enter(ip("203.0.113.5")).unwrap();
        let mut watched = Watched::new(stream, place);
        let started = Instant::now();
        let error = watched.read_u8().await.unwrap_err();
        assert_eq!(error.kind(), ErrorKind::TimedOut);
        assert!(started.elapsed() >= MAX_SILENCE);
    }
}
