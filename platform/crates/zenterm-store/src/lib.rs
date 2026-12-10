//! `zenterm-store` — the clean-room two-layer SQLite store for [`zenterm_core`] records.
//!
//! Native schema v1 (`PRAGMA user_version`), no legacy upstream tables:
//!
//! | table        | rows                                                    |
//! |--------------|---------------------------------------------------------|
//! | `app_window` | the singleton [`zenterm_core::Window`]                  |
//! | `workspaces` | Layer-1 workspaces, unique per `(connection, root_path)` |
//! | `tabs`       | Layer-2 tabs → `workspaces` (`ON DELETE CASCADE`)        |
//! | `layouts`    | one layout per tab → `tabs` (`ON DELETE CASCADE`)        |
//! | `blocks`     | panes → `tabs` (`ON DELETE CASCADE`)                     |
//! | `jobs`       | processes → `blocks` (`ON DELETE SET NULL`)              |
//!
//! Security properties (threat model T-15):
//! * data directory created `0700`, database and `-wal`/`-shm` files `0600`,
//!   regardless of the process umask; symlinked or hard-linked database paths are refused;
//! * every statement is a static, prepared SQL string with bound parameters —
//!   hostile strings round-trip byte-for-byte and can never alter a query;
//! * WAL journal, `foreign_keys = ON`, `trusted_schema = OFF`, busy timeout.
#![forbid(unsafe_code)]

mod blocks;
mod codec;
mod error;
mod schema;
mod secure_fs;
mod store;
mod tabs;
mod vault_tables;
mod workspaces;

pub use error::{Result, StoreError};
pub use schema::{SCHEMA_VERSION, VAULT_SCHEMA_VERSION};
pub use store::Store;
pub use vault_tables::{
    HostGroupRow, HostRow, IdentityRow, PortForwardRow, SnippetRow, VaultRow, WorkspaceTemplateRow,
};

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;
    use zenterm_core::{AccentToken, ConnectionRef, Workspace};

    #[cfg(unix)]
    fn mode(p: &std::path::Path) -> u32 {
        std::fs::metadata(p).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn store_is_send_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<Store>();
    }

    #[test]
    fn file_store_is_private_wal_and_reopenable() {
        let d = tempfile::tempdir().unwrap();
        let db = d.path().join("data/zenterm.db");
        let w = Workspace::new("/p", ConnectionRef::Local, AccentToken::Sage);
        {
            let s = Store::open(&db).unwrap();
            assert_eq!(s.path(), Some(db.as_path()));
            s.put_workspace(&w).unwrap();
            #[cfg(unix)]
            {
                assert_eq!(mode(&db), 0o600);
                assert_eq!(mode(db.parent().unwrap()), 0o700);
            }
            for suffix in secure_fs::SIDECARS {
                let p = secure_fs::sidecar_path(&db, suffix);
                assert!(p.exists(), "{suffix} exists in WAL mode");
                #[cfg(unix)]
                assert_eq!(mode(&p), 0o600, "{suffix}");
            }
            s.checkpoint().unwrap();
        }
        let s = Store::open(&db).unwrap();
        assert_eq!(s.schema_version().unwrap(), SCHEMA_VERSION);
        assert_eq!(s.get_workspace(&w.id).unwrap().unwrap().root_path, "/p");
    }

    #[test]
    fn foreign_keys_and_wal_are_on() {
        let d = tempfile::tempdir().unwrap();
        let s = Store::open(&d.path().join("z.db")).unwrap();
        s.read(|c| {
            let fk: i64 = c.query_row("PRAGMA foreign_keys", [], |r| r.get(0))?;
            let jm: String = c.query_row("PRAGMA journal_mode", [], |r| r.get(0))?;
            assert_eq!((fk, jm.as_str()), (1, "wal"));
            Ok(())
        })
        .unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn umask_independent_modes_on_preexisting_loose_db() {
        let d = tempfile::tempdir().unwrap();
        let db = d.path().join("z.db");
        std::fs::write(&db, b"").unwrap();
        std::fs::set_permissions(&db, std::fs::Permissions::from_mode(0o666)).unwrap();
        let s = Store::open(&db).unwrap();
        s.put_workspace(&Workspace::new("/q", ConnectionRef::Local, AccentToken::Teal))
            .unwrap();
        assert_eq!(mode(&db), 0o600);
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_parent_dir_is_resolved_but_symlinked_db_refused() {
        let d = tempfile::tempdir().unwrap();
        let real = d.path().join("real");
        std::fs::create_dir(&real).unwrap();
        let link = d.path().join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let s = Store::open(&link.join("z.db")).unwrap();
        s.put_workspace(&Workspace::new("/s", ConnectionRef::Local, AccentToken::Coral))
            .unwrap();
        assert_eq!(mode(&real.join("z.db")), 0o600);

        let victim = d.path().join("victim");
        std::fs::write(&victim, b"keep").unwrap();
        std::os::unix::fs::symlink(&victim, real.join("evil.db")).unwrap();
        assert!(matches!(
            Store::open(&real.join("evil.db")),
            Err(StoreError::UnsafePath { .. })
        ));
        assert_eq!(std::fs::read(&victim).unwrap(), b"keep");
    }

    #[test]
    fn get_window_creates_singleton_once() {
        let s = Store::open_in_memory().unwrap();
        let a = s.get_window().unwrap();
        assert!(a.id.starts_with("win-"));
        assert_eq!(a.version, 1);
        let b = s.get_window().unwrap();
        assert_eq!(a, b);
        s.put_window(&b).unwrap();
        assert_eq!(s.get_window().unwrap().version, 2);
    }
}
