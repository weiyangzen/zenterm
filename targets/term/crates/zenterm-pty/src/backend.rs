//! [`TerminalProcess`]: the surface a terminal view needs from "a shell on a
//! PTY", whether that PTY is local ([`Pty`]) or server-side over SSH.

use crate::{Pty, PtySize};
use std::io::{self, Read, Write};

/// A process attached to a terminal: byte streams, resize, exit and kill.
pub trait TerminalProcess: Send {
    /// Takes the output stream (once). Reads return `Ok(0)` at hang-up.
    fn take_reader(&mut self) -> Option<Box<dyn Read + Send>>;
    /// Takes the input stream (once).
    fn take_writer(&mut self) -> Option<Box<dyn Write + Send>>;
    /// Changes the terminal size.
    fn resize(&self, size: PtySize) -> io::Result<()>;
    /// `Some(code)` once the process has exited.
    fn try_wait(&mut self) -> io::Result<Option<i32>>;
    /// Hangs up / terminates the process. Succeeds if it already exited.
    fn kill(&mut self) -> io::Result<()>;
    /// Name of the foreground job, when the backend can observe it.
    fn foreground_name(&self) -> Option<String> {
        None
    }
}

impl TerminalProcess for Pty {
    fn take_reader(&mut self) -> Option<Box<dyn Read + Send>> {
        Pty::take_reader(self)
    }
    fn take_writer(&mut self) -> Option<Box<dyn Write + Send>> {
        Pty::take_writer(self)
    }
    fn resize(&self, size: PtySize) -> io::Result<()> {
        Pty::resize(self, size)
    }
    fn try_wait(&mut self) -> io::Result<Option<i32>> {
        Pty::try_wait(self)
    }
    fn kill(&mut self) -> io::Result<()> {
        Pty::kill(self)
    }
    fn foreground_name(&self) -> Option<String> {
        Pty::foreground_name(self)
    }
}
