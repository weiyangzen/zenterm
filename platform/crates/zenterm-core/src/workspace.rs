//! The singleton [`Window`] and Layer-1 [`Workspace`] records.
use crate::{AccentToken, ConnectionRef, MetaMap, TabId, WorkspaceId, new_id, now_ms};
use serde::{Deserialize, Serialize};

/// The singleton application window: Layer-1 strip order and the active workspace.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Window {
    /// Window id (`"win-…"`).
    pub id: String,
    /// Left-to-right order of the Layer-1 workspace strip.
    pub workspace_order: Vec<WorkspaceId>,
    /// The workspace currently shown, if any.
    pub active_workspace: Option<WorkspaceId>,
    /// Store-managed record version (bumped on every write).
    pub version: u64,
}

impl Window {
    /// A fresh, empty window with a newly generated id.
    pub fn new() -> Self {
        Self {
            id: new_id("win"),
            workspace_order: Vec::new(),
            active_workspace: None,
            version: 0,
        }
    }
}

impl Default for Window {
    fn default() -> Self {
        Self::new()
    }
}

/// A Layer-1 workspace: one project folder (local or remote) in the workspace strip.
///
/// A workspace is identified for de-duplication by its canonical
/// `(connection, root_path)` pair; opening the same folder twice selects the
/// existing workspace instead of creating a second one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Workspace {
    /// Workspace id (`"ws-…"`).
    pub id: WorkspaceId,
    /// Canonical absolute root path (resolved by the caller, e.g. `realpath`).
    pub root_path: String,
    /// Where the root lives.
    pub connection: ConnectionRef,
    /// Optional user-chosen display name (defaults to the folder name in chrome).
    pub display_alias: Option<String>,
    /// Accent colour token of the workspace chip.
    pub accent: AccentToken,
    /// Sort key within the workspace strip (ascending).
    pub order: i64,
    /// Order of this workspace's Layer-2 tabs.
    pub tab_order: Vec<TabId>,
    /// The active Layer-2 tab, if any.
    pub active_tab: Option<TabId>,
    /// Unseen-activity counter shown as a badge.
    pub attention: u32,
    /// Free-form metadata.
    pub meta: MetaMap,
    /// Creation time, ms since the Unix epoch.
    pub created_ms: i64,
    /// Store-managed record version (bumped on every write).
    pub version: u64,
}

impl Workspace {
    /// A new workspace rooted at `root_path` with a fresh id and default state.
    ///
    /// `root_path` must already be canonical; this constructor does not touch the filesystem.
    pub fn new(root_path: impl Into<String>, connection: ConnectionRef, accent: AccentToken) -> Self {
        Self {
            id: WorkspaceId::new(new_id(WorkspaceId::PREFIX)),
            root_path: root_path.into(),
            connection,
            display_alias: None,
            accent,
            order: 0,
            tab_order: Vec::new(),
            active_tab: None,
            attention: 0,
            meta: MetaMap::new(),
            created_ms: now_ms(),
            version: 0,
        }
    }

    /// The label chrome shows: the alias if set, else the last path segment, else the root.
    pub fn display_name(&self) -> &str {
        if let Some(alias) = self.display_alias.as_deref().filter(|a| !a.trim().is_empty()) {
            return alias;
        }
        self.root_path
            .trim_end_matches(['/', '\\'])
            .rsplit(['/', '\\'])
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.root_path)
    }

    /// Whether this Layer-1 workspace TAB is pinned to the front tier (`PLT-020`).
    pub fn is_pinned(&self) -> bool {
        self.meta
            .get(crate::PINNED_META_KEY)
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false)
    }

    /// Set or clear the pinned state of this Layer-1 workspace TAB (`PLT-020`).
    pub fn set_pinned(&mut self, pinned: bool) {
        if pinned {
            self.meta
                .insert(crate::PINNED_META_KEY.into(), serde_json::Value::Bool(true));
        } else {
            self.meta.remove(crate::PINNED_META_KEY);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_pinned_accessor() {
        let mut w = Workspace::new("/Users/x/proj", ConnectionRef::Local, AccentToken::Sage);
        assert!(!w.is_pinned());
        w.set_pinned(true);
        assert!(w.is_pinned());
        assert_eq!(w.meta.get(crate::PINNED_META_KEY), Some(&serde_json::json!(true)));
        w.set_pinned(false);
        assert!(!w.is_pinned());
        assert!(!w.meta.contains_key(crate::PINNED_META_KEY));
    }

    #[test]
    fn new_workspace_defaults() {
        let w = Workspace::new("/Users/x/proj", ConnectionRef::Local, AccentToken::Sage);
        assert!(w.id.as_str().starts_with("ws-"));
        assert_eq!(w.root_path, "/Users/x/proj");
        assert_eq!(w.order, 0);
        assert_eq!(w.version, 0);
        assert!(w.tab_order.is_empty() && w.active_tab.is_none() && w.meta.is_empty());
        assert!(w.created_ms > 0);
    }

    #[test]
    fn display_name_prefers_alias_then_basename() {
        let mut w = Workspace::new("/Users/x/proj/", ConnectionRef::Local, AccentToken::Teal);
        assert_eq!(w.display_name(), "proj");
        w.display_alias = Some("  ".into());
        assert_eq!(w.display_name(), "proj");
        w.display_alias = Some("Zen".into());
        assert_eq!(w.display_name(), "Zen");
        let root = Workspace::new("/", ConnectionRef::Local, AccentToken::Teal);
        assert_eq!(root.display_name(), "/");
    }

    #[test]
    fn serde_roundtrip() {
        let mut w = Workspace::new("/p", "ssh://a@h:22".parse().unwrap(), AccentToken::Coral);
        w.meta.insert("k".into(), serde_json::json!([1, "two"]));
        w.tab_order = vec![TabId::new("tab-1")];
        let back: Workspace = serde_json::from_str(&serde_json::to_string(&w).unwrap()).unwrap();
        assert_eq!(back, w);
        let win = Window::new();
        assert!(win.id.starts_with("win-"));
        let back: Window = serde_json::from_value(serde_json::to_value(&win).unwrap()).unwrap();
        assert_eq!(back, win);
    }
}
