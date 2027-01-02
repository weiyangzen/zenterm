//! Layer-2 tab and per-tab layout persistence.
use crate::codec::{deep_json_col, json_col, to_json, version_col, version_param};
use crate::error::Result;
use crate::store::Store;
use crate::workspaces::{load_workspace, store_workspace};
use rusqlite::{Connection, OptionalExtension, Row, params};
use zenterm_core::{LayoutRecord, Tab, TabId, WorkspaceId};

macro_rules! select_tab {
    ($tail:literal) => {
        concat!(
            "SELECT id, workspace_id, kind, title, root_path, sort_order, meta, version FROM tabs ",
            $tail
        )
    };
}

fn row_to_tab(r: &Row<'_>) -> rusqlite::Result<Tab> {
    Ok(Tab {
        id: TabId::new(r.get::<_, String>(0)?),
        workspace_id: WorkspaceId::new(r.get::<_, String>(1)?),
        kind: json_col(r, 2)?,
        title: r.get(3)?,
        root_path: r.get(4)?,
        order: r.get(5)?,
        meta: json_col(r, 6)?,
        version: version_col(r, 7)?,
    })
}

fn load_tab(c: &Connection, id: &TabId) -> Result<Option<Tab>> {
    let mut st = c.prepare_cached(select_tab!("WHERE id = ?1"))?;
    Ok(st.query_row([id.as_str()], row_to_tab).optional()?)
}

impl Store {
    /// Insert or update a tab (bumps its stored version). The workspace must exist
    /// ([`crate::StoreError::MissingParent`] otherwise).
    pub fn put_tab(&self, t: &Tab) -> Result<()> {
        let kind = to_json("tab.kind", &t.kind)?;
        let meta = to_json("tab.meta", &t.meta)?;
        self.write(|tx| {
            tx.prepare_cached(
                "INSERT INTO tabs (id, workspace_id, kind, title, root_path, sort_order, meta, version)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8 + 1)
                 ON CONFLICT (id) DO UPDATE SET
                     workspace_id = excluded.workspace_id,
                     kind = excluded.kind,
                     title = excluded.title,
                     root_path = excluded.root_path,
                     sort_order = excluded.sort_order,
                     meta = excluded.meta,
                     version = max(tabs.version + 1, excluded.version)",
            )?
            .execute(params![
                t.id.as_str(),
                t.workspace_id.as_str(),
                kind,
                t.title,
                t.root_path,
                t.order,
                meta,
                version_param(t.version),
            ])?;
            Ok(())
        })
    }

    /// Bulk-insert or update many tabs in a single transaction (`PLT-018` / `MST-018`).
    pub fn put_tabs_batch(&self, tabs: &[Tab]) -> Result<()> {
        if tabs.is_empty() {
            return Ok(());
        }
        let encoded: Vec<(String, String)> = tabs
            .iter()
            .map(|t| Ok((to_json("tab.kind", &t.kind)?, to_json("tab.meta", &t.meta)?)))
            .collect::<Result<_>>()?;
        self.write(|tx| {
            let mut st = tx.prepare_cached(
                "INSERT INTO tabs (id, workspace_id, kind, title, root_path, sort_order, meta, version)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8 + 1)
                 ON CONFLICT (id) DO UPDATE SET
                     workspace_id = excluded.workspace_id,
                     kind = excluded.kind,
                     title = excluded.title,
                     root_path = excluded.root_path,
                     sort_order = excluded.sort_order,
                     meta = excluded.meta,
                     version = max(tabs.version + 1, excluded.version)",
            )?;
            for (t, (kind, meta)) in tabs.iter().zip(&encoded) {
                st.execute(params![
                    t.id.as_str(),
                    t.workspace_id.as_str(),
                    kind,
                    t.title,
                    t.root_path,
                    t.order,
                    meta,
                    version_param(t.version),
                ])?;
            }
            Ok(())
        })
    }

    /// Fetch a tab by id.
    pub fn get_tab(&self, id: &TabId) -> Result<Option<Tab>> {
        self.read(|c| load_tab(c, id))
    }

