//! Wire protocol between [`JobClient`](crate::JobClient) and
//! [`JobServer`](crate::JobServer).
//!
//! Every frame is `kind: u8`, `len: u32` (big-endian), then `len` payload
//! bytes. Control messages are JSON; terminal bytes travel raw so output and
//! pastes need no escaping:
//!
//! | kind | direction | payload |
//! |------|-----------|---------|
//! | 1 `Request`  | client → server | JSON [`Request`] |
//! | 2 `Response` | server → client | JSON [`Response`] |
//! | 3 `Output`   | server → client | raw PTY output |
//! | 4 `Exit`     | server → client | exit code, `i32` big-endian |
//! | 5 `Input`    | client → server | `u16` id length, job id, raw input |
//!
//! Declared lengths above [`MAX_FRAME_BYTES`] are rejected before allocating.

use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};
use zenterm_core::{Job, MetaMap};
use zenterm_pty::PtySize;

/// Largest accepted frame payload (8 MiB).
pub const MAX_FRAME_BYTES: usize = 8 * 1024 * 1024;
/// Output and replay are sent in frames of at most this many bytes.
pub(crate) const CHUNK_BYTES: usize = 64 * 1024;
/// Most bytes the connection writer coalesces into one socket write.
pub(crate) const WRITE_BATCH_BYTES: usize = 512 * 1024;
const HEADER: usize = 5;

/// Frame discriminator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Request = 1,
    Response = 2,
    Output = 3,
    Exit = 4,
    Input = 5,
}

impl Kind {
    fn from_u8(b: u8) -> io::Result<Kind> {
        Ok(match b {
            1 => Kind::Request,
            2 => Kind::Response,
            3 => Kind::Output,
            4 => Kind::Exit,
            5 => Kind::Input,
            other => return Err(invalid(format!("unknown frame kind {other}"))),
        })
    }
}

/// One decoded frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Frame {
    pub kind: Kind,
    pub payload: Vec<u8>,
}

impl Frame {
    /// A JSON control frame.
    pub fn json<T: Serialize>(kind: Kind, msg: &T) -> io::Result<Frame> {
        let payload = serde_json::to_vec(msg).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
        Ok(Frame { kind, payload })
    }

