//! What both hosts do about callers that open a connection and say nothing.

use std::io::{Error, ErrorKind, Read, Result};
use std::net::TcpStream;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(crate) const WRITE_TIMEOUT: Duration = Duration::from_secs(30);
/// How long the headers may take.
pub(crate) const HEAD_TIME: Duration = Duration::from_secs(10);
pub(crate) const READ_TIMEOUT: Duration = Duration::from_secs(10);
const BODY_TIME: Duration = Duration::from_secs(60);
const MIN_BODY_BYTES_PER_SEC: u64 = 32 * 1024;

/// One of a fixed number of connections, given back when this is dropped.
pub(crate) struct Place(Arc<AtomicUsize>);

impl Place {
    pub(crate) fn claim(open: &Arc<AtomicUsize>, most: usize) -> Option<Self> {
        let place = Self(Arc::clone(open));
        (open.fetch_add(1, Ordering::SeqCst) < most).then_some(place)
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// How long a request may take in all. A large upload gets the time that a
/// slow line needs for it.
pub(crate) fn body_time(length: u64) -> Duration {
    Duration::from_secs(length.div_ceil(MIN_BODY_BYTES_PER_SEC)).max(BODY_TIME)
}

/// Read what has come, and stop waiting at the deadline.
pub(crate) fn read_before(
    stream: &mut TcpStream,
    buf: &mut [u8],
    deadline: Instant,
) -> Result<usize> {
    let late = || Error::new(ErrorKind::TimedOut, "The request took too long.");
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() {
        return Err(late());
    }
    stream.set_read_timeout(Some(left.min(READ_TIMEOUT)))?;
    let read = stream.read(buf)?;
    if Instant::now() >= deadline {
        return Err(late());
    }
    Ok(read)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn a_full_host_turns_callers_away_until_a_place_is_given_back() {
        let open = Arc::new(AtomicUsize::new(0));
        let first = Place::claim(&open, 2).unwrap();
        let _second = Place::claim(&open, 2).unwrap();
        assert!(Place::claim(&open, 2).is_none());
        drop(first);
        assert!(Place::claim(&open, 2).is_some());
    }

    #[test]
    fn a_silent_caller_is_not_waited_for_after_the_deadline() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let _silent = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (mut stream, _) = listener.accept().unwrap();
        let started = Instant::now();
        let deadline = started + Duration::from_millis(50);
        assert!(read_before(&mut stream, &mut [0; 8], deadline).is_err());
        assert!(started.elapsed() < Duration::from_secs(5));
    }
}
