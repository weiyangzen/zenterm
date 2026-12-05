//! Restoring the model from the store, repairing partial writes so the structural
//! invariants hold: strip order covers every workspace exactly once, each workspace has
//! exactly one `Main` tab at index 0, and every active pointer references a member.
use crate::{Entry, MAIN_TAB_TITLE, ModelError, WorkspaceModel};
use std::collections::HashSet;
use std::sync::Arc;
use zenterm_core::{Tab, TabKind, Workspace, WorkspaceId};
use zenterm_store::Store;

impl WorkspaceModel {
    /// Load the model from `store` (an empty store yields an empty model; the caller opens
    /// the launch folder). Repairs are persisted immediately.
    pub fn load(store: Arc<Store>) -> anyhow::Result<Self> {
        let mut window = store.get_window()?;
        let mut all = store.list_workspaces()?;

        // Strip order: the window's order first (deduped, existing only), then any
        // workspace the window does not know yet (a write interrupted before the window).
        let mut seen = HashSet::new();
        let mut ordered: Vec<Workspace> = Vec::with_capacity(all.len());
        for id in &window.workspace_order {
            if seen.insert(id.clone())
                && let Some(i) = all.iter().position(|w| &w.id == id)
            {
                ordered.push(all.swap_remove(i));
            }
        }
        all.sort_by(|a, b| (a.order, a.created_ms, &a.id).cmp(&(b.order, b.created_ms, &b.id)));
        ordered.extend(all);

        let mut model = WorkspaceModel {
            store,
            window: window.clone(),
            entries: Vec::with_capacity(ordered.len()),
            events: Vec::new(),
        };
        for ws in ordered {
            let entry = model.restore_entry(ws)?;
            model.entries.push(entry);
        }

        let order: Vec<WorkspaceId> = model.entries.iter().map(|e| e.ws.id.clone()).collect();
        let active_ok = window
            .active_workspace
            .as_ref()
            .is_some_and(|a| order.contains(a));
        if window.workspace_order != order || !active_ok {
            if !active_ok {
                window.active_workspace = order.first().cloned();
            }
            window.workspace_order = order;
            model.persist_window(&mut window)?;
            tracing::debug!("repaired window workspace order on load");
        }
        model.window = window;
        model.sync_orders()?;
        Ok(model)
    }

    /// Order a workspace's tabs by its `tab_order`, guarantee a single `Main` at index 0 and a
    /// valid `active_tab`, and persist any repair.
    fn restore_entry(&self, mut ws: Workspace) -> Result<Entry, ModelError> {
        let mut rows = self.store.list_tabs(&ws.id)?;
        let mut tabs: Vec<Tab> = Vec::with_capacity(rows.len());
        for id in &ws.tab_order {
            if let Some(i) = rows.iter().position(|t| &t.id == id) {
                tabs.push(rows.remove(i));
            }
        }
        // Tabs written before their workspace row was updated keep their relative order.
        tabs.extend(rows);

        // Exactly one Main, at index 0.
        let mut repaired = Vec::new();
        match tabs.iter().position(Tab::is_main) {
            Some(0) => {}
            Some(i) => {
                let main = tabs.remove(i);
                tabs.insert(0, main);
            }
            None => {
                let mut main = Tab::new(ws.id.clone(), TabKind::Main, MAIN_TAB_TITLE, ws.root_path.clone());
                self.store.put_tab(&main)?;
                main.version += 1;
                tabs.insert(0, main);
            }
        }
        for t in tabs.iter_mut().skip(1).filter(|t| t.is_main()) {
            t.kind = TabKind::TermTab;
            repaired.push(t.id.clone());
        }
        for (i, t) in tabs.iter_mut().enumerate() {
            let order = i64::try_from(i).unwrap_or(i64::MAX);
            if t.order != order || repaired.contains(&t.id) {
                t.order = order;
                self.store.put_tab(t)?;
                t.version += 1;
            }
        }

        let tab_order: Vec<_> = tabs.iter().map(|t| t.id.clone()).collect();
        let active_ok = ws.active_tab.as_ref().is_some_and(|a| tab_order.contains(a));
        if ws.tab_order != tab_order || !active_ok {
            if !active_ok {
                ws.active_tab = tab_order.first().cloned();
            }
            ws.tab_order = tab_order;
            self.persist_ws(&mut ws)?;
        }
        Ok(Entry { ws, tabs })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zenterm_core::{AccentToken, ConnectionRef, TabId, Window};

    fn ws(store: &Store, root: &str) -> Workspace {
        let w = Workspace::new(root, ConnectionRef::Local, AccentToken::Sage);
        store.put_workspace(&w).unwrap();
        store.get_workspace(&w.id).unwrap().unwrap()
    }

    #[test]
    fn empty_store_loads_empty_model() {
        let m = WorkspaceModel::load(Arc::new(Store::open_in_memory().unwrap())).unwrap();
        assert!(m.workspaces().is_empty() && m.active().is_none());
    }

    #[test]
    fn repairs_missing_main_unknown_window_entries_and_dangling_pointers() {
        let store = Arc::new(Store::open_in_memory().unwrap());
        let a = ws(&store, "/a");
        let mut b = ws(&store, "/b");
        // b: a term tab and a stray second Main, tab_order/active point at garbage.
        let term = Tab::new(b.id.clone(), TabKind::TermTab, "t", "/b");
        let main = Tab::new(b.id.clone(), TabKind::Main, "main", "/b");
        let stray = Tab::new(b.id.clone(), TabKind::Main, "main2", "/b");
        for t in [&term, &main, &stray] {
            store.put_tab(t).unwrap();
        }
        b.tab_order = vec![term.id.clone(), main.id.clone(), TabId::new("tab-gone")];
        b.active_tab = Some(TabId::new("tab-gone"));
        store.put_workspace(&b).unwrap();
        let mut win = Window::new();
        win.workspace_order = vec![b.id.clone(), WorkspaceId::new("ws-gone"), b.id.clone()];
        win.active_workspace = Some(WorkspaceId::new("ws-gone"));
        store.put_window(&win).unwrap();

        let m = WorkspaceModel::load(store.clone()).unwrap();
        let ids: Vec<_> = m.workspaces().into_iter().map(|w| w.id).collect();
        assert_eq!(ids, vec![b.id.clone(), a.id.clone()]);
        assert_eq!(m.active_id(), Some(&b.id));
        let a_tabs = m.tabs(&a.id);
        assert_eq!(a_tabs.len(), 1);
        assert!(a_tabs[0].is_main());
        let b_tabs = m.tabs(&b.id);
        assert_eq!(
            b_tabs.iter().map(|t| t.id.clone()).collect::<Vec<_>>(),
            vec![main.id.clone(), term.id.clone(), stray.id.clone()]
        );
        assert_eq!(b_tabs.iter().filter(|t| t.is_main()).count(), 1);
        assert_eq!(m.active_tab(&b.id).unwrap().id, main.id);

        // Repairs are durable: a second load changes nothing and agrees exactly.
        let m2 = WorkspaceModel::load(store).unwrap();
        assert_eq!(m2.workspaces(), m.workspaces());
        assert_eq!(m2.tabs(&b.id), m.tabs(&b.id));
    }
}