    /// Tabs of a workspace, ordered by `order` then id.
    pub fn list_tabs(&self, ws: &WorkspaceId) -> Result<Vec<Tab>> {
        self.read(|c| {
            let mut st = c.prepare_cached(select_tab!("WHERE workspace_id = ?1 ORDER BY sort_order, id"))?;
            let rows = st.query_map([ws.as_str()], row_to_tab)?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
    }

    /// Count tabs grouped by `workspace_id` in one indexed scan (`PLT-018`).
    pub fn count_tabs_by_workspace(&self) -> Result<std::collections::HashMap<WorkspaceId, usize>> {
        self.read(|c| {
            let mut st = c.prepare_cached("SELECT workspace_id, count(*) FROM tabs GROUP BY workspace_id")?;
            let mut rows = st.query([])?;
            let mut out = std::collections::HashMap::new();
            while let Some(r) = rows.next()? {
                let ws: String = r.get(0)?;
                let count: i64 = r.get(1)?;
                out.insert(WorkspaceId::new(ws), usize::try_from(count.max(0)).unwrap_or(0));
            }
            Ok(out)
        })
    }

    /// Update `sort_order` for many tabs in a single `IMMEDIATE` transaction (`PLT-018`).
    pub fn batch_update_tab_orders(&self, updates: &[(TabId, i64)]) -> Result<()> {
        if updates.is_empty() {
            return Ok(());
        }
        self.write(|tx| {
            let mut st =
                tx.prepare_cached("UPDATE tabs SET sort_order = ?1, version = version + 1 WHERE id = ?2")?;
            for (id, order) in updates {
                st.execute(params![order, id.as_str()])?;
            }
            Ok(())
        })
    }

    /// Atomically reassign `id` to `target_ws` in one SQLite write transaction, preserving
    /// its `TabId`, layout, blocks, and attached durable jobs. Returns `Ok(true)` if the tab
    /// exists (no-op if already in `target_ws`), `Ok(false)` if no such tab exists, or
    /// `Err(StoreError::MissingParent)` if `target_ws` does not exist.
    pub fn move_tab_to_workspace(&self, id: &TabId, target_ws: &WorkspaceId) -> Result<bool> {
        self.write(|tx| {
            let target_exists: Option<i64> = tx
                .prepare_cached("SELECT 1 FROM workspaces WHERE id = ?1")?
                .query_row([target_ws.as_str()], |r| r.get(0))
                .optional()?;
            if target_exists.is_none() {
                return Err(crate::StoreError::MissingParent);
            }
            let current_ws: Option<String> = tx
                .prepare_cached("SELECT workspace_id FROM tabs WHERE id = ?1")?
                .query_row([id.as_str()], |r| r.get(0))
                .optional()?;
            let Some(cur) = current_ws else {
                return Ok(false);
            };
            if cur == target_ws.as_str() {
                return Ok(true);
            }
            tx.prepare_cached("UPDATE tabs SET workspace_id = ?1, version = version + 1 WHERE id = ?2")?
                .execute(params![target_ws.as_str(), id.as_str()])?;
            Ok(true)
        })
    }

    /// Delete a tab; its layout and blocks cascade, its jobs are detached, and it
    /// is removed from the owning workspace's `tab_order` / `active_tab`.
    pub fn delete_tab(&self, id: &TabId) -> Result<()> {
        self.write(|tx| {
            let Some(tab) = load_tab(tx, id)? else {
                return Ok(());
            };
            tx.prepare_cached("DELETE FROM tabs WHERE id = ?1")?
                .execute([id.as_str()])?;
            if let Some(mut ws) = load_workspace(tx, &tab.workspace_id)? {
                let before = ws.tab_order.len();
                ws.tab_order.retain(|t| t != id);
                let was_active = ws.active_tab.as_ref() == Some(id);
                if was_active {
                    ws.active_tab = None;
                }
                if was_active || ws.tab_order.len() != before {
                    store_workspace(tx, &ws, ws.version)?;
                }
            }
            Ok(())
        })
    }

    /// Insert or replace the layout of a tab (bumps its stored version).
    pub fn put_layout(&self, l: &LayoutRecord) -> Result<()> {
        let tree = to_json("layout.tree", &l.tree)?;
        self.write(|tx| {
            tx.prepare_cached(
                "INSERT INTO layouts (tab_id, tree, version) VALUES (?1, ?2, ?3 + 1)
                 ON CONFLICT (tab_id) DO UPDATE SET
                     tree = excluded.tree,
                     version = max(layouts.version + 1, excluded.version)",
            )?
            .execute(params![l.tab_id.as_str(), tree, version_param(l.version)])?;
            Ok(())
        })
    }

    /// Fetch the layout of a tab.
    pub fn get_layout(&self, tab: &TabId) -> Result<Option<LayoutRecord>> {
        self.read(|c| {
            let mut st = c.prepare_cached("SELECT tab_id, tree, version FROM layouts WHERE tab_id = ?1")?;
            Ok(st
                .query_row([tab.as_str()], |r| {
                    Ok(LayoutRecord {
                        tab_id: TabId::new(r.get::<_, String>(0)?),
                        tree: deep_json_col(r, 1)?,
                        version: version_col(r, 2)?,
                    })
                })
                .optional()?)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::StoreError;
    use zenterm_core::{AccentToken, ConnectionRef, TabKind, Workspace};

    fn setup() -> (Store, Workspace) {
        let s = Store::open_in_memory().unwrap();
        let w = Workspace::new("/r", ConnectionRef::Local, AccentToken::Sage);
        s.put_workspace(&w).unwrap();
        (s, w)
    }

    #[test]
    fn tab_kinds_roundtrip() {
        let (s, w) = setup();
        let kinds = [
            TabKind::Main,
            TabKind::TermTab,
            TabKind::GitWorktree {
                name: "n".into(),
                branch: "feat/'x\"".into(),
                root: "/r/.zenterm-worktrees/n".into(),
            },
        ];
        for (i, k) in kinds.iter().enumerate() {
            let mut t = Tab::new(w.id.clone(), k.clone(), format!("t{i}"), "/r");
            t.order = 10 - i64::try_from(i).unwrap();
            t.meta.insert("i".into(), serde_json::json!(i));
            s.put_tab(&t).unwrap();
            let got = s.get_tab(&t.id).unwrap().unwrap();
            assert_eq!(got.kind, *k);
            assert_eq!(got.meta, t.meta);
            assert_eq!(got.version, 1);
        }
        let titles: Vec<_> = s.list_tabs(&w.id).unwrap().into_iter().map(|t| t.title).collect();
        assert_eq!(titles, vec!["t2", "t1", "t0"]);
    }

    #[test]
    fn tab_requires_workspace() {
        let s = Store::open_in_memory().unwrap();
        let t = Tab::new(WorkspaceId::new("ws-missing"), TabKind::Main, "m", "/r");
        assert!(matches!(s.put_tab(&t), Err(StoreError::MissingParent)));
        let l = LayoutRecord::new(TabId::new("tab-missing"), serde_json::Value::Null);
        assert!(matches!(s.put_layout(&l), Err(StoreError::MissingParent)));
    }

    #[test]
    fn delete_tab_cascades_and_scrubs_workspace() {
        let (s, mut w) = setup();
        let t = Tab::new(w.id.clone(), TabKind::TermTab, "t", "/r");
        let keep = Tab::new(w.id.clone(), TabKind::Main, "main", "/r");
        s.put_tab(&t).unwrap();
        s.put_tab(&keep).unwrap();
        w.tab_order = vec![keep.id.clone(), t.id.clone()];
        w.active_tab = Some(t.id.clone());
        s.put_workspace(&w).unwrap();
        s.put_layout(&LayoutRecord::new(t.id.clone(), serde_json::json!({"root": 1})))
            .unwrap();
        s.delete_tab(&t.id).unwrap();
        assert!(s.get_tab(&t.id).unwrap().is_none());
        assert!(s.get_layout(&t.id).unwrap().is_none());
        let w2 = s.get_workspace(&w.id).unwrap().unwrap();
        assert_eq!(w2.tab_order, vec![keep.id.clone()]);
        assert_eq!(w2.active_tab, None);
        assert_eq!(w2.version, 3);
        s.delete_tab(&t.id).unwrap();
    }

    #[test]
    fn layout_upsert_bumps_version() {
        let (s, w) = setup();
        let t = Tab::new(w.id.clone(), TabKind::Main, "m", "/r");
        s.put_tab(&t).unwrap();
        let mut l = LayoutRecord::new(t.id.clone(), serde_json::json!({"root": null}));
        s.put_layout(&l).unwrap();
        l.tree = serde_json::json!({"root": {"leaf": "blk-1"}});
        s.put_layout(&l).unwrap();
        let got = s.get_layout(&t.id).unwrap().unwrap();
        assert_eq!(got.tree, l.tree);
        assert_eq!(got.version, 2);
    }

    #[test]
    fn move_tab_to_workspace_preserves_layout_and_validates_target() {
        let (s, w1) = setup();
        let w2 = Workspace::new("/r2", ConnectionRef::Local, AccentToken::Cobalt);
        s.put_workspace(&w2).unwrap();
        let t = Tab::new(w1.id.clone(), TabKind::TermTab, "page-a", "/r");
        s.put_tab(&t).unwrap();
        let l = LayoutRecord::new(t.id.clone(), serde_json::json!({"root": {"leaf": "blk-1"}}));
        s.put_layout(&l).unwrap();

        assert!(matches!(
            s.move_tab_to_workspace(&t.id, &WorkspaceId::new("ws-missing")),
            Err(StoreError::MissingParent)
        ));
        assert!(s.move_tab_to_workspace(&t.id, &w2.id).unwrap());
        let got = s.get_tab(&t.id).unwrap().unwrap();
        assert_eq!(got.workspace_id, w2.id);
        assert_eq!(s.get_layout(&t.id).unwrap().unwrap().tree, l.tree);
    }
}
