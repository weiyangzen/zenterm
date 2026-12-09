//! `zenterm-pty` — the thin PTY layer under every zenterm terminal pane.
//!
//! * [`Pty::spawn`] opens a pseudo-terminal pair, starts the child as a session
//!   leader with the slave as its controlling terminal, and hands back the
//!   master side as a reader/writer pair.
//! * [`Pty::foreground_pid`] / [`Pty::foreground_name`] report the terminal's
//!   foreground process group (`tcgetpgrp` on the master), which drives tab
//!   titles and CLI-agent badges.
//! * [`process_cwd`] / [`process_name`] inspect any process (`proc_pidinfo` on
//!   macOS, `/proc` on Linux); they are the cwd fallback when a shell has no
//!   OSC 7 integration.
//! * [`RemoteSession`] (feature `ssh`, on by default) runs a shell on a
//!   server-side PTY over a multiplexed [`zenterm_conn::SshConnection`] and
//!   exposes the same blocking reader/writer surface as a local [`Pty`];
//!   [`SpawnSpec::wsl`] builds a WSL launch through `zenterm-conn`.
//! * [`TerminalProcess`] abstracts over both so terminal views need not care
//!   where the shell runs.
//!
//! The crate contains no `unsafe` code: the PTY plumbing comes from
//! `portable-pty`, signals from `nix`, and process introspection from
//! `libproc` (whose generic `pidinfo` is sized from the requested type).
#![forbid(unsafe_code)]

mod backend;
#[cfg(feature = "ssh")]
mod channels;
mod env;
mod procinfo;
mod pty;
#[cfg(feature = "ssh")]
mod remote;
mod spec;

pub use backend::TerminalProcess;
#[cfg(feature = "ssh")]
pub use channels::{SerialSession, TelnetSession};
pub use env::{TERM_PROGRAM, base_env_overrides, scrubbed_env_vars};
pub use procinfo::{process_cwd, process_name};
pub use pty::{ExitWatcher, Pty};
#[cfg(feature = "ssh")]
pub use remote::{NO_EXIT_STATUS, RemoteChannel, RemoteSession};
pub use spec::{PtySize, SpawnSpec};
