//! Wire format: 4-byte big-endian length + UTF-8 JSON [`Frame`].

use std::fmt;
use std::io::{self, Read, Write};

use serde::{Deserialize, Serialize};

/// Largest accepted frame body in bytes (8 MiB). Larger declared lengths are
/// rejected before allocating.
pub const MAX_FRAME_BYTES: usize = 8 * 1024 * 1024;

/// One message on the wire.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Frame {
    /// Client → server call.
    Req {
        id: u64,
        method: String,
        params: serde_json::Value,
    },
    /// Server → client reply to the `Req` with the same `id`.
    Resp {
        id: u64,
        result: Option<serde_json::Value>,
        error: Option<RpcError>,
    },
    /// Server → client push for a subscribed topic.
    Event { topic: String, data: serde_json::Value },
}

/// JSON-RPC style error object.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RpcError {
    pub code: i32,
    pub message: String,
}

impl RpcError {
    /// Malformed request.
    pub const INVALID_REQUEST: i32 = -32600;
    /// No handler for the method.
    pub const METHOD_NOT_FOUND: i32 = -32601;
    /// Bad parameters.
    pub const INVALID_PARAMS: i32 = -32602;
    /// Handler failed unexpectedly.
    pub const INTERNAL: i32 = -32603;

    /// Builds an error with an arbitrary code.
    pub fn new(code: i32, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    /// `-32601` for `method`.
    pub fn method_not_found(method: &str) -> Self {
        Self::new(Self::METHOD_NOT_FOUND, format!("method not found: {method}"))
    }

    /// `-32602` with a message.
    pub fn invalid_params(message: impl Into<String>) -> Self {
        Self::new(Self::INVALID_PARAMS, message)
    }

    /// `-32603` with a message.
    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(Self::INTERNAL, message)
    }
}

impl fmt::Display for RpcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "rpc error {}: {}", self.code, self.message)
    }
}

impl std::error::Error for RpcError {}

/// Serializes `f` and writes it as one length-prefixed frame.
///
/// Fails with `InvalidInput` (writing nothing) if the body would exceed
/// [`MAX_FRAME_BYTES`].
pub fn write_frame<W: Write>(w: &mut W, f: &Frame) -> io::Result<()> {
    let body = serde_json::to_vec(f).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
    if body.len() > MAX_FRAME_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("frame of {} bytes exceeds MAX_FRAME_BYTES", body.len()),
        ));
    }
    let len = u32::try_from(body.len()).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
    let mut buf = Vec::with_capacity(4 + body.len());
    buf.extend_from_slice(&len.to_be_bytes());
    buf.extend_from_slice(&body);
    w.write_all(&buf)?;
    w.flush()
}

/// Reads and validates a frame length prefix (`InvalidData` if oversize).
pub fn read_frame_len<R: Read>(r: &mut R) -> io::Result<usize> {
    let mut hdr = [0u8; 4];
    r.read_exact(&mut hdr)?;
    check_len(u32::from_be_bytes(hdr))
}

/// Reads a `len`-byte body (as returned by [`read_frame_len`]) and decodes it.
pub fn read_frame_body<R: Read>(r: &mut R, len: usize) -> io::Result<Frame> {
    if len > MAX_FRAME_BYTES {
        return Err(oversize(len));
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body)?;
    decode_body(&body)
}

/// Reads one frame. `InvalidData` on oversize length or undecodable body,
/// `UnexpectedEof` if the stream ends.
pub fn read_frame<R: Read>(r: &mut R) -> io::Result<Frame> {
    let len = read_frame_len(r)?;
    read_frame_body(r, len)
}

/// Validates a declared body length.
pub(crate) fn check_len(len: u32) -> io::Result<usize> {
    let len = len as usize;
    if len > MAX_FRAME_BYTES {
        Err(oversize(len))
    } else {
        Ok(len)
    }
}

/// Decodes a frame body.
pub(crate) fn decode_body(body: &[u8]) -> io::Result<Frame> {
    serde_json::from_slice(body).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

fn oversize(len: usize) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("declared frame length {len} exceeds MAX_FRAME_BYTES ({MAX_FRAME_BYTES})"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Cursor;

    fn roundtrip(f: Frame) {
        let mut buf = Vec::new();
        write_frame(&mut buf, &f).unwrap();
        let len = u32::from_be_bytes(buf[..4].try_into().unwrap()) as usize;
        assert_eq!(len, buf.len() - 4);
        assert_eq!(read_frame(&mut Cursor::new(buf)).unwrap(), f);
    }

    #[test]
    fn frames_roundtrip() {
        roundtrip(Frame::Req {
            id: 7,
            method: "srv.ping".into(),
            params: json!({}),
        });
        roundtrip(Frame::Resp {
            id: 7,
            result: None,
            error: Some(RpcError::method_not_found("x")),
        });
        roundtrip(Frame::Event {
            topic: "cwd:hot".into(),
            data: json!({"cwd": "/"}),
        });
    }

    #[test]
    fn wire_tag_is_snake_case() {
        let v = serde_json::to_value(Frame::Event {
            topic: "a".into(),
            data: json!(null),
        })
        .unwrap();
        assert_eq!(v["t"], "event");
    }

    #[test]
    fn oversize_rejected_without_allocating() {
        let hdr = (u32::MAX).to_be_bytes().to_vec();
        let e = read_frame(&mut Cursor::new(hdr)).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::InvalidData);
        let ok = (MAX_FRAME_BYTES as u32).to_be_bytes();
        assert_eq!(check_len(u32::from_be_bytes(ok)).unwrap(), MAX_FRAME_BYTES);
    }

    #[test]
    fn garbage_is_invalid_data() {
        let mut buf = 5u32.to_be_bytes().to_vec();
        buf.extend_from_slice(b"{{{{{");
        assert_eq!(
            read_frame(&mut Cursor::new(buf)).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[test]
    fn truncated_is_eof() {
        let mut buf = 10u32.to_be_bytes().to_vec();
        buf.extend_from_slice(b"{}");
        assert_eq!(
            read_frame(&mut Cursor::new(buf)).unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
    }

    #[test]
    fn oversize_write_refused() {
        let big = "x".repeat(MAX_FRAME_BYTES);
        let mut out = Vec::new();
        let e = write_frame(
            &mut out,
            &Frame::Event {
                topic: "t".into(),
                data: json!(big),
            },
        )
        .unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::InvalidInput);
        assert!(out.is_empty());
    }
}
