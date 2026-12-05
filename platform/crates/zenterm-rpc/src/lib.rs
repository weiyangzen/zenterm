//! `zenterm-rpc` — zero-TCP local IPC for zenterm.
//!
//! * Transport: a Unix-domain stream socket whose file is `0600` inside a
//!   `0700` directory. Every accepted connection's peer UID is read from the
//!   kernel (`getpeereid` on macOS, `SO_PEERCRED` on Linux) and connections
//!   from any other user are closed immediately.
//! * Framing: 4-byte big-endian length followed by a UTF-8 JSON [`Frame`];
//!   declared lengths above [`MAX_FRAME_BYTES`] are rejected *before* any
//!   allocation and the connection is closed.
//! * Dispatch: a [`Router`] maps exact method names or `prefix.` registrations
//!   to [`Handler`]s. The built-in `rpc.subscribe {pattern}` forwards matching
//!   [`EventSink`] events to the calling connection.
//!
//! Everything is plain std threads, so the blocking [`RpcClient`] stays light
//! enough for small remote helper binaries.
#![forbid(unsafe_code)]

mod client;
mod conn;
mod frame;
mod peer;
mod router;
mod server;
mod sockfile;

#[cfg(test)]
mod tests;

pub use client::{ClientError, DEFAULT_CALL_TIMEOUT, RpcClient};
pub use frame::{Frame, MAX_FRAME_BYTES, RpcError, read_frame, read_frame_body, read_frame_len, write_frame};
pub use peer::{PeerCred, peer_cred};
pub use router::{CallCtx, Handler, Router};
pub use server::{EventSink, RpcServer};
