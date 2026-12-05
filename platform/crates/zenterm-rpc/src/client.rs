//! Blocking RPC client.

use std::collections::VecDeque;
use std::io::{self, Read};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::frame::{Frame, RpcError, check_len, decode_body, write_frame};

/// Timeout used by [`RpcClient::call`].
pub const DEFAULT_CALL_TIMEOUT: Duration = Duration::from_secs(60);
/// Events buffered while waiting for responses; the oldest are dropped beyond this.
const MAX_BUFFERED_EVENTS: usize = 4096;
const READ_CHUNK: usize = 64 * 1024;

/// Client-side failure.
#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    /// Transport error.
    #[error("rpc i/o error: {0}")]
    Io(#[from] io::Error),
    /// The server answered with an error object.
    #[error(transparent)]
    Rpc(#[from] RpcError),
    /// No response within the deadline.
    #[error("rpc call timed out")]
    Timeout,
    /// The server closed the connection.
    #[error("rpc connection closed")]
    Closed,
    /// The server sent something that is not a valid frame.
    #[error("rpc protocol error: {0}")]
    Protocol(String),
}

/// A blocking connection to an [`RpcServer`](crate::RpcServer).
///
/// Incoming bytes are buffered across calls, so a timed-out read never
/// desynchronizes the frame stream; a late response to a timed-out call is
/// simply discarded.
#[derive(Debug)]
pub struct RpcClient {
    stream: UnixStream,
    rbuf: Vec<u8>,
    next_id: u64,
    events: VecDeque<(String, Value)>,
    broken: bool,
}

impl RpcClient {
    /// Connects to the server socket at `path`.
    pub fn connect(path: &Path) -> io::Result<RpcClient> {
        let stream = UnixStream::connect(path)?;
        Ok(RpcClient {
            stream,
            rbuf: Vec::new(),
            next_id: 1,
            events: VecDeque::new(),
            broken: false,
        })
    }

    /// Calls `method` with [`DEFAULT_CALL_TIMEOUT`].
    pub fn call(&mut self, method: &str, params: Value) -> Result<Value, ClientError> {
        self.call_timeout(method, params, DEFAULT_CALL_TIMEOUT)
    }

    /// Calls `method`, waiting at most `timeout` for the response. Events that
    /// arrive meanwhile are kept for [`RpcClient::next_event`].
    pub fn call_timeout(
        &mut self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, ClientError> {
        if self.broken {
            return Err(ClientError::Closed);
        }
        let deadline = deadline_after(timeout);
        let id = self.next_id;
        self.next_id += 1;
        let req = Frame::Req {
            id,
            method: method.to_owned(),
            params,
        };
        self.stream
            .set_write_timeout(Some(timeout.max(Duration::from_millis(1))))?;
        if let Err(e) = write_frame(&mut self.stream, &req) {
            if e.kind() != io::ErrorKind::InvalidInput {
                self.broken = true;
            }
            return Err(e.into());
        }
        loop {
            match self.read_next(deadline)? {
                None => return Err(ClientError::Timeout),
                Some(Frame::Resp {
                    id: rid,
                    result,
                    error,
                }) if rid == id => {
                    return match error {
                        Some(e) => Err(ClientError::Rpc(e)),
                        None => Ok(result.unwrap_or(Value::Null)),
                    };
                }
                Some(Frame::Event { topic, data }) => self.buffer_event(topic, data),
                Some(_) => {}
            }
        }
    }

    /// Waits up to `timeout` for the next pushed event (see `rpc.subscribe`).
    pub fn next_event(&mut self, timeout: Duration) -> Result<Option<(String, Value)>, ClientError> {
        if let Some(ev) = self.events.pop_front() {
            return Ok(Some(ev));
        }
        if self.broken {
            return Err(ClientError::Closed);
        }
        let deadline = deadline_after(timeout);
        loop {
            match self.read_next(deadline)? {
                None => return Ok(None),
                Some(Frame::Event { topic, data }) => return Ok(Some((topic, data))),
                Some(_) => {}
            }
        }
    }

    fn buffer_event(&mut self, topic: String, data: Value) {
        if self.events.len() >= MAX_BUFFERED_EVENTS {
            self.events.pop_front();
        }
        self.events.push_back((topic, data));
    }

    /// Next complete frame, or `None` once `deadline` passes.
    fn read_next(&mut self, deadline: Instant) -> Result<Option<Frame>, ClientError> {
        let mut chunk = vec![0u8; READ_CHUNK];
        loop {
            if let Some(f) = self.try_parse()? {
                return Ok(Some(f));
            }
            let now = Instant::now();
            if now >= deadline {
                return Ok(None);
            }
            self.stream.set_read_timeout(Some(deadline - now))?;
            match self.stream.read(&mut chunk) {
                Ok(0) => {
                    self.broken = true;
                    return Err(ClientError::Closed);
                }
                Ok(n) => self.rbuf.extend_from_slice(&chunk[..n]),
                Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {}
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => {
                    self.broken = true;
                    return Err(e.into());
                }
            }
        }
    }

    fn try_parse(&mut self) -> Result<Option<Frame>, ClientError> {
        let Some(hdr) = self.rbuf.first_chunk::<4>() else {
            return Ok(None);
        };
        let len = check_len(u32::from_be_bytes(*hdr)).map_err(|e| self.protocol(e))?;
        if self.rbuf.len() < 4 + len {
            self.rbuf.reserve(4 + len - self.rbuf.len());
            return Ok(None);
        }
        let frame = decode_body(&self.rbuf[4..4 + len]).map_err(|e| self.protocol(e))?;
        self.rbuf.drain(..4 + len);
        Ok(Some(frame))
    }

    fn protocol(&mut self, e: io::Error) -> ClientError {
        self.broken = true;
        ClientError::Protocol(e.to_string())
    }
}

fn deadline_after(timeout: Duration) -> Instant {
    let now = Instant::now();
    // Saturate absurd timeouts (e.g. Duration::MAX) instead of panicking.
    now.checked_add(timeout)
        .unwrap_or_else(|| now + Duration::from_secs(60 * 60 * 24 * 365))
}
