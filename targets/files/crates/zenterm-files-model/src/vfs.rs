//! Mapping a [`ConnectionRef`] to a [`Vfs`].
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::Arc;
use zenterm_conn::SshConnection;
use zenterm_fs::{FsError, LocalVfs, SftpVfs, Vfs};
use zenterm_view_api::ConnectionRef;

/// Optional lazy SSH auto-connect hook invoked when SFTP is opened for an unconnected
/// [`ConnectionRef::Ssh`] host (`FIL-007`, `R5`).
pub type SshAutoOpener = Arc<dyn Fn(&ConnectionRef) -> Result<Arc<SshConnection>, String> + Send + Sync>;

/// Optional live enumerator returning additional switchable SSH endpoints (e.g. Vault hosts)
/// for Dual-Pane SFTP endpoint switching (`FIL-007`, `Y6`).
pub type SshEndpointLister = Arc<dyn Fn() -> Vec<ConnectionRef> + Send + Sync>;

/// Supplies the filesystem for a connection. The model asks again whenever its location
/// moves to a different connection (local ↔ SSH focus hops).
pub trait VfsFactory: Send + Sync {
    /// The filesystem living on `conn`.
    fn vfs_for(&self, conn: &ConnectionRef) -> Result<Arc<dyn Vfs>, FsError>;

    /// Connected or known SSH endpoints available for Dual-Pane SFTP (`FIL-007`).
    fn available_ssh(&self) -> Vec<ConnectionRef> {
        Vec::new()
    }
}

/// Canonicalize `ConnectionRef::Ssh` (`port: None` and `port: Some(22)` normalize to `Some(22)`)
/// so pooled SSH sessions, SFTP VFS handles, and telemetry probes share a single key (`R3-1`).
pub fn canonical_conn_key(conn: &ConnectionRef) -> ConnectionRef {
    match conn {
        ConnectionRef::Ssh { user, host, port } => ConnectionRef::Ssh {
            user: user.clone(),
            host: host.clone(),
            port: Some(port.unwrap_or(22)),
        },
        other => other.clone(),
    }
}

/// Production factory: [`LocalVfs`] for the local machine and a cached [`SftpVfs`] per
/// registered [`SshConnection`]. WSL is not supported yet.
#[derive(Default)]
pub struct ConnVfsFactory {
    ssh: Mutex<HashMap<ConnectionRef, Arc<SshConnection>>>,
    sftp: Mutex<HashMap<ConnectionRef, Arc<dyn Vfs>>>,
    aliases: Mutex<HashMap<ConnectionRef, ConnectionRef>>,
    auto_opener: Mutex<Option<SshAutoOpener>>,
    endpoint_lister: Mutex<Option<SshEndpointLister>>,
}

impl ConnVfsFactory {
    /// Empty factory (local only until SSH connections are registered).
    pub fn new() -> Self {
        Self::default()
    }

    /// Attach a lazy SSH auto-connect hook invoked on [`Self::vfs_for`] when an SSH host
    /// is not yet connected (`FIL-007`).
    pub fn set_auto_opener(&self, opener: SshAutoOpener) {
        *self.auto_opener.lock() = Some(opener);
    }

    /// Attach a live enumerator for switchable SSH endpoints in Dual-Pane SFTP (`FIL-007`).
    pub fn set_endpoint_lister(&self, lister: SshEndpointLister) {
        *self.endpoint_lister.lock() = Some(lister);
    }

    /// Make an established SSH connection available (keyed by its [`ConnectionRef`]).
    /// Replaces (and drops the cached SFTP session of) a previous connection to the same host.
    pub fn register_ssh(&self, conn: Arc<SshConnection>) {
        let key = conn.connection_ref();
        let canon = canonical_conn_key(&key);
        {
            let mut sftp = self.sftp.lock();
            sftp.remove(&key);
            sftp.remove(&canon);
        }
        self.aliases.lock().insert(canon, key.clone());
        self.ssh.lock().insert(key, conn);
    }

    /// Register [`SshConnection`] plus an optional Vault/alias [`ConnectionRef`] so SFTP lookups
    /// hitting either host label, IP hostname, or `:22`/`None` port reuse the same multiplexed SSH
    /// connection without duplicating entries in `connected_ssh()` (`R3-1`).
    pub fn register_ssh_alias(&self, alias: ConnectionRef, conn: Arc<SshConnection>) {
        let primary = conn.connection_ref();
        self.register_ssh(conn);
        let canon_alias = canonical_conn_key(&alias);
        if canon_alias != canonical_conn_key(&primary) {
            {
                let mut sftp = self.sftp.lock();
                sftp.remove(&alias);
                sftp.remove(&canon_alias);
            }
            let mut aliases = self.aliases.lock();
            aliases.insert(canon_alias, primary.clone());
            aliases.insert(alias, primary);
        }
    }

