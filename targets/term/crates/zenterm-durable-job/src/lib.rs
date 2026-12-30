//! `zenterm-durable-job` — durable, reattachable local shell jobs.
//!
//! A job holder process ([`JobServer::run`], used by `zenterm-sh jobmanager`
//! and the `zenterm-jobd` binary) owns each job's PTY, keeps the most recent
//! output in a bounded ring (2 MiB by default) and serves clients on its own
//! Unix socket:
//!
//! * the socket is `0600` inside a `0700` directory, and every connection's
//!   peer UID is checked against ours (`getpeereid` / `SO_PEERCRED` via
//!   `zenterm-rpc`) — on both sides, so a client never talks to another
//!   user's server either;
//! * [`JobClient::attach`] returns the ring replay plus a [`JobStream`] that
//!   continues with live output, gap-free: the replay snapshot and the
//!   subscription are taken under the same lock the output pump appends under;
//! * dropping the stream detaches; the job keeps running and buffering, and a
//!   later attach replays everything still in the ring;
//! * jobs are recorded in `zenterm-store` as `Detached` (nobody attached),
//!   `Running` (at least one client attached) and `Exited { code }`.
//!
//! Everything is std threads and blocking I/O — no async runtime — so the
//! server embeds in small binaries. A client that falls more than 16 MiB
//! behind on live output is disconnected rather than buffering without bound;
//! reattaching recovers the ring.
#![forbid(unsafe_code)]

mod client;
mod error;
pub mod headless_agent;
mod job;
mod outbox;
mod ring;
mod server;
mod sockfile;
mod wire;

pub use client::{DEFAULT_TIMEOUT, JobClient, JobStream, SpawnRequest, StreamCloser, StreamEvent};
pub use error::{JobError, Result};
pub use headless_agent::{
    DEFAULT_EVENT_RING_BYTES, HeadlessAgentConfig, HeadlessAgentHandle, HeadlessAgentSnapshot,
    HeadlessAgentStatus, HeadlessEventRing, HeadlessResponseOutcome, MAX_EVENT_LINE_BYTES,
    MAX_PENDING_APPROVALS, MAX_RETAINED_RESPONSES, MAX_SUMMARY_CHARS, PendingApproval,
};
pub use ring::{DEFAULT_RING_BYTES, OutputRing};
pub use server::{
    JobServer, JobServerConfig, LOST_EXIT_CODE, RunningJobServer, ShutdownHandle, default_socket_path,
};
pub use wire::{ErrorCode, MAX_FRAME_BYTES, ProcInfo};
pub use zenterm_core::{Job, JobStatus};
pub use zenterm_pty::PtySize;
