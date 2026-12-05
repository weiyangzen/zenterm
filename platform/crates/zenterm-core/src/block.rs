//! [`Block`] panes and [`Job`] processes.
use crate::{BlockId, ConnectionRef, MetaMap, TabId, new_id};
use serde::{Deserialize, Serialize};

/// One pane inside a tab (terminal, files explorer, preview, …).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Block {
    /// Block id (`"blk-…"`).
    pub id: BlockId,
    /// Owning tab.
    pub tab_id: TabId,
    /// View kind (see `zenterm_view_api::view_kind`).
    pub view: String,
    /// Where the block's process or path lives.
    pub connection: ConnectionRef,
    /// Last known working directory.
    pub cwd: Option<String>,
    /// Free-form metadata.
    pub meta: MetaMap,
    /// Store-managed record version (bumped on every write).
    pub version: u64,
}

impl Block {
    /// A new local block of view kind `view` in `tab_id`.
    pub fn new(tab_id: TabId, view: &str) -> Self {
        Self {
            id: BlockId::new(new_id(BlockId::PREFIX)),
            tab_id,
            view: view.to_owned(),
            connection: ConnectionRef::Local,
            cwd: None,
            meta: MetaMap::new(),
            version: 0,
        }
    }
}

/// Lifecycle state of a [`Job`]. Serialized with an internal `"kind"` tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum JobStatus {
    /// Attached to a live block.
    Running,
    /// Still running, but no block is attached.
    Detached,
    /// Finished with an exit code.
    Exited {
        /// Process exit code.
        code: i32,
    },
}

/// A process launched for (or detached from) a block.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Job {
    /// Job id (`"job-…"`).
    pub id: String,
    /// The attached block, if any.
    pub block_id: Option<BlockId>,
    /// argv (never a shell string).
    pub cmd: Vec<String>,
    /// Working directory at launch.
    pub cwd: String,
    /// Where the job runs.
    pub connection: ConnectionRef,
    /// Lifecycle state.
    pub status: JobStatus,
    /// Creation time, ms since the Unix epoch.
    pub created_ms: i64,
    /// Free-form metadata.
    pub meta: MetaMap,
    /// Store-managed record version (bumped on every write).
    pub version: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_defaults() {
        let b = Block::new(TabId::new("tab-1"), "term");
        assert!(b.id.as_str().starts_with("blk-"));
        assert_eq!(b.view, "term");
        assert!(b.connection.is_local() && b.cwd.is_none());
    }

    #[test]
    fn job_status_tagging() {
        assert_eq!(
            serde_json::to_value(JobStatus::Exited { code: -1 }).unwrap(),
            serde_json::json!({"kind": "exited", "code": -1})
        );
        assert_eq!(
            serde_json::to_value(JobStatus::Detached).unwrap(),
            serde_json::json!({"kind": "detached"})
        );
        for s in [
            JobStatus::Running,
            JobStatus::Detached,
            JobStatus::Exited { code: 3 },
        ] {
            let back: JobStatus = serde_json::from_value(serde_json::to_value(s).unwrap()).unwrap();
            assert_eq!(back, s);
        }
    }
}
