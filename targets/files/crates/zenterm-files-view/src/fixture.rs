//! In-memory [`Vfs`] for tests, demos and golden scenes: deterministic content, fixed
//! mtimes, never touches the user's disk or home directory.
use parking_lot::RwLock;
use std::collections::BTreeMap;
use std::sync::Arc;
use zenterm_files_model::VfsFactory;
use zenterm_fs::{DirEntry, FileStat, FsError, Vfs};
use zenterm_view_api::ConnectionRef;

#[derive(Clone, Debug)]
enum Node {
    Dir {
        modified_ms: i64,
    },
    File {
        data: Vec<u8>,
        size: u64,
        modified_ms: i64,
        readonly: bool,
    },
}

/// A tiny in-memory POSIX tree (absolute paths, no symlinks).
#[derive(Debug, Default)]
pub struct MemVfs {
    nodes: RwLock<BTreeMap<String, Node>>,
}

fn parent_of(path: &str) -> Option<&str> {
    match path.rfind('/') {
        Some(0) if path.len() > 1 => Some("/"),
        Some(0) | None => None,
        Some(i) => Some(&path[..i]),
    }
}

fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

impl MemVfs {
    /// Empty tree containing only `/`.
    pub fn new() -> Arc<Self> {
        let v = Self::default();
        v.nodes.write().insert("/".into(), Node::Dir { modified_ms: 0 });
        Arc::new(v)
    }

    fn ensure_parents(nodes: &mut BTreeMap<String, Node>, path: &str, mtime: i64) {
        let mut cur = parent_of(path);
        while let Some(p) = cur {
            nodes
                .entry(p.to_string())
                .or_insert(Node::Dir { modified_ms: mtime });
            cur = parent_of(p);
        }
    }

    /// Add a directory (and its parents).
    pub fn add_dir(&self, path: &str, modified_ms: i64) {
        let mut n = self.nodes.write();
        Self::ensure_parents(&mut n, path, modified_ms);
        n.insert(path.to_string(), Node::Dir { modified_ms });
    }

    /// Add a file (and its parent directories).
    pub fn add_file(&self, path: &str, data: impl Into<Vec<u8>>, modified_ms: i64) {
        let mut n = self.nodes.write();
        Self::ensure_parents(&mut n, path, modified_ms);
        let data = data.into();
        n.insert(
            path.to_string(),
            Node::File {
                size: data.len() as u64,
                data,
                modified_ms,
                readonly: false,
            },
        );
    }

    /// Add a content-less file that reports `size` bytes (huge listings in tests/demos).
    pub fn add_sized_file(&self, path: &str, size: u64, modified_ms: i64) {
        let mut n = self.nodes.write();
        Self::ensure_parents(&mut n, path, modified_ms);
        n.insert(
            path.to_string(),
            Node::File {
                data: Vec::new(),
                size,
                modified_ms,
                readonly: false,
            },
        );
    }

    /// Current bytes of a file (tests).
    pub fn contents(&self, path: &str) -> Option<Vec<u8>> {
        match self.nodes.read().get(path) {
            Some(Node::File { data, .. }) => Some(data.clone()),
            _ => None,
        }
    }

    fn stat_node(path: &str, node: &Node) -> FileStat {
        match node {
            Node::Dir { modified_ms } => FileStat {
                path: path.into(),
                is_dir: true,
                is_symlink: false,
                size: 0,
                modified_ms: Some(*modified_ms),
                readonly: false,
            },
            Node::File {
                size,
                modified_ms,
                readonly,
                ..
            } => FileStat {
                path: path.into(),
                is_dir: false,
                is_symlink: false,
                size: *size,
                modified_ms: Some(*modified_ms),
                readonly: *readonly,
            },
        }
    }
}

impl Vfs for MemVfs {
    fn connection(&self) -> ConnectionRef {
        ConnectionRef::Local
    }

    fn stat(&self, path: &str) -> Result<FileStat, FsError> {
        let n = self.nodes.read();
        n.get(path)
            .map(|node| Self::stat_node(path, node))
            .ok_or(FsError::NotFound)
    }