    /// A [`Response`] frame. Serializing a response cannot fail in practice;
    /// should it, the peer receives an `internal` error instead.
    pub fn response(r: &Response) -> Frame {
        Frame::json(Kind::Response, r).unwrap_or_else(|e| Frame {
            kind: Kind::Response,
            payload: format!(r#"{{"r":"error","code":"internal","message":"{}"}}"#, e.kind()).into_bytes(),
        })
    }

    /// An exit notification.
    pub fn exit(code: i32) -> Frame {
        Frame {
            kind: Kind::Exit,
            payload: code.to_be_bytes().to_vec(),
        }
    }

    /// An input frame for `job_id`.
    pub fn input(job_id: &str, data: &[u8]) -> io::Result<Frame> {
        let id_len = u16::try_from(job_id.len()).map_err(|_| invalid("job id too long".into()))?;
        let mut payload = Vec::with_capacity(2 + job_id.len() + data.len());
        payload.extend_from_slice(&id_len.to_be_bytes());
        payload.extend_from_slice(job_id.as_bytes());
        payload.extend_from_slice(data);
        Ok(Frame {
            kind: Kind::Input,
            payload,
        })
    }

    /// Decodes a JSON payload.
    pub fn decode<'a, T: Deserialize<'a>>(&'a self) -> io::Result<T> {
        serde_json::from_slice(&self.payload).map_err(|e| invalid(e.to_string()))
    }

    /// Splits an input payload into `(job_id, data)`.
    pub fn split_input(&self) -> io::Result<(&str, &[u8])> {
        let p = &self.payload;
        if p.len() < 2 {
            return Err(invalid("short input frame".into()));
        }
        let n = usize::from(u16::from_be_bytes([p[0], p[1]]));
        let id = p
            .get(2..2 + n)
            .ok_or_else(|| invalid("truncated job id".into()))?;
        let id = std::str::from_utf8(id).map_err(|_| invalid("job id is not UTF-8".into()))?;
        Ok((id, &p[2 + n..]))
    }

    /// Decodes an exit payload.
    pub fn exit_code(&self) -> io::Result<i32> {
        let b: [u8; 4] = self
            .payload
            .as_slice()
            .try_into()
            .map_err(|_| invalid("bad exit frame".into()))?;
        Ok(i32::from_be_bytes(b))
    }

    /// Serializes the frame (header + payload) into one buffer.
    pub fn encode(&self) -> io::Result<Vec<u8>> {
        let mut buf = Vec::new();
        self.encode_into(&mut buf)?;
        Ok(buf)
    }

    /// Appends the encoded frame (header + payload) to `out`.
    pub fn encode_into(&self, out: &mut Vec<u8>) -> io::Result<()> {
        if self.payload.len() > MAX_FRAME_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "frame exceeds MAX_FRAME_BYTES",
            ));
        }
        let len =
            u32::try_from(self.payload.len()).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
        out.reserve(HEADER + self.payload.len());
        out.push(self.kind as u8);
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(&self.payload);
        Ok(())
    }

    /// Writes the frame with a single `write_all`.
    pub fn write_to<W: Write>(&self, w: &mut W) -> io::Result<()> {
        w.write_all(&self.encode()?)
    }

    /// Blocking read of one frame. `UnexpectedEof` when the peer closed.
    pub fn read_from<R: Read>(r: &mut R) -> io::Result<Frame> {
        let mut hdr = [0u8; HEADER];
        r.read_exact(&mut hdr)?;
        let kind = Kind::from_u8(hdr[0])?;
        let len = checked_len(&hdr)?;
        let mut payload = vec![0u8; len];
        r.read_exact(&mut payload)?;
        Ok(Frame { kind, payload })
    }
}

fn checked_len(hdr: &[u8]) -> io::Result<usize> {
    let len = u32::from_be_bytes([hdr[1], hdr[2], hdr[3], hdr[4]]) as usize;
    if len > MAX_FRAME_BYTES {
        return Err(invalid(format!(
            "declared frame length {len} exceeds MAX_FRAME_BYTES"
        )));
    }
    Ok(len)
}

/// Incremental frame decoder for reads with deadlines: a timeout in the middle
/// of a frame keeps the partial bytes instead of desynchronizing the stream.
///
/// Reads go through a large reusable chunk, consumed frames advance an offset
/// (compacted only now and then), and `SO_RCVTIMEO` is re-armed only when the
/// remaining time drops below the armed value, so a flood costs about one
/// `read` per chunk.
#[derive(Debug, Default)]
pub(crate) struct FrameReader {
    buf: Vec<u8>,
    start: usize,
    chunk: Vec<u8>,
    armed: Option<Duration>,
}

/// Size of one socket read.
const READ_CHUNK: usize = 256 * 1024;
/// Consumed prefix kept before compacting the buffer.
const COMPACT_AT: usize = 1024 * 1024;

