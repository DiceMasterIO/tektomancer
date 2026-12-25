//! A std-only health probe for container healthchecks (`tektomancer-server --probe`).
//!
//! The runtime image has no curl, so the server binary can ask itself: it
//! opens a loopback connection, sends `GET /v1/health` and reports whether
//! the answer was `200`. No new dependency, no async runtime.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

/// Why a probe failed.
#[derive(Debug, thiserror::Error)]
pub enum ProbeError {
    /// The connection or the exchange failed.
    #[error("probing {addr}: {source}")]
    Io {
        /// Address probed.
        addr: SocketAddr,
        /// Underlying error.
        source: std::io::Error,
    },
    /// The server answered something other than `200`.
    #[error("probing {addr}: unhealthy status line {line:?}")]
    Status {
        /// Address probed.
        addr: SocketAddr,
        /// First response line.
        line: String,
    },
}

/// Sends `GET /v1/health` to `addr` and succeeds on a `200` status line.
///
/// # Errors
/// [`ProbeError::Io`] when the server is unreachable or silent past
/// `timeout`; [`ProbeError::Status`] on any non-200 answer.
pub fn probe(addr: SocketAddr, timeout: Duration) -> Result<(), ProbeError> {
    let io = |source| ProbeError::Io { addr, source };
    let mut stream = TcpStream::connect_timeout(&addr, timeout).map_err(io)?;
    stream.set_read_timeout(Some(timeout)).map_err(io)?;
    stream.set_write_timeout(Some(timeout)).map_err(io)?;
    stream
        .write_all(b"GET /v1/health HTTP/1.0\r\nHost: localhost\r\n\r\n")
        .map_err(io)?;
    let mut head = [0u8; 64];
    let mut len = 0;
    while len < head.len() {
        let n = stream.read(&mut head[len..]).map_err(io)?;
        if n == 0 {
            break;
        }
        len += n;
        if head[..len].contains(&b'\n') {
            break;
        }
    }
    let text = String::from_utf8_lossy(&head[..len]);
    let line = text.lines().next().unwrap_or("").trim_end().to_owned();
    let mut parts = line.split_whitespace();
    match (parts.next(), parts.next()) {
        (Some(v), Some("200")) if v.starts_with("HTTP/") => Ok(()),
        _ => Err(ProbeError::Status { addr, line }),
    }
}
