//! [`JobError`]: everything that can go wrong talking to or running jobs.

use crate::wire::ErrorCode;
use std::io;

/// Errors from [`JobServer`](crate::JobServer) and [`JobClient`](crate::JobClient).
#[derive(Debug, thiserror::Error)]
pub enum JobError {
    /// Socket or PTY I/O failed.
    #[error("job I/O error: {0}")]
    Io(#[from] io::Error),
    /// The job store failed.
    #[error("job store error: {0}")]
    Store(#[from] zenterm_store::StoreError),
    /// No job with this id.
    #[error("no such job: {0}")]
    NotFound(String),
    /// The job is still running.
    #[error("job {0} is still running")]
    StillRunning(String),
    /// The socket peer runs as a different user.
    #[error("job server socket is owned by uid {found}, expected {expected}")]
    PeerUid {
        /// UID the peer runs as.
        found: u32,
        /// Our effective UID.
        expected: u32,
    },
    /// The peer sent something this side does not understand.
    #[error("job protocol error: {0}")]
    Protocol(String),
    /// The server reported a failure.
    #[error("job server error ({code:?}): {message}")]
    Server {
        /// Failure class.
        code: ErrorCode,
        /// Human-readable detail.
        message: String,
    },
    /// No reply arrived within the client timeout.
    #[error("timed out waiting for the job server")]
    Timeout,
    /// The connection to the job server was closed.
    #[error("job server connection closed")]
    Disconnected,
}

impl JobError {
    /// Maps a server error reply to the most specific variant.
    pub(crate) fn from_server(code: ErrorCode, message: String) -> Self {
        match code {
            ErrorCode::NotFound => JobError::NotFound(message),
            ErrorCode::StillRunning => JobError::StillRunning(message),
            code => JobError::Server { code, message },
        }
    }

    /// Normalizes I/O errors that mean "peer went away".
    pub(crate) fn from_io(e: io::Error) -> Self {
        match e.kind() {
            io::ErrorKind::UnexpectedEof
            | io::ErrorKind::BrokenPipe
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::ConnectionAborted
            | io::ErrorKind::NotConnected => JobError::Disconnected,
            _ => JobError::Io(e),
        }
    }
}

/// Result alias for this crate.
pub type Result<T> = std::result::Result<T, JobError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_codes_map_to_specific_variants() {
        assert!(matches!(
            JobError::from_server(ErrorCode::NotFound, "job-x".into()),
            JobError::NotFound(id) if id == "job-x"
        ));
        assert!(matches!(
            JobError::from_server(ErrorCode::StillRunning, "j".into()),
            JobError::StillRunning(_)
        ));
        assert!(matches!(
            JobError::from_server(ErrorCode::Spawn, "nope".into()),
            JobError::Server {
                code: ErrorCode::Spawn,
                ..
            }
        ));
    }

    #[test]
    fn hangups_become_disconnected() {
        let e = JobError::from_io(io::Error::from(io::ErrorKind::UnexpectedEof));
        assert!(matches!(e, JobError::Disconnected));
        let e = JobError::from_io(io::Error::from(io::ErrorKind::PermissionDenied));
        assert!(matches!(e, JobError::Io(_)));
    }
}