impl FrameReader {
    /// Returns the next frame, or `Ok(None)` if `deadline` passes first.
    /// `UnexpectedEof` once the peer has closed the connection.
    pub fn next(&mut self, stream: &mut UnixStream, deadline: Instant) -> io::Result<Option<Frame>> {
        if self.chunk.is_empty() {
            self.chunk = vec![0u8; READ_CHUNK];
        }
        loop {
            if let Some(f) = self.parse()? {
                return Ok(Some(f));
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(None);
            }
            // Re-arm only when the armed timeout would outlast the deadline: an
            // early timeout just loops back to the deadline check above.
            if self.armed.is_none_or(|t| t > left) {
                let t = (left - left / 8).max(Duration::from_millis(1));
                // macOS rejects SO_RCVTIMEO with EINVAL once the peer has closed
                // the socket; that is a hang-up, not a caller error.
                match stream.set_read_timeout(Some(t)) {
                    Ok(()) => self.armed = Some(t),
                    Err(e) if e.kind() == io::ErrorKind::InvalidInput => return Err(closed()),
                    Err(e) => return Err(e),
                }
            }
            match stream.read(&mut self.chunk) {
                Ok(0) => return Err(closed()),
                Ok(n) => self.buf.extend_from_slice(&self.chunk[..n]),
                Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {}
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
    }

    fn parse(&mut self) -> io::Result<Option<Frame>> {
        let data = &self.buf[self.start..];
        if data.len() < HEADER {
            return Ok(None);
        }
        let kind = Kind::from_u8(data[0])?;
        let len = checked_len(&data[..HEADER])?;
        if data.len() < HEADER + len {
            return Ok(None);
        }
        let payload = data[HEADER..HEADER + len].to_vec();
        self.start += HEADER + len;
        if self.start == self.buf.len() {
            self.buf.clear();
            self.start = 0;
        } else if self.start >= COMPACT_AT {
            self.buf.drain(..self.start);
            self.start = 0;
        }
        Ok(Some(Frame { kind, payload }))
    }
}

fn closed() -> io::Error {
    io::Error::new(io::ErrorKind::UnexpectedEof, "job server closed the connection")
}

fn invalid(msg: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}

/// Terminal size on the wire.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct WireSize {
    pub rows: u16,
    pub cols: u16,
    #[serde(default)]
    pub pixel_width: u16,
    #[serde(default)]
    pub pixel_height: u16,
}

impl From<PtySize> for WireSize {
    fn from(s: PtySize) -> Self {
        Self {
            rows: s.rows,
            cols: s.cols,
            pixel_width: s.pixel_width,
            pixel_height: s.pixel_height,
        }
    }
}

impl From<WireSize> for PtySize {
    fn from(s: WireSize) -> Self {
        Self {
            rows: s.rows,
            cols: s.cols,
            pixel_width: s.pixel_width,
            pixel_height: s.pixel_height,
        }
    }
}

/// Parameters of a new job, as sent on the wire.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct SpawnWire {
    pub cmd: Vec<String>,
    pub cwd: String,
    /// Names removed before `env` is applied; absent from older clients.
    #[serde(default)]
    pub env_remove: Vec<String>,
    #[serde(default)]
    pub env: Vec<(String, String)>,
    pub size: WireSize,
    #[serde(default)]
    pub block_id: Option<String>,
    #[serde(default)]
    pub meta: MetaMap,
}

/// Client → server control message.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub(crate) enum Request {
    Ping,
    Spawn(SpawnWire),
    List,
    Get {
        job_id: String,
    },
    Attach {
        job_id: String,
    },
    Resize {
        job_id: String,
        size: WireSize,
    },
    Kill {
        job_id: String,
    },
    Remove {
        job_id: String,
    },
    /// Process facts of a live job (foreground process, cwd).
    Proc {
        job_id: String,
    },
}

/// Machine-readable failure class of a server-side error.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// No job with that id.
    NotFound,
    /// The job is still running (e.g. `remove` before exit).
    StillRunning,
    /// Malformed or unsupported request.
    InvalidRequest,
    /// The process could not be started.
    Spawn,
    /// The job store failed.
    Store,
    /// An I/O operation on the job failed.
    Io,
    /// Unexpected server failure.
    Internal,
}

/// Server → client reply to one [`Request`] (or input frame).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "r", rename_all = "snake_case")]
pub(crate) enum Response {
    Ok,
    Pong { pid: u32, version: String },
    Job { job: Box<Job> },
    Jobs { jobs: Vec<Job> },
    Attached { job: Box<Job>, replay_len: u64 },
    Proc { info: ProcInfo },
    Error { code: ErrorCode, message: String },
}

