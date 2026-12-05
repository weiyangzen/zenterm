//! Test support for the files-leaf closure suite (FIL-004).
//!
//! * [`ssh`]: an in-process loopback SSH server (`russh::server`) with an SFTP subsystem
//!   (`russh_sftp::server`) serving the local filesystem, plus a strict-`known_hosts`
//!   client connection made through `zenterm-conn`.
//! * [`harness`]: temp trees, hot-CWD bus helpers and a tick driver that runs a
//!   [`FilesController`](zenterm_files_view::FilesController) exactly like the GPUI view's
//!   poll loop does, measuring real latencies.
#![forbid(unsafe_code)]

pub mod harness;
pub mod ssh;