    fn resolve_primary(&self, conn: &ConnectionRef) -> ConnectionRef {
        let canon = canonical_conn_key(conn);
        let aliases = self.aliases.lock();
        aliases
            .get(conn)
            .or_else(|| aliases.get(&canon))
            .cloned()
            .unwrap_or_else(|| conn.clone())
    }

    /// Forget a connection and its cached SFTP session.
    pub fn unregister(&self, conn: &ConnectionRef) {
        let primary = self.resolve_primary(conn);
        let canon_primary = canonical_conn_key(&primary);
        let canon_conn = canonical_conn_key(conn);
        {
            let mut sftp = self.sftp.lock();
            sftp.remove(conn);
            sftp.remove(&canon_conn);
            sftp.remove(&primary);
            sftp.remove(&canon_primary);
        }
        self.ssh.lock().remove(&primary);
        self.ssh.lock().remove(conn);
        self.aliases
            .lock()
            .retain(|k, v| *v != primary && k != conn && *k != canon_conn);
    }

    /// List all currently connected SSH endpoints available for Dual-Pane SFTP (`V15` §2.5).
    pub fn connected_ssh(&self) -> Vec<ConnectionRef> {
        let mut out: Vec<ConnectionRef> = self
            .ssh
            .lock()
            .iter()
            .filter(|(_, c)| !c.is_closed())
            .map(|(k, _)| k.clone())
            .collect();
        out.sort_by_key(|c| c.to_string());
        out
    }
}

impl VfsFactory for ConnVfsFactory {
    fn available_ssh(&self) -> Vec<ConnectionRef> {
        let mut merged: std::collections::BTreeMap<String, ConnectionRef> = std::collections::BTreeMap::new();
        for c in self.connected_ssh() {
            merged.insert(canonical_conn_key(&c).to_string(), c);
        }
        if let Some(lister) = self.endpoint_lister.lock().clone() {
            for c in lister() {
                if matches!(c, ConnectionRef::Ssh { .. }) {
                    merged.entry(canonical_conn_key(&c).to_string()).or_insert(c);
                }
            }
        }
        merged.into_values().collect()
    }

    fn vfs_for(&self, conn: &ConnectionRef) -> Result<Arc<dyn Vfs>, FsError> {
        match conn {
            ConnectionRef::Local => Ok(Arc::new(LocalVfs::new())),
            ConnectionRef::Ssh { .. } => {
                let primary = self.resolve_primary(conn);
                let cached = self.ssh.lock().get(&primary).cloned();
                let ssh = match cached {
                    Some(c) if !c.is_closed() => c,
                    old => {
                        if old.is_some() {
                            self.unregister(conn);
                        }
                        if let Some(opener) = self.auto_opener.lock().clone() {
                            let opened = opener(conn).map_err(FsError::Io)?;
                            self.register_ssh_alias(conn.clone(), Arc::clone(&opened));
                            opened
                        } else {
                            return Err(FsError::Io(match old {
                                Some(_) => format!("connection closed: {conn}"),
                                None => format!("not connected: {conn}"),
                            }));
                        }
                    }
                };
                let lookup_key = opened_or_primary(&primary, &ssh);
                if let Some(v) = self.sftp.lock().get(&lookup_key) {
                    return Ok(Arc::clone(v));
                }
                // Opening the SFTP subsystem blocks on the network; do not hold the lock.
                let vfs: Arc<dyn Vfs> = Arc::new(SftpVfs::new(ssh)?);
                self.sftp.lock().insert(lookup_key, Arc::clone(&vfs));
                Ok(vfs)
            }
            ConnectionRef::Wsl { .. }
            | ConnectionRef::Serial { .. }
            | ConnectionRef::Telnet { .. }
            | ConnectionRef::Mosh { .. } => Err(FsError::Unsupported),
        }
    }
}

fn opened_or_primary(primary: &ConnectionRef, ssh: &Arc<SshConnection>) -> ConnectionRef {
    let actual = ssh.connection_ref();
    if canonical_conn_key(&actual) == canonical_conn_key(primary) {
        actual
    } else {
        primary.clone()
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
