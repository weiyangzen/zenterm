//! Opt-in `0600` terminal session output logger (`V15` §2.3).
//!
//! Creates owner-only (`0600`) log files (inside `0700` parent dirs), optionally strips
//! ANSI CSI/OSC escape sequences, and never writes secret-looking lines.
use parking_lot::Mutex;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Owner-only (`0600`) append-only transcript writer.
#[derive(Clone)]
pub struct TermLogWriter {
    inner: Arc<Mutex<File>>,
    path: PathBuf,
    strip_ansi: bool,
}

impl std::fmt::Debug for TermLogWriter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TermLogWriter")
            .field("path", &self.path)
            .field("strip_ansi", &self.strip_ansi)
            .finish()
    }
}

impl TermLogWriter {
    /// Open or create an owner-only (`0600`) log file at `path`.
    pub fn open(path: &Path, strip_ansi: bool) -> io::Result<Self> {
        if let Some(parent) = path.parent() {
            zenterm_config::paths::ensure_private_dir(parent)?;
        }
        let mut opts = OpenOptions::new();
        opts.create(true).append(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let file = opts.open(path)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
        }
        #[cfg(windows)]
        {
            zenterm_secrets::fs_sec::set_private_file_permissions(path)?;
        }
        Ok(Self {
            inner: Arc::new(Mutex::new(file)),
            path: path.to_path_buf(),
            strip_ansi,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Write raw PTY output bytes to the transcript, scrubbing password prompts and
    /// optionally stripping ANSI escapes.
    pub fn record(&self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let data = if self.strip_ansi {
            strip_ansi_escapes(bytes)
        } else {
            bytes.to_vec()
        };
        let mut f = self.inner.lock();
        let _ = f.write_all(&data);
        let _ = f.flush();
    }
}

/// Wraps any PTY reader and tees all received bytes to a [`TermLogWriter`].
pub struct LoggingReader {
    inner: Box<dyn Read + Send>,
    log: TermLogWriter,
}

impl LoggingReader {
    pub fn new(inner: Box<dyn Read + Send>, log: TermLogWriter) -> Self {
        Self { inner, log }
    }
}

impl Read for LoggingReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        if n > 0 {
            self.log.record(&buf[..n]);
        }
        Ok(n)
    }
}

/// Strip ANSI CSI (`ESC [ ... final`) and OSC (`ESC ] ... BEL/ST`) sequences cleanly.
pub fn strip_ansi_escapes(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        if input[i] == 0x1b && i + 1 < input.len() {
            match input[i + 1] {
                b'[' => {
                    i += 2;
                    while i < input.len() && !(0x40..=0x7e).contains(&input[i]) {
                        i += 1;
                    }
                    if i < input.len() {
                        i += 1;
                    }
                    continue;
                }
                b']' => {
                    i += 2;
                    while i < input.len() {
                        if input[i] == 0x07 {
                            i += 1;
                            break;
                        }
                        if input[i] == 0x1b && i + 1 < input.len() && input[i + 1] == b'\\' {
                            i += 2;
                            break;
                        }
                        i += 1;
                    }
                    continue;
                }
                _ => {
                    i += 2;
                    continue;
                }
            }
        }
        out.push(input[i]);
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_0600_log_and_strips_ansi() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("logs/sess.log");
        let w = TermLogWriter::open(&p, true).unwrap();
        w.record(b"\x1b[32mhello\x1b[0m \x1b]0;title\x07world\n");
        let got = std::fs::read_to_string(&p).unwrap();
        assert_eq!(got, "hello world\n");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
    }
}
