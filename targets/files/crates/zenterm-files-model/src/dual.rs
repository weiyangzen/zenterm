//! Headless Dual-Pane SFTP Transfer Controller (`V15` §2.5, `DEC-10`).
//!
//! Pairs any two [`Vfs`] endpoints (`Local <-> Remote` or `Remote A <-> Remote B`),
//! owns the shared [`TransferEngine`], conflict policy, and `chmod` permissions editing.
use crate::path::normalize_location;
use crate::vfs::VfsFactory;
use std::sync::Arc;
use zenterm_fs::{ConflictPolicy, DirEntry, FsError, TransferEngine, TransferProgress, Vfs};
use zenterm_view_api::ConnectionRef;

/// Which side of the Dual-Pane SFTP explorer an action targets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaneSide {
    Left,
    Right,
}

/// One side of the Dual-Pane SFTP browser.
pub struct DualPaneSide {
    pub connection: ConnectionRef,
    pub path: String,
    pub entries: Vec<DirEntry>,
    pub selected: Option<usize>,
    pub last_error: Option<FsError>,
    pub loading: bool,
}

impl std::fmt::Debug for DualPaneSide {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DualPaneSide")
            .field("connection", &self.connection)
            .field("path", &self.path)
            .field("entries", &self.entries.len())
            .finish()
    }
}

impl DualPaneSide {
    pub fn new(connection: ConnectionRef, path: impl Into<String>) -> Self {
        Self {
            connection,
            path: path.into(),
            entries: Vec::new(),
            selected: None,
            last_error: None,
            loading: false,
        }
    }

    pub fn selected_entry(&self) -> Option<&DirEntry> {
        self.selected.and_then(|i| self.entries.get(i))
    }
}

/// Headless model for Dual-Pane SFTP (`Local <-> Remote` and `Remote <-> Remote`),
/// chunked streaming Transfer Queue, and `chmod` permissions.
pub struct DualPaneModel {
    factory: Arc<dyn VfsFactory>,
    pub left: DualPaneSide,
    pub right: DualPaneSide,
    pub engine: Arc<TransferEngine>,
    pub conflict_policy: ConflictPolicy,
}

impl std::fmt::Debug for DualPaneModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DualPaneModel")
            .field("left", &self.left)
            .field("right", &self.right)
            .field("conflict_policy", &self.conflict_policy)
            .finish()
    }
}

fn join_path(dir: &str, name: &str) -> Result<String, FsError> {
    crate::path::join_name(dir, name)
}

impl DualPaneModel {
    pub fn new(
        factory: Arc<dyn VfsFactory>,
        left_conn: ConnectionRef,
        left_path: impl Into<String>,
        right_conn: ConnectionRef,
        right_path: impl Into<String>,
        engine: Arc<TransferEngine>,
    ) -> Self {
        let mut this = Self {
            factory,
            left: DualPaneSide::new(left_conn, left_path),
            right: DualPaneSide::new(right_conn, right_path),
            engine,
            conflict_policy: ConflictPolicy::Overwrite,
        };
        this.refresh(PaneSide::Left);
        this.refresh(PaneSide::Right);
        this
    }

    /// Construct without performing synchronous network/VFS I/O (for non-blocking UI initialization,
    /// followed by background `read_side` + `apply_refresh`).
    pub fn new_deferred(
        factory: Arc<dyn VfsFactory>,
        left_conn: ConnectionRef,
        left_path: impl Into<String>,
        right_conn: ConnectionRef,
        right_path: impl Into<String>,
        engine: Arc<TransferEngine>,
    ) -> Self {
        let mut this = Self {
            factory,
            left: DualPaneSide::new(left_conn, left_path),
            right: DualPaneSide::new(right_conn, right_path),
            engine,
            conflict_policy: ConflictPolicy::Overwrite,
        };
        this.left.loading = true;
        this.right.loading = true;
        this
    }

    pub fn factory(&self) -> Arc<dyn VfsFactory> {
        Arc::clone(&self.factory)
    }

    /// All switchable endpoints (`Local` followed by connected/Vault SSH endpoints) (`FIL-007`).
    pub fn available_endpoints(&self) -> Vec<ConnectionRef> {
        let mut eps = vec![ConnectionRef::Local];
        eps.extend(self.factory.available_ssh());
        eps
    }

