//! Per-connection reader/writer threads.

use std::io;
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use crate::frame::{Frame, RpcError, read_frame_body, read_frame_len, write_frame};
use crate::peer::PeerCred;
use crate::router::CallCtx;
use crate::server::{ConnEntry, OUTBOUND_QUEUE, Shared};

/// Once a frame header has arrived, its body must follow within this time.
const BODY_READ_TIMEOUT: Duration = Duration::from_secs(10);
/// A peer that stops reading for this long is disconnected.
const WRITE_TIMEOUT: Duration = Duration::from_secs(30);
/// Bounds on `rpc.subscribe`.
const MAX_PATTERNS_PER_CONN: usize = 64;
const MAX_PATTERN_LEN: usize = 512;

/// Built-in method: `{pattern}` → forward matching events to this connection.
pub(crate) const METHOD_SUBSCRIBE: &str = "rpc.subscribe";
/// Built-in method: `{pattern}` → stop forwarding that pattern.
pub(crate) const METHOD_UNSUBSCRIBE: &str = "rpc.unsubscribe";

/// Registers the connection and starts its reader and writer threads.
pub(crate) fn spawn(
    stream: UnixStream,
    cred: PeerCred,
    conn_id: u64,
    shared: &Arc<Shared>,
) -> io::Result<()> {
    // BSD-derived kernels let accepted sockets inherit O_NONBLOCK from the listener.
    stream.set_nonblocking(false)?;
    stream.set_write_timeout(Some(WRITE_TIMEOUT))?;
    let writer = stream.try_clone()?;
    let control = stream.try_clone()?;
    let (tx, rx) = crossbeam_channel::bounded::<Frame>(OUTBOUND_QUEUE);

    shared.conns.lock().insert(
        conn_id,
        ConnEntry {
            tx: tx.clone(),
            patterns: Vec::new(),
            stream: control,
        },
    );

    let started = std::thread::Builder::new()
        .name(format!("zt-rpc-w{conn_id}"))
        .spawn(move || writer_loop(writer, rx))
        .and_then(|_| {
            let shared = Arc::clone(shared);
            let ctx = CallCtx {
                peer_uid: cred.uid,
                peer_pid: cred.pid,
                conn_id,
            };
            std::thread::Builder::new()
                .name(format!("zt-rpc-r{conn_id}"))
                .spawn(move || reader_loop(stream, tx, ctx, shared))
        });
    if let Err(e) = started {
        if let Some(entry) = shared.conns.lock().remove(&conn_id) {
            let _ = entry.stream.shutdown(Shutdown::Both);
        }
        return Err(e);
    }
    tracing::debug!(conn_id, peer_uid = cred.uid, peer_pid = ?cred.pid, "rpc connection accepted");
    Ok(())
}

fn reader_loop(
    mut stream: UnixStream,
    tx: crossbeam_channel::Sender<Frame>,
    ctx: CallCtx,
    shared: Arc<Shared>,
) {
    let conn_id = ctx.conn_id;
    loop {
        // Idle connections (e.g. event subscribers) may wait indefinitely for a header...
        if stream.set_read_timeout(None).is_err() {
            break;
        }
        let len = match read_frame_len(&mut stream) {
            Ok(len) => len,
            Err(e) => {
                log_read_end(conn_id, &e);
                break;
            }
        };
        // ...but a started frame must complete promptly (slow-loris guard).
        if stream.set_read_timeout(Some(BODY_READ_TIMEOUT)).is_err() {
            break;
        }
        let frame = match read_frame_body(&mut stream, len) {
            Ok(f) => f,
            Err(e) => {
                log_read_end(conn_id, &e);
                break;
            }
        };
        match frame {
            Frame::Req { id, method, params } => {
                let resp = match handle_request(&method, params, &ctx, &shared) {
                    Ok(v) => Frame::Resp {
                        id,
                        result: Some(v),
                        error: None,
                    },
                    Err(e) => Frame::Resp {
                        id,
                        result: None,
                        error: Some(e),
                    },
                };
                if tx.send(resp).is_err() {
                    break;
                }
            }
            Frame::Resp { .. } | Frame::Event { .. } => {
                tracing::debug!(conn_id, "ignoring non-request frame from client");
            }
        }
    }
    if let Some(entry) = shared.conns.lock().remove(&conn_id) {
        let _ = entry.stream.shutdown(Shutdown::Both);
    }
    tracing::debug!(conn_id, "rpc connection closed");
}

fn log_read_end(conn_id: u64, e: &io::Error) {
    match e.kind() {
        io::ErrorKind::UnexpectedEof | io::ErrorKind::ConnectionReset | io::ErrorKind::NotConnected => {
            tracing::debug!(conn_id, "rpc peer disconnected");
        }
        _ => tracing::warn!(conn_id, error = %e, "closing rpc connection after bad frame"),
    }
}

fn handle_request(method: &str, params: Value, ctx: &CallCtx, shared: &Shared) -> Result<Value, RpcError> {
    match method {
        METHOD_SUBSCRIBE => subscribe(params, ctx.conn_id, shared, true),
        METHOD_UNSUBSCRIBE => subscribe(params, ctx.conn_id, shared, false),
        _ => {
            let router = &shared.router;
            catch_unwind(AssertUnwindSafe(|| router.dispatch(method, params, ctx))).unwrap_or_else(|_| {
                tracing::error!(method, conn_id = ctx.conn_id, "rpc handler panicked");
                Err(RpcError::internal("handler panicked"))
            })
        }
    }
}

fn subscribe(params: Value, conn_id: u64, shared: &Shared, add: bool) -> Result<Value, RpcError> {
    let pattern = params
        .get("pattern")
        .and_then(Value::as_str)
        .ok_or_else(|| RpcError::invalid_params("expected {\"pattern\": string}"))?;
    if pattern.is_empty() || pattern.len() > MAX_PATTERN_LEN {
        return Err(RpcError::invalid_params("pattern must be 1..=512 bytes"));
    }
    let mut conns = shared.conns.lock();
    let entry = conns
        .get_mut(&conn_id)
        .ok_or_else(|| RpcError::internal("connection is closing"))?;
    if add {
        if !entry.patterns.iter().any(|p| p == pattern) {
            if entry.patterns.len() >= MAX_PATTERNS_PER_CONN {
                return Err(RpcError::invalid_params(
                    "too many subscriptions on this connection",
                ));
            }
            entry.patterns.push(pattern.to_owned());
        }
        Ok(json!({ "subscribed": pattern }))
    } else {
        entry.patterns.retain(|p| p != pattern);
        Ok(json!({ "unsubscribed": pattern }))
    }
}

fn writer_loop(mut stream: UnixStream, rx: crossbeam_channel::Receiver<Frame>) {
    for frame in rx {
        match write_frame(&mut stream, &frame) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::InvalidInput => {
                // Unserializable/oversize payload: turn responses into errors, drop events.
                if let Frame::Resp { id, .. } = frame {
                    let fallback = Frame::Resp {
                        id,
                        result: None,
                        error: Some(RpcError::internal("response exceeds MAX_FRAME_BYTES")),
                    };
                    if write_frame(&mut stream, &fallback).is_err() {
                        break;
                    }
                } else {
                    tracing::warn!(error = %e, "dropping oversize event frame");
                }
            }
            Err(e) => {
                tracing::debug!(error = %e, "rpc write failed; closing connection");
                break;
            }
        }
    }
    let _ = stream.shutdown(Shutdown::Both);
}
