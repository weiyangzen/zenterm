//! Layer-1 workspace persistence.
use crate::codec::{json_col, name_col, to_json, to_name, version_col, version_param};
use crate::error::{Result, StoreError};
use crate::store::{Store, forget_workspace_in_window};
use rusqlite::{Connection, OptionalExtension, Row, params};
use zenterm_core::{ConnectionRef, TabId, Workspace, WorkspaceId};

macro_rules! select_workspace {
    ($tail:literal) => {
        concat!(
            "SELECT id, root_path, connection, display_alias, accent, sort_order, tab_order, \
             active_tab, attention, meta, created_ms, version FROM workspaces ",
            $tail
        )
    };
}

fn row_to_workspace(r: &Row<'_>) -> rusqlite::Result<Workspace> {
    Ok(Workspace {
        id: WorkspaceId::new(r.get::<_, String>(0)?),
        root_path: r.get(1)?,
        connection: json_col(r, 2)?,
        display_alias: r.get(3)?,
        accent: name_col(r, 4)?,
        order: r.get(5)?,
        tab_order: json_col(r, 6)?,
        active_tab: r.get::<_, Option<String>>(7)?.map(TabId::new),
        attention: r.get(8)?,
        meta: json_col(r, 9)?,
        created_ms: r.get(10)?,
        version: version_col(r, 11)?,
    })
}

pub(crate) fn load_workspace(c: &Connection, id: &WorkspaceId) -> Result<Option<Workspace>> {
    let mut st = c.prepare_cached(select_workspace!("WHERE id = ?1"))?;
    Ok(st.query_row([id.as_str()], row_to_workspace).optional()?)
}

fn stored_version(c: &Connection, id: &WorkspaceId) -> Result<Option<u64>> {
    let mut st = c.prepare_cached("SELECT version FROM workspaces WHERE id = ?1")?;
    Ok(st.query_row([id.as_str()], |r| version_col(r, 0)).optional()?)
}

/// Upsert `w`, enforcing one workspace per canonical root. Returns the new stored version.
pub(crate) fn store_workspace(c: &Connection, w: &Workspace, base_version: u64) -> Result<u64> {
    let connection = to_json("workspace.connection", &w.connection)?;
    let mut dup =
        c.prepare_cached("SELECT id FROM workspaces WHERE connection = ?1 AND root_path = ?2 AND id <> ?3")?;
    if let Some(existing) = dup
        .query_row(params![connection, w.root_path, w.id.as_str()], |r| {
            r.get::<_, String>(0)
        })
        .optional()?
    {
        return Err(StoreError::DuplicateRoot {
            connection: w.connection.clone(),
            root: w.root_path.clone(),
            existing: WorkspaceId::new(existing),
        });
    }
    let mut st = c.prepare_cached(
        "INSERT INTO workspaces (id, root_path, connection, display_alias, accent, sort_order,
                                 tab_order, active_tab, attention, meta, created_ms, version)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12 + 1)
         ON CONFLICT (id) DO UPDATE SET
             root_path = excluded.root_path,
             connection = excluded.connection,
             display_alias = excluded.display_alias,
             accent = excluded.accent,
             sort_order = excluded.sort_order,
             tab_order = excluded.tab_order,
             active_tab = excluded.active_tab,
             attention = excluded.attention,
             meta = excluded.meta,
             created_ms = excluded.created_ms,
             version = max(workspaces.version + 1, excluded.version)
         RETURNING version",
    )?;
    let v = st.query_row(
        params![
            w.id.as_str(),
            w.root_path,
            connection,
            w.display_alias,
            to_name("workspace.accent", &w.accent)?,
            w.order,
            to_json("workspace.tab_order", &w.tab_order)?,
            w.active_tab.as_ref().map(TabId::as_str),
            w.attention,
            to_json("workspace.meta", &w.meta)?,
            w.created_ms,
            version_param(base_version),
        ],
        |r| version_col(r, 0),
    )?;
    Ok(v)
}

