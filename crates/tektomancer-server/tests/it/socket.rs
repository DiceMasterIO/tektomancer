//! The accept loop and the health probe, over loopback sockets.

use crate::http::runtime;
use axum::http::StatusCode;
use axum::routing::get;
use axum::Router;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;
use tektomancer_server::probe::{probe, ProbeError};
use tektomancer_server::serve::{serve, ServeLimits};
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

const SOON: Duration = Duration::from_secs(10);

type Stop = oneshot::Sender<()>;
type Serving = JoinHandle<std::io::Result<()>>;

/// Serves `status` at `/v1/health` until the sender speaks.
fn start(status: StatusCode, stall_ms: u64, clients: usize) -> (SocketAddr, Stop, Serving) {
    let listener = runtime().block_on(TcpListener::bind("127.0.0.1:0"));
    let listener = listener.unwrap();
    let address = listener.local_addr().unwrap();
    let app = Router::new().route("/v1/health", get(move || async move { (status, "ok") }));
    let limits = ServeLimits {
        header_read_timeout: Duration::from_millis(stall_ms),
        max_connections: clients,
    };
    let (stop, stopped) = oneshot::channel();
    let shutdown = async { drop(stopped.await) };
    let serving = runtime().spawn(serve(listener, app, limits, shutdown));
    (address, stop, serving)
}

/// Sends `request` and reads until the server closes or `wait` is over.
fn talk(address: SocketAddr, request: &str, wait: Duration) -> std::io::Result<String> {
    let mut stream = TcpStream::connect(address)?;
    stream.set_read_timeout(Some(wait))?;
    stream.write_all(request.as_bytes())?;
    let mut reply = String::new();
    stream.read_to_string(&mut reply)?;
    Ok(reply)
}

const WHOLE: &str = "GET /v1/health HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n";

/// Slow-loris: a request head that never ends.
#[test]
fn a_client_that_stalls_is_disconnected() {
    let (address, _stop, _) = start(StatusCode::OK, 300, 4);
    let reply = talk(address, "GET /v1/health HTTP/1.1\r\nHost: x\r\n", SOON).unwrap();
    assert!(!reply.contains("200 OK"), "{reply}");
}

#[test]
fn clients_past_the_cap_wait_for_a_place() {
    let (address, _stop, _) = start(StatusCode::OK, 60_000, 1);
    let hog = TcpStream::connect(address).unwrap();
    let refused = talk(address, WHOLE, Duration::from_millis(300));
    assert!(refused.is_err(), "served past the cap");
    drop(hog);
    let reply = talk(address, WHOLE, SOON).unwrap();
    let whole = reply.starts_with("HTTP/1.1 200 OK") && reply.ends_with("ok");
    assert!(whole, "{reply}");
}

#[test]
fn a_shutdown_signal_ends_serving() {
    let (address, stop, serving) = start(StatusCode::OK, 60_000, 1);
    talk(address, WHOLE, SOON).unwrap();
    assert!(!serving.is_finished());
    stop.send(()).unwrap();
    let ended = runtime().block_on(async { tokio::time::timeout(SOON, serving).await });
    assert!(ended.unwrap().unwrap().is_ok());
}

/// `tektomancer-server --probe`, the container's health check.
#[test]
fn the_probe_wants_a_200() {
    let (healthy, _stop, _) = start(StatusCode::OK, 60_000, 4);
    assert!(probe(healthy, SOON).is_ok());
    let (sick, _stop, _) = start(StatusCode::SERVICE_UNAVAILABLE, 60_000, 4);
    let refused = probe(sick, SOON).unwrap_err().to_string();
    assert!(refused.contains("503 Service Unavailable"), "{refused}");
    let nobody = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let gone = nobody.local_addr().unwrap();
    drop(nobody);
    assert!(matches!(probe(gone, SOON), Err(ProbeError::Io { .. })));
    // A server that accepts and says nothing.
    let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = silent.local_addr().unwrap();
    let closing = std::thread::spawn(move || drop(silent.accept()));
    assert!(probe(address, SOON).is_err());
    closing.join().unwrap();
}
