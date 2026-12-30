//! Restoring the model from the store, repairing partial writes so the structural
//! invariants hold: strip order covers every workspace exactly once, each workspace has
//! exactly one `Main` tab at index 0, and every active pointer references a member.
use crate::{Entry, MAIN_TAB_TITLE, ModelError, ModelLimits, WorkspaceModel};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use zenterm_core::{Tab, TabId, TabKind, Workspace, WorkspaceId};
use zenterm_store::Store;

impl WorkspaceModel {
    /// Load the model from `store` with legacy v1.0 limits (`64 × 32`, `CHR-001` non-regression).
    /// An empty store yields an empty model; repairs are persisted immediately.
    pub fn load(store: Arc<Store>) -> anyhow::Result<Self> {
        Self::load_with_limits(store, ModelLimits::legacy())
    }

    /// Load the model from `store` with explicit [`ModelLimits`] (`CHR-017`).
    ///
    /// Executes O(1) SQLite queries on startup: loads the workspace strip and hydrates Layer-2
    /// tabs ONLY for the active workspace. Inactive workspaces load their tabs lazily on first
    /// access (`tabs()`, `active_tab()`, `activate()`, or tab mutation).
    pub fn load_with_limits(store: Arc<Store>, limits: ModelLimits) -> anyhow::Result<Self> {
        let mut window = store.get_window()?;
        let all = store.list_workspaces()?;

        // O(W) strip ordering: window's order first (deduped, existing only), then any
        // workspace the window does not know yet (a write interrupted before the window).
        let mut by_id: HashMap<WorkspaceId, Workspace> = all.into_iter().map(|w| (w.id.clone(), w)).collect();
        let mut ordered: Vec<Workspace> = Vec::with_capacity(by_id.len());
        let mut seen = HashSet::with_capacity(by_id.len());
        for id in &window.workspace_order {
            if seen.insert(id.clone())
                && let Some(ws) = by_id.remove(id)
            {
                ordered.push(ws);
            }
        }
        let mut rest: Vec<Workspace> = by_id.into_values().collect();
        rest.sort_by(|a, b| (a.order, a.created_ms, &a.id).cmp(&(b.order, b.created_ms, &b.id)));
        ordered.extend(rest);
        // Enforce tiered ordering on load: pinned workspaces strictly before normal ones (`CHR-025`).
        let (mut pinned_ws, normal_ws): (Vec<Workspace>, Vec<Workspace>) =
            ordered.into_iter().partition(Workspace::is_pinned);
        pinned_ws.extend(normal_ws);
        let ordered = pinned_ws;

        let mut ws_index = HashMap::with_capacity(ordered.len());
        let mut tab_to_ws = HashMap::new();
        let mut entries = Vec::with_capacity(ordered.len());
        for (i, ws) in ordered.into_iter().enumerate() {
            ws_index.insert(ws.id.clone(), i);
            for tid in &ws.tab_order {
                tab_to_ws.insert(tid.clone(), ws.id.clone());
            }
            entries.push(Entry::new(ws, None));
        }

        let order: Vec<WorkspaceId> = entries.iter().map(Entry::ws_id).collect();
        let active_ok = window
            .active_workspace
            .as_ref()
            .is_some_and(|a| ws_index.contains_key(a));
        let mut model = WorkspaceModel {
            store,
            window: window.clone(),
            limits,
            entries,
            ws_index,
            tab_to_ws,
            events: Vec::new(),
        };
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
        // Eagerly hydrate ONLY the active workspace on startup (O(1) startup queries!).
        if let Some(active_ws) = model.window.active_workspace.clone()
            && let Some(&idx) = model.ws_index.get(&active_ws)
        {
            model.ensure_loaded_idx(idx)?;
        }
        Ok(model)
    }

    /// Hydrate and repair `entry`'s tabs from SQLite if not yet loaded (`CHR-017`).
    pub(crate) fn ensure_entry_tabs(&self, entry: &Entry) -> Result<(), ModelError> {
        {
            let guard = entry.tabs.lock().expect("entry tabs lock");
            if guard.is_some() {
                return Ok(());
            }
        }
        let mut ws = entry.ws_clone();
        let tabs = self.restore_tabs_for(&mut ws)?;
        *entry.ws.lock().expect("entry ws lock") = ws;
        *entry.tabs.lock().expect("entry tabs lock") = Some(tabs);
        Ok(())
    }

    /// Order a workspace's tabs by its `tab_order` in O(M), guarantee a single `Main` at index 0
    /// and a valid `active_tab`, and persist any repair in a single batched transaction.
    fn restore_tabs_for(&self, ws: &mut Workspace) -> Result<Vec<Tab>, ModelError> {
        let rows = self.store.list_tabs(&ws.id)?;
        let mut by_id: HashMap<TabId, Tab> = rows.into_iter().map(|t| (t.id.clone(), t)).collect();
        let mut tabs: Vec<Tab> = Vec::with_capacity(by_id.len());
        let mut seen = HashSet::with_capacity(by_id.len());
        for id in &ws.tab_order {
            if seen.insert(id.clone())
                && let Some(t) = by_id.remove(id)
            {
                tabs.push(t);
            }
        }
        // Tabs written before their workspace row was updated keep their relative order.
        let mut leftover: Vec<Tab> = by_id.into_values().collect();
        leftover.sort_by(|a, b| (a.order, &a.id).cmp(&(b.order, &b.id)));
        tabs.extend(leftover);

        // Exactly one Main, at index 0.
        let mut repaired_kind = HashSet::new();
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
            repaired_kind.insert(t.id.clone());
        }
        // Enforce tiered ordering on load: [Main] ++ [pinned PAGEs] ++ [normal PAGEs] (`CHR-025`).
        if tabs.len() > 2 {
            let tail = tabs.split_off(1);
            let (mut pinned_tabs, normal_tabs): (Vec<Tab>, Vec<Tab>) =
                tail.into_iter().partition(Tab::is_pinned);
            tabs.append(&mut pinned_tabs);
            tabs.extend(normal_tabs);
        }
        let mut order_updates = Vec::new();
        for (i, t) in tabs.iter_mut().enumerate() {
            let order = i64::try_from(i).unwrap_or(i64::MAX);
            if repaired_kind.contains(&t.id) {
                t.order = order;
                self.store.put_tab(t)?;
                t.version += 1;
            } else if t.order != order {
                t.order = order;
                order_updates.push((t.id.clone(), order));
                t.version += 1;
            }
        }
        if !order_updates.is_empty() {
            self.store.batch_update_tab_orders(&order_updates)?;
        }

        let tab_order: Vec<_> = tabs.iter().map(|t| t.id.clone()).collect();
        let active_ok = ws.active_tab.as_ref().is_some_and(|a| tab_order.contains(a));
        if ws.tab_order != tab_order || !active_ok {
            if !active_ok {
                ws.active_tab = tab_order.first().cloned();
            }
            ws.tab_order = tab_order;
            self.persist_ws(ws)?;
        }
        Ok(tabs)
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