impl Store {
    /// Insert or update a workspace; the stored version is bumped on every put.
    ///
    /// Fails with [`StoreError::DuplicateRoot`] if a *different* workspace already
    /// owns the same canonical `(connection, root_path)`.
    pub fn put_workspace(&self, w: &Workspace) -> Result<()> {
        self.write(|tx| store_workspace(tx, w, w.version).map(drop))
    }

    /// Optimistic-concurrency put: succeeds only if the stored version equals
    /// `expected` (`0` = the workspace must not exist yet). Returns the new version.
    pub fn put_workspace_if_version(&self, w: &Workspace, expected: u64) -> Result<u64> {
        self.write(|tx| {
            let found = stored_version(tx, &w.id)?;
            if found.unwrap_or(0) != expected {
                return Err(StoreError::VersionConflict { expected, found });
            }
            store_workspace(tx, w, expected)
        })
    }

    /// Fetch a workspace by id.
    pub fn get_workspace(&self, id: &WorkspaceId) -> Result<Option<Workspace>> {
        self.read(|c| load_workspace(c, id))
    }

    /// Find the workspace owning the canonical `root` on `conn` (Layer-1 de-duplication).
    pub fn find_workspace_by_root(&self, conn: &ConnectionRef, root: &str) -> Result<Option<Workspace>> {
        let connection = to_json("workspace.connection", conn)?;
        self.read(|c| {
            let mut st = c.prepare_cached(select_workspace!("WHERE connection = ?1 AND root_path = ?2"))?;
            Ok(st
                .query_row(params![connection, root], row_to_workspace)
                .optional()?)
        })
    }

