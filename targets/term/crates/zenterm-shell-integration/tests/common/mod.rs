//! Test harness: real shells under a real PTY (portable-pty), with deadlines
//! on every read so a misbehaving shell can never hang the test run.

#![allow(dead_code)]

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use portable_pty::{Child, CommandBuilder, PtySize, native_pty_system};
use zenterm_shell_integration::{PrepareOptions, ShellKind, prepare_with};

/// A shell running under a PTY; killed on drop.
pub struct Session {
    child: Box<dyn Child + Send + Sync>,
    writer: Box<dyn Write + Send>,
    rx: Receiver<Vec<u8>>,
    /// Everything read so far.
    pub out: Vec<u8>,
    // Keep the master alive for the session's lifetime.
    _master: Box<dyn portable_pty::MasterPty + Send>,
}

impl Session {
    /// Spawn `program` with zenterm integration prepared in `runtime_dir`,
    /// `HOME=home`, cwd `cwd`. Inherited tmux/screen markers are removed so the
    /// test is independent of where `cargo test` runs.
    pub fn spawn(
        kind: ShellKind,
        program: &str,
        login: bool,
        runtime_dir: &Path,
        home: &Path,
        cwd: &Path,
        extra_env: &[(&str, &str)],
    ) -> Session {
        let launch = prepare_with(kind, runtime_dir, PrepareOptions { login }).expect("prepare");
        let pty = native_pty_system()
            .openpty(PtySize {
                rows: 24,
                cols: 200,
                pixel_width: 0,
                pixel_height: 0,
            })
            .expect("openpty");
        let mut cmd = CommandBuilder::new(program);
        cmd.args(&launch.args);
        for k in ["TMUX", "STY", "ZENTERM_SHELL_INTEGRATION", "ZDOTDIR"] {
            cmd.env_remove(k);
        }
        for (k, v) in &launch.env {
            cmd.env(k, v);
        }
        cmd.env("HOME", home);
        cmd.env("TERM", "xterm-256color");
        cmd.env("LANG", "en_US.UTF-8");
        cmd.env("BASH_SILENCE_DEPRECATION_WARNING", "1");
        for (k, v) in extra_env {
            cmd.env(k, v);
        }
        cmd.cwd(cwd);
        let child = pty.slave.spawn_command(cmd).expect("spawn shell");
        drop(pty.slave);
        let mut reader = pty.master.try_clone_reader().expect("reader");
        let writer = pty.master.take_writer().expect("writer");
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let mut buf = [0u8; 8192];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if tx.send(buf[..n].to_vec()).is_err() {
                            break;
                        }
                    }
                }
            }
        });
        Session {
            child,
            writer,
            rx,
            out: Vec::new(),
            _master: pty.master,
        }
    }

    /// Type raw bytes into the terminal.
    pub fn type_bytes(&mut self, bytes: &[u8]) {
        self.writer.write_all(bytes).expect("write to pty");
        self.writer.flush().expect("flush pty");
    }

    /// Read until the output (from byte offset `from`) contains `needle`, or
    /// panic after `secs` seconds with the output so far.
    pub fn wait_for_from(&mut self, from: usize, needle: &str, secs: u64) -> usize {
        let deadline = Instant::now() + Duration::from_secs(secs);
        loop {
            if let Some(pos) = find(&self.out[from.min(self.out.len())..], needle.as_bytes()) {
                return from + pos + needle.len();
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                panic!(
                    "timed out waiting for {needle:?}; output so far:\n{}",
                    printable(&self.out)
                );
            }
            match self.rx.recv_timeout(left.min(Duration::from_millis(100))) {
                Ok(chunk) => self.out.extend(chunk),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => panic!(
                    "shell exited while waiting for {needle:?}; output:\n{}",
                    printable(&self.out)
                ),
            }
        }
    }

    /// [`Session::wait_for_from`] over the whole output.
    pub fn wait_for(&mut self, needle: &str, secs: u64) -> usize {
        self.wait_for_from(0, needle, secs)
    }

    /// The output as (lossy) text.
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.out).into_owned()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.try_wait();
    }
}

/// Byte-substring search.
pub fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    hay.windows(needle.len()).position(|w| w == needle)
}

/// Render escape sequences visibly for assertion messages.
pub fn printable(b: &[u8]) -> String {
    String::from_utf8_lossy(b)
        .replace('\x1b', "<ESC>")
        .replace('\x07', "<BEL>")
}

/// All payloads of `ESC ] <num> ; … BEL` sequences, in order.
pub fn osc_payloads(out: &[u8], num: &str) -> Vec<String> {
    let start = format!("\x1b]{num};");
    let mut v = Vec::new();
    let mut rest = out;
    while let Some(p) = find(rest, start.as_bytes()) {
        let body = &rest[p + start.len()..];
        match body.iter().position(|&b| b == 0x07) {
            Some(end) => {
                v.push(String::from_utf8_lossy(&body[..end]).into_owned());
                rest = &body[end + 1..];
            }
            None => break,
        }
    }
    v
}

/// The bash to test with: Homebrew's (5.x) if installed, else the system one.
pub fn bash_path() -> &'static str {
    ["/opt/homebrew/bin/bash", "/usr/local/bin/bash", "/bin/bash"]
        .into_iter()
        .find(|p| Path::new(p).exists())
        .expect("bash")
}

/// `/bin/zsh` when present (tests skip otherwise).
pub fn zsh_path() -> Option<&'static str> {
    ["/bin/zsh", "/usr/bin/zsh"]
        .into_iter()
        .find(|p| Path::new(p).exists())
}

/// Canonical temp directory (macOS `/var` -> `/private/var`).
pub fn canon(p: &Path) -> PathBuf {
    p.canonicalize().expect("canonicalize")
}