/// What the holder knows about a live job's processes (see
/// [`JobClient::proc_info`](crate::JobClient::proc_info)).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcInfo {
    /// Process id of the job's session leader (the shell).
    pub pid: u32,
    /// Process-group id of the terminal's foreground job.
    #[serde(default)]
    pub foreground_pid: Option<u32>,
    /// Command name of the foreground job (`"vim"`, `"claude"`, `"zsh"`).
    #[serde(default)]
    pub foreground: Option<String>,
    /// Working directory of the foreground job, else of the session leader.
    #[serde(default)]
    pub cwd: Option<String>,
}

impl Response {
    /// An error reply.
    pub fn error(code: ErrorCode, message: impl Into<String>) -> Self {
        Response::Error {
            code,
            message: message.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_roundtrip_through_encode_and_read() {
        let frames = [
            Frame::json(
                Kind::Request,
                &Request::Kill {
                    job_id: "job-1".into(),
                },
            )
            .unwrap(),
            Frame::response(&Response::Ok),
            Frame {
                kind: Kind::Output,
                payload: vec![0, 1, 0xff, b'\n'],
            },
            Frame::exit(-9),
            Frame::input("job-1", b"ls\r").unwrap(),
        ];
        let mut buf = Vec::new();
        for f in &frames {
            f.write_to(&mut buf).unwrap();
        }
        let mut cur = std::io::Cursor::new(buf);
        for f in &frames {
            assert_eq!(&Frame::read_from(&mut cur).unwrap(), f);
        }
        assert_eq!(
            Frame::read_from(&mut cur).unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
    }

    #[test]
    fn input_and_exit_payloads_decode() {
        let f = Frame::input("job-ä", b"\x03data").unwrap();
        assert_eq!(f.split_input().unwrap(), ("job-ä", &b"\x03data"[..]));
        assert_eq!(Frame::exit(137).exit_code().unwrap(), 137);
        let bad = Frame {
            kind: Kind::Input,
            payload: vec![0, 9, b'x'],
        };
        assert!(bad.split_input().is_err());
        let bad = Frame {
            kind: Kind::Exit,
            payload: vec![1],
        };
        assert!(bad.exit_code().is_err());
    }

    #[test]
    fn oversize_and_unknown_frames_are_rejected() {
        let mut hdr = vec![3u8];
        hdr.extend_from_slice(&u32::MAX.to_be_bytes());
        let e = Frame::read_from(&mut std::io::Cursor::new(hdr)).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::InvalidData);
        let e = Frame::read_from(&mut std::io::Cursor::new(vec![9u8, 0, 0, 0, 0])).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn requests_use_tagged_json() {
        let v = serde_json::to_value(Request::Attach { job_id: "j".into() }).unwrap();
        assert_eq!(v, serde_json::json!({"op": "attach", "job_id": "j"}));
        let v = serde_json::to_value(Response::error(ErrorCode::NotFound, "x")).unwrap();
        assert_eq!(v["r"], "error");
        assert_eq!(v["code"], "not_found");
    }

    #[test]
    fn frame_reader_survives_split_frames_and_timeouts() {
        let (mut a, mut b) = UnixStream::pair().unwrap();
        let bytes = Frame {
            kind: Kind::Output,
            payload: b"hello".to_vec(),
        }
        .encode()
        .unwrap();
        a.write_all(&bytes[..3]).unwrap();
        let mut r = FrameReader::default();
        let soon = Instant::now() + Duration::from_millis(50);
        assert!(
            r.next(&mut b, soon).unwrap().is_none(),
            "partial frame must time out"
        );
        a.write_all(&bytes[3..]).unwrap();
        let f = r
            .next(&mut b, Instant::now() + Duration::from_secs(5))
            .unwrap()
            .unwrap();
        assert_eq!(f.payload, b"hello");
        drop(a);
        let e = r
            .next(&mut b, Instant::now() + Duration::from_secs(5))
            .unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::UnexpectedEof);
    }
}