    fn read_dir(&self, path: &str) -> Result<Vec<DirEntry>, FsError> {
        let n = self.nodes.read();
        match n.get(path) {
            Some(Node::Dir { .. }) => {}
            Some(_) => return Err(FsError::Io("not a directory".into())),
            None => return Err(FsError::NotFound),
        }
        let prefix = if path == "/" {
            "/".to_string()
        } else {
            format!("{path}/")
        };
        let out = n
            .range(prefix.clone()..)
            .take_while(|(k, _)| k.starts_with(&prefix))
            .filter(|(k, _)| k.len() > prefix.len() && !k[prefix.len()..].contains('/'))
            .map(|(k, node)| {
                let st = Self::stat_node(k, node);
                let name = name_of(k).to_string();
                DirEntry {
                    hidden: name.starts_with('.'),
                    name,
                    path: k.clone(),
                    is_dir: st.is_dir,
                    is_symlink: false,
                    size: st.size,
                    modified_ms: st.modified_ms,
                    mode: if st.is_dir { 0o040_755 } else { 0o100_644 },
                }
            })
            .collect();
        Ok(out)
    }

    fn read_file(&self, path: &str, max_bytes: u64) -> Result<Vec<u8>, FsError> {
        match self.nodes.read().get(path) {
            Some(Node::File { data, .. }) if data.len() as u64 > max_bytes => Err(FsError::TooLarge),
            Some(Node::File { data, .. }) => Ok(data.clone()),
            Some(Node::Dir { .. }) => Err(FsError::Io("is a directory".into())),
            None => Err(FsError::NotFound),
        }
    }

    fn write_file_atomic(
        &self,
        path: &str,
        data: &[u8],
        expected_modified_ms: Option<i64>,
    ) -> Result<FileStat, FsError> {
        let mut n = self.nodes.write();
        let mtime = match n.get(path) {
            Some(Node::File { readonly: true, .. }) => return Err(FsError::ReadOnly),
            Some(Node::File { modified_ms, .. }) => {
                if let Some(exp) = expected_modified_ms
                    && *modified_ms > exp
                {
                    return Err(FsError::Conflict);
                }
                modified_ms + 1
            }
            Some(Node::Dir { .. }) => return Err(FsError::Io("is a directory".into())),
            None => 1,
        };
        let node = Node::File {
            data: data.to_vec(),
            size: data.len() as u64,
            modified_ms: mtime,
            readonly: false,
        };
        let st = Self::stat_node(path, &node);
        n.insert(path.to_string(), node);
        Ok(st)
    }

    fn rename(&self, from: &str, to: &str) -> Result<(), FsError> {
        let mut n = self.nodes.write();
        if n.contains_key(to) {
            return Err(FsError::Io("destination exists".into()));
        }
        let node = n.remove(from).ok_or(FsError::NotFound)?;
        n.insert(to.to_string(), node);
        Ok(())
    }

    fn remove(&self, path: &str, _to_trash: bool) -> Result<(), FsError> {
        let mut n = self.nodes.write();
        let prefix = format!("{path}/");
        n.retain(|k, _| k != path && !k.starts_with(&prefix));
        Ok(())
    }

    fn mkdir(&self, path: &str) -> Result<(), FsError> {
        let mut n = self.nodes.write();
        if n.contains_key(path) {
            return Err(FsError::Io("exists".into()));
        }
        n.insert(path.to_string(), Node::Dir { modified_ms: 0 });
        Ok(())
    }

    fn realpath(&self, path: &str) -> Result<String, FsError> {
        self.stat(path).map(|_| path.to_string())
    }
}

/// A [`VfsFactory`] that serves one filesystem for the local connection.
pub struct SingleVfs(pub Arc<dyn Vfs>);

impl VfsFactory for SingleVfs {
    fn vfs_for(&self, conn: &ConnectionRef) -> Result<Arc<dyn Vfs>, FsError> {
        if *conn == self.0.connection() {
            Ok(Arc::clone(&self.0))
        } else {
            Err(FsError::Unsupported)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mem_vfs_lists_reads_and_writes() {
        let v = MemVfs::new();
        v.add_file("/p/src/main.rs", "fn main() {}", 10);
        v.add_file("/p/.env", "X=1", 10);
        let names: Vec<_> = v.read_dir("/p").unwrap().into_iter().map(|e| e.name).collect();
        assert_eq!(names, [".env", "src"]);
        assert!(v.read_dir("/p/src").unwrap()[0].size == 12);
        assert_eq!(
            v.write_file_atomic("/p/.env", b"Y", Some(5)),
            Err(FsError::Conflict)
        );
        v.write_file_atomic("/p/.env", b"Y", Some(10)).unwrap();
        assert_eq!(v.contents("/p/.env").unwrap(), b"Y");
        assert_eq!(v.read_file("/p/src/main.rs", 3), Err(FsError::TooLarge));
        assert_eq!(v.read_dir("/nope"), Err(FsError::NotFound));
    }
}