    /// All workspaces in strip order (`order`, then creation time, then id).
    pub fn list_workspaces(&self) -> Result<Vec<Workspace>> {
        self.read(|c| {
            let mut st = c.prepare_cached(select_workspace!("ORDER BY sort_order, created_ms, id"))?;
            let rows = st.query_map([], row_to_workspace)?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
    }

    /// Delete a workspace; its tabs, layouts and blocks cascade, its jobs are
    /// detached, and it is removed from the window's order / active slot.
    pub fn delete_workspace(&self, id: &WorkspaceId) -> Result<()> {
        self.write(|tx| {
            tx.prepare_cached("DELETE FROM workspaces WHERE id = ?1")?
                .execute([id.as_str()])?;
            forget_workspace_in_window(tx, id)
        })
    }

    /// Update `sort_order` for many workspaces in a single `IMMEDIATE` transaction (`PLT-018`).
    pub fn batch_update_workspace_orders(&self, updates: &[(WorkspaceId, i64)]) -> Result<()> {
        if updates.is_empty() {
            return Ok(());
        }
        self.write(|tx| {
            let mut st = tx.prepare_cached(
                "UPDATE workspaces SET sort_order = ?1, version = version + 1 WHERE id = ?2",
            )?;
            for (id, order) in updates {
                st.execute(params![order, id.as_str()])?;
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zenterm_core::AccentToken;

    fn ws(root: &str) -> Workspace {
        Workspace::new(root, ConnectionRef::Local, AccentToken::Amber)
    }

    #[test]
    fn roundtrip_all_fields() {
        let s = Store::open_in_memory().unwrap();
        let mut w = Workspace::new("/r", "ssh://me@box:2222".parse().unwrap(), AccentToken::Orchid);
        w.display_alias = Some("Box".into());
        w.order = -4;
        w.tab_order = vec![TabId::new("tab-a"), TabId::new("tab-b")];
        w.active_tab = Some(TabId::new("tab-b"));
        w.attention = u32::MAX;
        w.meta
            .insert("n".into(), serde_json::json!({"x": [1.5, null, true]}));
        s.put_workspace(&w).unwrap();
        let mut got = s.get_workspace(&w.id).unwrap().unwrap();
        assert_eq!(got.version, 1);
        got.version = w.version;
        assert_eq!(got, w);
    }

    #[test]
    fn version_bumps_monotonically() {
        let s = Store::open_in_memory().unwrap();
        let w = ws("/v");
        for expect in 1..=3 {
            s.put_workspace(&w).unwrap();
            assert_eq!(s.get_workspace(&w.id).unwrap().unwrap().version, expect);
        }
        // A caller holding a newer version never moves the stored version backwards.
        let mut ahead = w.clone();
        ahead.version = 10;
        s.put_workspace(&ahead).unwrap();
        assert_eq!(s.get_workspace(&w.id).unwrap().unwrap().version, 11);
    }

    #[test]
    fn put_if_version_detects_conflicts() {
        let s = Store::open_in_memory().unwrap();
        let w = ws("/c");
        assert_eq!(s.put_workspace_if_version(&w, 0).unwrap(), 1);
        assert!(matches!(
            s.put_workspace_if_version(&w, 0),
            Err(StoreError::VersionConflict {
                expected: 0,
                found: Some(1)
            })
        ));
        assert_eq!(s.put_workspace_if_version(&w, 1).unwrap(), 2);
        let other = ws("/d");
        assert!(matches!(
            s.put_workspace_if_version(&other, 5),
            Err(StoreError::VersionConflict {
                expected: 5,
                found: None
            })
        ));
        assert!(s.get_workspace(&other.id).unwrap().is_none());
    }

    #[test]
    fn one_workspace_per_root_and_connection() {
        let s = Store::open_in_memory().unwrap();
        let a = ws("/same");
        s.put_workspace(&a).unwrap();
        let b = ws("/same");
        match s.put_workspace(&b) {
            Err(StoreError::DuplicateRoot { existing, .. }) => assert_eq!(existing, a.id),
            other => panic!("expected DuplicateRoot, got {other:?}"),
        }
        let remote = Workspace::new("/same", "ssh://box".parse().unwrap(), AccentToken::Sage);
        s.put_workspace(&remote).unwrap();
        let found = s
            .find_workspace_by_root(&"ssh://box".parse().unwrap(), "/same")
            .unwrap();
        assert_eq!(found.unwrap().id, remote.id);
        // Re-putting the owner itself is fine.
        s.put_workspace(&a).unwrap();
    }

    #[test]
    fn list_orders_by_order_then_creation() {
        let s = Store::open_in_memory().unwrap();
        let mut a = ws("/a");
        a.order = 2;
        let mut b = ws("/b");
        b.order = 1;
        b.created_ms = 20;
        let mut c = ws("/c");
        c.order = 1;
        c.created_ms = 10;
        for w in [&a, &b, &c] {
            s.put_workspace(w).unwrap();
        }
        let ids: Vec<_> = s.list_workspaces().unwrap().into_iter().map(|w| w.id).collect();
        assert_eq!(ids, vec![c.id, b.id, a.id]);
    }

    #[test]
    fn delete_scrubs_window() {
        let s = Store::open_in_memory().unwrap();
        let (a, b) = (ws("/a"), ws("/b"));
        s.put_workspace(&a).unwrap();
        s.put_workspace(&b).unwrap();
        let mut win = s.get_window().unwrap();
        win.workspace_order = vec![a.id.clone(), b.id.clone()];
        win.active_workspace = Some(a.id.clone());
        s.put_window(&win).unwrap();
        s.delete_workspace(&a.id).unwrap();
        let win = s.get_window().unwrap();
        assert_eq!(win.workspace_order, vec![b.id.clone()]);
        assert_eq!(win.active_workspace, None);
        // Deleting an unknown id is a no-op.
        s.delete_workspace(&WorkspaceId::new("ws-nope")).unwrap();
    }

    #[test]
    fn corrupt_rows_are_reported_not_panicked() {
        let s = Store::open_in_memory().unwrap();
        let w = ws("/x");
        s.put_workspace(&w).unwrap();
        s.read(|c| {
            c.execute("UPDATE workspaces SET meta = ?1", ["{not json"])?;
            Ok(())
        })
        .unwrap();
        assert!(matches!(
            s.get_workspace(&w.id),
            Err(StoreError::Corrupt { column: 9, .. })
        ));
    }
}
