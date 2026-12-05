//! Contained, trash-first mutations on entries of the current directory.
//!
//! Every operation takes a single entry *name* (no `/`, `.`/`..`, NUL or control
//! characters) relative to the current location. Local operations additionally run through
//! a [`LocalVfs::contained`] rooted at the current directory, so symlinks can never redirect
//! a create/rename/remove outside it. Deletion goes to the OS trash first; permanent
//! deletion is a separate, explicit call (remote backends without a trash report
//! [`FsError::Unsupported`] from [`FilesModel::trash`], letting the UI ask for confirmation).
use crate::model::FilesModel;
use crate::path::join_name;
use std::path::Path;
use std::sync::Arc;
use zenterm_fs::{FsError, LocalVfs, Vfs};

impl FilesModel {
    /// The filesystem used for mutations in the current directory.
    fn mutation_vfs(&mut self) -> Result<Arc<dyn Vfs>, FsError> {
        let (conn, dir) = self.location();
        if conn.is_local() {
            Ok(Arc::new(LocalVfs::contained(Path::new(&dir))?))
        } else {
            self.vfs_for(&conn)
        }
    }

    fn child(&self, name: &str) -> Result<String, FsError> {
        join_name(&self.location().1, name)
    }

    /// Run a mutation, then re-list the directory.
    fn mutate<T>(&mut self, op: impl FnOnce(&dyn Vfs) -> Result<T, FsError>) -> Result<T, FsError> {
        let vfs = self.mutation_vfs()?;
        let out = op(vfs.as_ref())?;
        let _ = self.reload();
        Ok(out)
    }

    /// Create directory `name` in the current directory; returns its path.
    pub fn create_dir(&mut self, name: &str) -> Result<String, FsError> {
        let path = self.child(name)?;
        self.mutate(|v| v.mkdir(&path))?;
        Ok(path)
    }

    /// Create an empty file `name` (refusing to replace an existing entry); returns its path.
    pub fn create_file(&mut self, name: &str) -> Result<String, FsError> {
        let path = self.child(name)?;
        self.mutate(|v| match v.stat(&path) {
            Ok(_) => Err(FsError::Io("already exists".into())),
            Err(FsError::NotFound) => v.write_file_atomic(&path, b"", None).map(|_| ()),
            Err(e) => Err(e),
        })?;
        Ok(path)
    }

    /// Rename entry `name` to `new_name` (never clobbers); returns the new path.
    pub fn rename_entry(&mut self, name: &str, new_name: &str) -> Result<String, FsError> {
        let from = self.child(name)?;
        let to = self.child(new_name)?;
        self.mutate(|v| v.rename(&from, &to))?;
        Ok(to)
    }

    /// Move entry `name` to the OS trash.
    pub fn trash(&mut self, name: &str) -> Result<(), FsError> {
        let path = self.child(name)?;
        self.mutate(|v| v.remove(&path, true))
    }

    /// Permanently delete entry `name` (directories recursively, never following symlinks).
    /// Callers must confirm with the user first.
    pub fn delete_permanently(&mut self, name: &str) -> Result<(), FsError> {
        let path = self.child(name)?;
        self.mutate(|v| v.remove(&path, false))
    }
}
