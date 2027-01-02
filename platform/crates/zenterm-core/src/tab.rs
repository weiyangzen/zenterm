//! Layer-2 [`Tab`] and per-tab [`LayoutRecord`].
use crate::{MetaMap, TabId, TabKind, WorkspaceId, new_id};
use serde::{Deserialize, Serialize};

/// A Layer-2 tab inside a workspace.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tab {
    /// Tab id (`"tab-…"`).
    pub id: TabId,
    /// Owning Layer-1 workspace.
    pub workspace_id: WorkspaceId,
    /// `Main`, `TermTab` or `GitWorktree { name, branch, root }`.
    pub kind: TabKind,
    /// Display title.
    pub title: String,
    /// Root directory of the tab (workspace root, or the worktree root).
    pub root_path: String,
    /// Sort key within the workspace (ascending).
    pub order: i64,
    /// Free-form metadata.
    pub meta: MetaMap,
    /// Store-managed record version (bumped on every write).
    pub version: u64,
}

impl Tab {
    /// A new tab with a fresh id and default state.
    pub fn new(
        workspace_id: WorkspaceId,
        kind: TabKind,
        title: impl Into<String>,
        root_path: impl Into<String>,
    ) -> Self {
        Self {
            id: TabId::new(new_id(TabId::PREFIX)),
            workspace_id,
            kind,
            title: title.into(),
            root_path: root_path.into(),
            order: 0,
            meta: MetaMap::new(),
            version: 0,
        }
    }

    /// `true` for the workspace's `Main` tab.
    pub fn is_main(&self) -> bool {
        matches!(self.kind, TabKind::Main)
    }

    /// Git branch of a `GitWorktree` tab.
    pub fn branch(&self) -> Option<&str> {
        match &self.kind {
            TabKind::GitWorktree { branch, .. } => Some(branch),
            _ => None,
        }
    }

    /// Worktree root of a `GitWorktree` tab.
    pub fn worktree_root(&self) -> Option<&str> {
        match &self.kind {
            TabKind::GitWorktree { root, .. } => Some(root),
            _ => None,
        }
    }

    /// Whether this Layer-2 PAGE is pinned to the front of its TAB (`PLT-020`).
    pub fn is_pinned(&self) -> bool {
        self.meta
            .get(crate::PINNED_META_KEY)
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false)
    }

    /// Set or clear the pinned state of any Layer-2 PAGE (first PAGE behaves like any other).
    pub fn set_pinned(&mut self, pinned: bool) {
        if pinned {
            self.meta
                .insert(crate::PINNED_META_KEY.into(), serde_json::Value::Bool(true));
        } else {
            self.meta.remove(crate::PINNED_META_KEY);
        }
    }
}

/// The persisted tiling tree of one tab. The `tree` JSON is owned and validated by `zenterm-layout`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LayoutRecord {
    /// The tab this layout belongs to (one layout per tab).
    pub tab_id: TabId,
    /// Opaque layout state.
    pub tree: serde_json::Value,
    /// Store-managed record version (bumped on every write).
    pub version: u64,
}

impl LayoutRecord {
    /// A new layout record for `tab_id`.
    pub fn new(tab_id: TabId, tree: serde_json::Value) -> Self {
        Self {
            tab_id,
            tree,
            version: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worktree_accessors() {
        let ws = WorkspaceId::new("ws-1");
        let main = Tab::new(ws.clone(), TabKind::Main, "main", "/r");
        assert!(main.is_main() && main.branch().is_none() && main.worktree_root().is_none());
        assert!(main.id.as_str().starts_with("tab-"));
        let wt = Tab::new(
            ws,
            TabKind::GitWorktree {
                name: "feat".into(),
                branch: "feat/x".into(),
                root: "/r/.zenterm-worktrees/feat".into(),
            },
            "feat",
            "/r/.zenterm-worktrees/feat",
        );
        assert!(!wt.is_main());
        assert_eq!(wt.branch(), Some("feat/x"));
        assert_eq!(wt.worktree_root(), Some("/r/.zenterm-worktrees/feat"));
    }

    #[test]
    fn tab_pin_accessor_works_for_all_pages() {
        let ws = WorkspaceId::new("ws-1");
        let mut main = Tab::new(ws.clone(), TabKind::Main, "main", "/r");
        assert!(!main.is_pinned());
        main.set_pinned(true);
        assert!(main.is_pinned(), "first page can be pinned just like any other page");
        main.set_pinned(false);
        assert!(!main.is_pinned());
        let mut t = Tab::new(ws, TabKind::TermTab, "t", "/r");
        assert!(!t.is_pinned());
        t.set_pinned(true);
        assert!(t.is_pinned());
        t.set_pinned(false);
        assert!(!t.is_pinned());
        assert!(!t.meta.contains_key(crate::PINNED_META_KEY));
    }

    #[test]
    fn kind_serializes_tagged() {
        let t = Tab::new(WorkspaceId::new("ws-1"), TabKind::TermTab, "t", "/r");
        let v = serde_json::to_value(&t).unwrap();
        assert_eq!(v["kind"], serde_json::json!({"kind": "term_tab"}));
        let back: Tab = serde_json::from_value(v).unwrap();
        assert_eq!(back, t);
    }
}
