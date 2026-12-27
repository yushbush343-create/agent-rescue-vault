#![cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
use rescue_relay::{HttpRelayResponse, LoopbackRelay, RelayHttpStatus, ServeOutcome};
use std::{
    io::{Read, Write},
    net::{IpAddr, Ipv4Addr, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
};

fn exchange(request: impl FnOnce(u16) -> Vec<u8>) -> (ServeOutcome, Vec<u8>, usize) {
    let relay = LoopbackRelay::bind().unwrap();
    let addr = relay.local_addr().unwrap();
    assert_eq!(addr.ip(), IpAddr::V4(Ipv4Addr::LOCALHOST));
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_in = calls.clone();
    let worker = thread::spawn(move || {
        relay
            .serve_once(|req| {
                calls_in.fetch_add(1, Ordering::Relaxed);
                assert_eq!(req.body(), b"{}");
                HttpRelayResponse::new(RelayHttpStatus::Ok, b"{\"fixture\":true}".to_vec()).unwrap()
            })
            .unwrap()
    });
    let mut client = TcpStream::connect(addr).unwrap();
    client.write_all(&request(addr.port())).unwrap();
    let mut bytes = Vec::new();
    // Some kernels reset when closing a socket with unread pipelined data.
    let _ = client.read_to_end(&mut bytes);
    let outcome = worker.join().unwrap();
    (outcome, bytes, calls.load(Ordering::Relaxed))
}

fn valid(port: u16) -> Vec<u8> {
    format!("POST /v1/relay HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}").into_bytes()
}

#[test]
fn real_loopback_one_request_and_bounded_json_response() {
    let (outcome, response, calls) = exchange(valid);
    assert_eq!(outcome, ServeOutcome::Handled);
    assert_eq!(calls, 1);
    let response = String::from_utf8(response).unwrap();
    assert!(response.starts_with("HTTP/1.1 200 OK\r\n"));
    assert!(response.contains("Connection: close\r\n"));
    assert!(response.ends_with("{\"fixture\":true}"));
}

#[test]
fn duplicate_length_transfer_encoding_wrong_host_and_absolute_targets_rejected() {
    for edit in [
        (
            "Content-Length: 2",
            "Content-Length: 2\r\ncontent-length: 2",
        ),
        (
            "Content-Length: 2",
            "Content-Length: 2\r\nTransfer-Encoding: chunked",
        ),
        ("Host: 127.0.0.1:", "Host: localhost:"),
        ("POST /v1/relay", "POST http://127.0.0.1/v1/relay"),
        ("Content-Length: 2", "Content-Length: +2"),
        ("Content-Length: 2\r\n", ""),
        ("Content-Type: application/json", "Content-Type: text/plain"),
        (
            "Content-Type: application/json",
            "Content-Type: application/json\r\ncontent-type: application/json",
        ),
        ("Host: 127.0.0.1:", "Host: 127.0.0.2:"),
        (
            "Connection: close",
            "Connection: close\r\nconnection: close",
        ),
        ("Connection: close", "Expect: 100-continue"),
        ("POST /v1/relay HTTP/1.1", "GET /v1/relay HTTP/1.1"),
        ("POST /v1/relay HTTP/1.1", "POST /v1/relay HTTP/1.0"),
        ("Content-Length: 2", "Content-Length : 2"),
        ("Content-Length: 2", "Content-Length: 2 "),
        ("Content-Length: 2", "Content-Length: 02"),
        (
            "Content-Type: application/json",
            "Content-Type: application/json\r\n Content-Length: 2",
        ),
        ("Content-Length: 2", "Content-Length: 9999999"),
        (
            "Content-Type: application/json",
            "Content-Type: application/json\r\nAuthorization: Bearer private-fixture",
        ),
    ] {
        let (outcome, response, calls) = exchange(|port| {
            String::from_utf8(valid(port))
                .unwrap()
                .replace(edit.0, edit.1)
                .into_bytes()
        });
        assert_eq!(outcome, ServeOutcome::Rejected);
        assert_eq!(calls, 0);
        assert!(!String::from_utf8_lossy(&response).contains("private-fixture"));
    }
}

#[test]
fn pipelined_request_is_never_dispatched_twice() {
    let (outcome, _, calls) = exchange(|port| {
        let mut bytes = valid(port);
        bytes.extend(valid(port));
        bytes
    });
    assert_eq!(outcome, ServeOutcome::Handled);
    assert_eq!(calls, 1);
}

#[test]
fn bounded_header_and_response_limits() {
    let (outcome, _, calls) = exchange(|port| {
        let mut bytes =
            format!("POST /v1/relay HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nX-Too-Long: ")
                .into_bytes();
        bytes.extend(vec![b'a'; rescue_relay::MAX_HEADER_BYTES]);
        bytes.extend_from_slice(b"\r\n\r\n");
        bytes
    });
    assert_eq!(outcome, ServeOutcome::Rejected);
    assert_eq!(calls, 0);
    assert!(
        HttpRelayResponse::new(
            RelayHttpStatus::Ok,
            vec![0; rescue_relay::MAX_BODY_BYTES + 1]
        )
        .is_err()
    );
    assert!(HttpRelayResponse::new(RelayHttpStatus::Ok, vec![]).is_err());
}

#[test]
fn truncated_body_never_dispatches() {
    let relay = LoopbackRelay::bind().unwrap();
    let addr = relay.local_addr().unwrap();
    let worker = thread::spawn(move || {
        relay
            .serve_once(|_| panic!("truncated request was dispatched"))
            .unwrap()
    });
    let mut client = TcpStream::connect(addr).unwrap();
    let mut bytes = valid(addr.port());
    bytes.pop();
    client.write_all(&bytes).unwrap();
    client.shutdown(std::net::Shutdown::Write).unwrap();
    assert_eq!(worker.join().unwrap(), ServeOutcome::Rejected);
}

#[test]
fn stalled_connection_hits_absolute_read_deadline_without_dispatch() {
    let relay = LoopbackRelay::bind().unwrap();
    let addr = relay.local_addr().unwrap();
    let worker = thread::spawn(move || {
        relay
            .serve_once(|_| panic!("incomplete request was dispatched"))
            .unwrap()
    });
    let mut client = TcpStream::connect(addr).unwrap();
    client
        .set_read_timeout(Some(std::time::Duration::from_secs(6)))
        .unwrap();
    client.write_all(b"POST /v1/relay HTTP/1.1\r\n").unwrap();
    let mut response = Vec::new();
    client.read_to_end(&mut response).unwrap();
    assert!(response.starts_with(b"HTTP/1.1 400 Bad Request\r\n"));
    assert_eq!(worker.join().unwrap(), ServeOutcome::Rejected);
}

#[test]
fn no_client_hits_bounded_accept_deadline() {
    let relay = LoopbackRelay::bind().unwrap();
    assert_eq!(
        relay.serve_once(|_| panic!("no client was connected")),
        Err(rescue_relay::RelayTransportError::Deadline)
    );
}