    /// Pure blocking read intended to run on a background worker thread (`FIL-007`).
    pub fn read_side_blocking(
        factory: &Arc<dyn VfsFactory>,
        conn: &ConnectionRef,
        path: &str,
    ) -> Result<Vec<DirEntry>, FsError> {
        let mut entries = factory.vfs_for(conn)?.read_dir(path)?;
        entries.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.cmp(&b.name)));
        Ok(entries)
    }

    /// Apply a completed background listing if the side still points at `(conn, path)`.
    pub fn apply_refresh(
        &mut self,
        which: PaneSide,
        conn: &ConnectionRef,
        path: &str,
        res: Result<Vec<DirEntry>, FsError>,
    ) {
        let s = self.side_mut(which);
        if &s.connection != conn || s.path != path {
            return;
        }
        s.loading = false;
        match res {
            Ok(entries) => {
                s.entries = entries;
                s.last_error = None;
                if s.selected.is_some_and(|i| i >= s.entries.len()) {
                    s.selected = None;
                }
            }
            Err(e) => {
                s.entries.clear();
                s.last_error = Some(e);
            }
        }
    }

    pub fn side(&self, which: PaneSide) -> &DualPaneSide {
        match which {
            PaneSide::Left => &self.left,
            PaneSide::Right => &self.right,
        }
    }

    pub fn side_mut(&mut self, which: PaneSide) -> &mut DualPaneSide {
        match which {
            PaneSide::Left => &mut self.left,
            PaneSide::Right => &mut self.right,
        }
    }

    pub fn set_connection(&mut self, which: PaneSide, conn: ConnectionRef, path: impl Into<String>) {
        let s = self.side_mut(which);
        s.connection = conn;
        s.path = path.into();
        s.selected = None;
        self.refresh(which);
    }

    pub fn navigate(&mut self, which: PaneSide, path: &str) {
        let norm = normalize_location(path).unwrap_or_else(|_| path.to_owned());
        let s = self.side_mut(which);
        s.path = norm;
        s.selected = None;
        self.refresh(which);
    }

    pub fn go_up(&mut self, which: PaneSide) {
        let cur = self.side(which).path.clone();
        if let Some(parent) = crate::path::parent(&cur) {
            self.navigate(which, &parent);
        }
    }

    pub fn refresh(&mut self, which: PaneSide) {
        let (conn, path) = {
            let s = self.side(which);
            (s.connection.clone(), s.path.clone())
        };
        match self.factory.vfs_for(&conn).and_then(|v| v.read_dir(&path)) {
            Ok(mut entries) => {
                entries.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.cmp(&b.name)));
                let s = self.side_mut(which);
                s.entries = entries;
                s.last_error = None;
                if s.selected.is_some_and(|i| i >= s.entries.len()) {
                    s.selected = None;
                }
            }
            Err(e) => {
                let s = self.side_mut(which);
                s.entries.clear();
                s.last_error = Some(e);
            }
        }
    }

    /// Blocking copy preparation safe to execute on a background thread (`FIL-007`).
    pub fn copy_to_opposite_params(
        factory: &Arc<dyn VfsFactory>,
        engine: &Arc<TransferEngine>,
        src_conn: &ConnectionRef,
        src_path: &str,
        dst_conn: &ConnectionRef,
        dst_path: &str,
        policy: ConflictPolicy,
    ) -> Result<String, FsError> {
        let src_vfs: Arc<dyn Vfs> = factory.vfs_for(src_conn)?;
        let dst_vfs: Arc<dyn Vfs> = factory.vfs_for(dst_conn)?;
        Ok(engine.enqueue(src_vfs, src_path.to_owned(), dst_vfs, dst_path.to_owned(), policy))
    }

    /// Resolve `(src_conn, src_path, dst_side, dst_conn, dst_path, policy)` without hitting network I/O.
    pub fn plan_copy_to_opposite(
        &self,
        from_side: PaneSide,
        entry_name: Option<&str>,
    ) -> Result<
        (
            ConnectionRef,
            String,
            PaneSide,
            ConnectionRef,
            String,
            ConflictPolicy,
        ),
        FsError,
    > {
        let to_side = match from_side {
            PaneSide::Left => PaneSide::Right,
            PaneSide::Right => PaneSide::Left,
        };
        let src = self.side(from_side);
        let dst = self.side(to_side);
        let (src_path, name) = match entry_name {
            Some(n) => (join_path(&src.path, n)?, n.to_owned()),
            None => {
                let e = src.selected_entry().ok_or(FsError::NotFound)?;
                (e.path.clone(), e.name.clone())
            }
        };
        let dst_path = join_path(&dst.path, &name)?;
        Ok((
            src.connection.clone(),
            src_path,
            to_side,
            dst.connection.clone(),
            dst_path,
            self.conflict_policy,
        ))
    }

    /// Copy selected item (or explicit `entry_name`) from `from_side` to the opposite side
    /// via chunked `64 KiB` streaming on [`TransferEngine`].
    pub fn copy_to_opposite(&self, from_side: PaneSide, entry_name: Option<&str>) -> Result<String, FsError> {
        let (src_conn, src_path, _, dst_conn, dst_path, policy) =
            self.plan_copy_to_opposite(from_side, entry_name)?;
        Self::copy_to_opposite_params(
            &self.factory,
            &self.engine,
            &src_conn,
            &src_path,
            &dst_conn,
            &dst_path,
            policy,
        )
    }

    /// Apply POSIX permission bits (`mode & 0o7777`) on `path` on `which` side.
    pub fn chmod(&mut self, which: PaneSide, path: &str, mode: u32) -> Result<(), FsError> {
        let conn = self.side(which).connection.clone();
        let vfs = self.factory.vfs_for(&conn)?;
        vfs.chmod(path, mode & 0o7777)?;
        self.refresh(which);
        Ok(())
    }

    pub fn queue(&self) -> Vec<TransferProgress> {
        self.engine.snapshot()
    }
}

