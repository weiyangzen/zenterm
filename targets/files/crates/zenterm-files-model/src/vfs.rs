//! Mapping a [`ConnectionRef`] to a [`Vfs`].
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::Arc;
use zenterm_conn::SshConnection;
use zenterm_fs::{FsError, LocalVfs, SftpVfs, Vfs};
use zenterm_view_api::ConnectionRef;

/// Supplies the filesystem for a connection. The model asks again whenever its location
/// moves to a different connection (local ↔ SSH focus hops).
pub trait VfsFactory: Send + Sync {
    /// The filesystem living on `conn`.
    fn vfs_for(&self, conn: &ConnectionRef) -> Result<Arc<dyn Vfs>, FsError>;
}

/// Production factory: [`LocalVfs`] for the local machine and a cached [`SftpVfs`] per
/// registered [`SshConnection`]. WSL is not supported yet.
#[derive(Default)]
pub struct ConnVfsFactory {
    ssh: Mutex<HashMap<ConnectionRef, Arc<SshConnection>>>,
    sftp: Mutex<HashMap<ConnectionRef, Arc<dyn Vfs>>>,
}

impl ConnVfsFactory {
    /// Empty factory (local only until SSH connections are registered).
    pub fn new() -> Self {
        Self::default()
    }

    /// Make an established SSH connection available (keyed by its [`ConnectionRef`]).
    /// Replaces (and drops the cached SFTP session of) a previous connection to the same host.
    pub fn register_ssh(&self, conn: Arc<SshConnection>) {
        let key = conn.connection_ref();
        self.sftp.lock().remove(&key);
        self.ssh.lock().insert(key, conn);
    }

    /// Forget a connection and its cached SFTP session.
    pub fn unregister(&self, conn: &ConnectionRef) {
        self.sftp.lock().remove(conn);
        self.ssh.lock().remove(conn);
    }
}

impl VfsFactory for ConnVfsFactory {
    fn vfs_for(&self, conn: &ConnectionRef) -> Result<Arc<dyn Vfs>, FsError> {
        match conn {
            ConnectionRef::Local => Ok(Arc::new(LocalVfs::new())),
            ConnectionRef::Ssh { .. } => {
                let ssh = self
                    .ssh
                    .lock()
                    .get(conn)
                    .cloned()
                    .ok_or_else(|| FsError::Io(format!("not connected: {conn}")))?;
                if ssh.is_closed() {
                    self.unregister(conn);
                    return Err(FsError::Io(format!("connection closed: {conn}")));
                }
                if let Some(v) = self.sftp.lock().get(conn) {
                    return Ok(Arc::clone(v));
                }
                // Opening the SFTP subsystem blocks on the network; do not hold the lock.
                let vfs: Arc<dyn Vfs> = Arc::new(SftpVfs::new(ssh)?);
                self.sftp.lock().insert(conn.clone(), Arc::clone(&vfs));
                Ok(vfs)
            }
            ConnectionRef::Wsl { .. } => Err(FsError::Unsupported),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_and_unknown_connections() {
        let f = ConnVfsFactory::new();
        let local = f.vfs_for(&ConnectionRef::Local).unwrap();
        assert_eq!(local.connection(), ConnectionRef::Local);
        let ssh = ConnectionRef::Ssh {
            user: None,
            host: "example.invalid".into(),
            port: None,
        };
        assert!(matches!(f.vfs_for(&ssh), Err(FsError::Io(_))));
        let wsl = ConnectionRef::Wsl {
            distro: "Ubuntu".into(),
        };
        assert_eq!(f.vfs_for(&wsl).err(), Some(FsError::Unsupported));
        f.unregister(&ssh);
    }
}
