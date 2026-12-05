//! The single error type and its exit-code mapping.

use std::fmt;
use std::io;
use std::path::PathBuf;

use zenterm_rpc::ClientError;

/// Every way a `zt` invocation can fail.
#[derive(Debug)]
pub enum CliError {
    /// Bad command line (exit 2).
    Usage(String),
    /// The verb needs the local daemon and none is reachable. Data-reading
    /// verbs never fall back to the in-band channel.
    NoDaemon {
        /// The socket that was tried.
        socket: PathBuf,
        /// The verb that was refused.
        verb: String,
    },
    /// The daemon answered with an error or the transport failed.
    Rpc(ClientError),
    /// Local I/O failure, with a short context string.
    Io(String, io::Error),
    /// Invalid input that is not a parse error (bad color, missing file, …).
    Invalid(String),
}

impl CliError {
    /// Process exit code for this error.
    pub fn exit_code(&self) -> u8 {
        match self {
            CliError::Usage(_) => 2,
            _ => 1,
        }
    }

    /// Wraps an I/O error with context.
    pub fn io(context: impl Into<String>, e: io::Error) -> Self {
        CliError::Io(context.into(), e)
    }
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CliError::Usage(m) | CliError::Invalid(m) => f.write_str(m),
            CliError::NoDaemon { socket, verb } => write!(
                f,
                "`zt {verb}` needs the local zenterm daemon, but no socket is reachable at {} \
                 (set ZENTERM_SOCK, or run inside a zenterm terminal)",
                socket.display()
            ),
            CliError::Rpc(e) => write!(f, "{e}"),
            CliError::Io(ctx, e) => write!(f, "{ctx}: {e}"),
        }
    }
}

impl std::error::Error for CliError {}

impl From<ClientError> for CliError {
    fn from(e: ClientError) -> Self {
        CliError::Rpc(e)
    }
}

/// Result alias used throughout the crate.
pub type Result<T, E = CliError> = std::result::Result<T, E>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_codes_and_messages() {
        assert_eq!(CliError::Usage("x".into()).exit_code(), 2);
        let e = CliError::NoDaemon {
            socket: "/nope/s.sock".into(),
            verb: "blocks".into(),
        };
        assert_eq!(e.exit_code(), 1);
        let msg = e.to_string();
        assert!(msg.contains("/nope/s.sock") && msg.contains("zt blocks"), "{msg}");
        assert!(!msg.contains("16162"));
        let e = CliError::io("read x", io::Error::other("boom"));
        assert_eq!(e.to_string(), "read x: boom");
    }
}