/// Format an octal POSIX mode (`0o755` -> `"0755"`).
pub fn format_octal_mode(mode: u32) -> String {
    format!("{:04o}", mode & 0o7777)
}

/// Parse an octal mode string (`"755"` or `"0755"` -> `Some(0o755)`).
pub fn parse_octal_mode(s: &str) -> Option<u32> {
    let trimmed = s.trim();
    if trimmed.is_empty() || trimmed.len() > 4 {
        return None;
    }
    u32::from_str_radix(trimmed, 8).ok().map(|m| m & 0o7777)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use crate::ConnVfsFactory;
    #[cfg(unix)]
    use std::time::Duration;
    #[cfg(unix)]
    use zenterm_fs::TransferState;

    #[test]
    fn join_path_and_octal_helpers() {
        assert_eq!(join_path("/", "foo").unwrap(), "/foo");
        assert_eq!(join_path("C:/", "foo").unwrap(), "C:/foo");
        assert_eq!(join_path("C:/dir", "foo").unwrap(), "C:/dir/foo");
        assert_eq!(format_octal_mode(0o755), "0755");
        assert_eq!(parse_octal_mode("644"), Some(0o644));
        assert_eq!(parse_octal_mode("999"), None);
    }

    #[cfg(unix)]
    #[test]
    fn dual_pane_copy_and_chmod() {
        let left_d = tempfile::tempdir().unwrap();
        let right_d = tempfile::tempdir().unwrap();
        std::fs::write(left_d.path().join("deploy.sh"), b"#!/bin/sh\necho hi\n").unwrap();

        let factory: Arc<dyn VfsFactory> = Arc::new(ConnVfsFactory::new());
        let engine = Arc::new(TransferEngine::new());
        let mut dual = DualPaneModel::new(
            factory,
            ConnectionRef::Local,
            left_d.path().to_string_lossy().into_owned(),
            ConnectionRef::Local,
            right_d.path().to_string_lossy().into_owned(),
            Arc::clone(&engine),
        );
        assert_eq!(dual.left.entries.len(), 1);
        dual.left.selected = Some(0);

        let id = dual.copy_to_opposite(PaneSide::Left, None).unwrap();
        for _ in 0..100 {
            if engine.progress(&id).unwrap().state == TransferState::Completed {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(engine.progress(&id).unwrap().state, TransferState::Completed);
        dual.refresh(PaneSide::Right);
        assert_eq!(dual.right.entries.len(), 1);

        let dst_file = right_d.path().join("deploy.sh").to_string_lossy().into_owned();
        dual.chmod(PaneSide::Right, &dst_file, 0o755).unwrap();
        assert_eq!(format_octal_mode(0o755), "0755");
        assert_eq!(parse_octal_mode("644"), Some(0o644));
        assert_eq!(parse_octal_mode("999"), None);
    }
}
