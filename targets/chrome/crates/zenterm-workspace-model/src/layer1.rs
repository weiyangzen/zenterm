//! Layer-1 operations: open / select, close, activate, rename, reorder, attention.
use crate::names::{ALIAS_MAX_CHARS, LabelError, clean_label};
use crate::path::{normalize_root, root_still_valid, workspace_id};
use crate::{CloseOutcome, Entry, MAIN_TAB_TITLE, MAX_WORKSPACES, ModelError, OpenOutcome, WorkspaceModel};
use std::path::Path;
use zenterm_core::{AccentToken, ConnectionRef, Tab, TabKind, Workspace, WorkspaceId};
use zenterm_view_api::TwoLayerChromeEvent as Ev;

impl WorkspaceModel {
    /// Open `path` as a workspace on `conn`.
    ///
    /// The path is canonicalized first; if that folder is already open its workspace is
    /// activated ([`OpenOutcome::Selected`], allowed even at the limit). Otherwise, below
    /// [`MAX_WORKSPACES`], a new workspace with its `Main` tab is inserted right after the
    /// active one and activated ([`OpenOutcome::Opened`]).
    pub fn open_folder(&mut self, path: &Path, conn: ConnectionRef) -> anyhow::Result<OpenOutcome> {
        let root = normalize_root(path, &conn)?;
        if let Some(e) = self
            .entries
            .iter()
            .find(|e| e.ws.connection == conn && e.ws.root_path == root)
        {
            let id = e.ws.id.clone();
            self.set_active(&id)?;
            self.events.push(Ev::WorkspaceSelectedExisting {
                workspace: id.clone(),
            });
            return Ok(OpenOutcome::Selected(id));
        }
        if self.entries.len() >= MAX_WORKSPACES {
            return Ok(OpenOutcome::LimitReached);
        }

        let mut ws = Workspace::new(root.clone(), conn, self.next_accent());
        ws.id = workspace_id(&ws.connection, &root);
        let at = self
            .active_id()
            .and_then(|a| self.entries.iter().position(|e| &e.ws.id == a))
            .map_or(self.entries.len(), |i| i + 1);
        ws.order = i64::try_from(at).unwrap_or(i64::MAX);
        let mut main = Tab::new(ws.id.clone(), TabKind::Main, MAIN_TAB_TITLE, root.clone());
        ws.tab_order = vec![main.id.clone()];
        ws.active_tab = Some(main.id.clone());

        let mut window = self.window.clone();
        window.workspace_order.insert(at, ws.id.clone());
        window.active_workspace = Some(ws.id.clone());

        self.persist_ws(&mut ws)?;
        let rest = self
            .store
            .put_tab(&main)
            .map_err(ModelError::from)
            .and_then(|()| self.persist_window(&mut window));
        if let Err(e) = rest {
            if let Err(undo) = self.store.delete_workspace(&ws.id) {
                tracing::warn!(error = %undo, "could not roll back a half-created workspace");
            }
            return Err(e.into());
        }
        main.version += 1;

        let id = ws.id.clone();
        self.events.push(Ev::WorkspaceOpened {
            workspace: id.clone(),
            root,
        });
        self.events.push(Ev::TabOpened {
            workspace: id.clone(),
            tab: main.id.clone(),
            kind: TabKind::Main,
        });
        self.events.push(Ev::WorkspaceActivated {
            workspace: id.clone(),
        });
        self.entries.insert(at, Entry { ws, tabs: vec![main] });
        self.window = window;
        self.sync_orders()?;
        Ok(OpenOutcome::Opened(id))
    }

    /// Close workspace `id`, dropping only its own tabs, layouts and blocks (git worktrees
    /// stay on disk).
    ///
    /// The last workspace is never removed: without `confirm_quit` nothing changes and
    /// [`CloseOutcome::NeedsQuitConfirmation`] is returned; with it the store is
    /// checkpointed and [`CloseOutcome::QuitRequested`] is returned (and emitted).
    pub fn close_workspace(&mut self, id: &WorkspaceId, confirm_quit: bool) -> anyhow::Result<CloseOutcome> {
        let idx = self.index_of(id)?;
        if self.entries.len() == 1 {
            if !confirm_quit {
                return Ok(CloseOutcome::NeedsQuitConfirmation);
            }
            if let Err(e) = self.store.checkpoint() {
                tracing::warn!(error = %e, "store checkpoint before quit failed");
            }
            self.events.push(Ev::QuitRequested);
            return Ok(CloseOutcome::QuitRequested);
        }

        let mut window = self.window.clone();
        window.workspace_order.retain(|w| w != id);
        let was_active = window.active_workspace.as_ref() == Some(id);
        if was_active || window.active_workspace.is_none() {
            // Right neighbour, else left (L1-18).
            let next = idx.min(window.workspace_order.len() - 1);
            window.active_workspace = window.workspace_order.get(next).cloned();
        }
        // Window first: the delete then has nothing left to scrub from it.
        self.persist_window(&mut window)?;
        self.store.delete_workspace(id)?;

        self.entries.remove(idx);
        let next_active = window.active_workspace.clone();
        self.window = window;
        self.events.push(Ev::WorkspaceClosed {
            workspace: id.clone(),
        });
        if was_active && let Some(n) = &next_active {
            self.events.push(Ev::WorkspaceActivated { workspace: n.clone() });
        }
        self.sync_orders()?;
        Ok(CloseOutcome::Closed { next_active })
    }

    /// Make `id` the active workspace. Refused if its local folder vanished or moved (L1-07).
    pub fn activate(&mut self, id: &WorkspaceId) -> anyhow::Result<()> {
        let e = &self.entries[self.index_of(id)?];
        if !root_still_valid(&e.ws.root_path, &e.ws.connection) {
            return Err(ModelError::FolderMissing(e.ws.root_path.clone()).into());
        }
        self.set_active(id)?;
        Ok(())
    }

    /// Set the display alias of `id`. The alias is trimmed; longer than
    /// [`ALIAS_MAX_CHARS`], containing control/bidi characters, or equal to another
    /// workspace's label is refused. An empty alias resets the label to the folder name.
    pub fn rename(&mut self, id: &WorkspaceId, alias: &str) -> anyhow::Result<()> {
        let idx = self.index_of(id)?;
        let alias = clean_label(alias, ALIAS_MAX_CHARS).map_err(ModelError::from)?;
        if !alias.is_empty()
            && self
                .entries
                .iter()
                .any(|e| &e.ws.id != id && e.ws.display_name() == alias)
        {
            return Err(ModelError::from(LabelError::Duplicate).into());
        }
        let mut ws = self.entries[idx].ws.clone();
        ws.display_alias = (!alias.is_empty()).then(|| alias.to_owned());
        self.persist_ws(&mut ws)?;
        self.entries[idx].ws = ws;
        self.events.push(Ev::WorkspaceRenamed {
            workspace: id.clone(),
            alias: alias.to_owned(),
        });
        Ok(())
    }

    /// Replace the strip order. `order` must be a permutation of the open workspaces.
    pub fn reorder(&mut self, order: &[WorkspaceId]) -> anyhow::Result<()> {
        let current: Vec<&WorkspaceId> = self.entries.iter().map(|e| &e.ws.id).collect();
        if !is_permutation(&current, order) {
            return Err(ModelError::InvalidOrder("not a permutation of the open workspaces").into());
        }
        if current.iter().copied().eq(order.iter()) {
            return Ok(());
        }
        let mut window = self.window.clone();
        window.workspace_order = order.to_vec();
        self.persist_window(&mut window)?;
        self.window = window;
        self.entries
            .sort_by_key(|e| order.iter().position(|o| o == &e.ws.id));
        self.events.push(Ev::WorkspacesReordered {
            order: order.to_vec(),
        });
        self.sync_orders()?;
        Ok(())
    }

    /// Increment the attention badge of `ws` (saturating). Persistence failures are logged.
    pub fn bump_attention(&mut self, ws: &WorkspaceId) {
        self.update_attention(ws, |n| n.saturating_add(1));
    }

    /// Reset the attention badge of `ws`. Persistence failures are logged.
    pub fn clear_attention(&mut self, ws: &WorkspaceId) {
        self.update_attention(ws, |_| 0);
    }

    fn update_attention(&mut self, ws: &WorkspaceId, f: impl FnOnce(u32) -> u32) {
        let Ok(idx) = self.index_of(ws) else {
            tracing::debug!(workspace = %ws, "attention update for unknown workspace");
            return;
        };
        let mut cand = self.entries[idx].ws.clone();
        let next = f(cand.attention);
        if next == cand.attention {
            return;
        }
        cand.attention = next;
        match self.persist_ws(&mut cand) {
            Ok(()) => self.entries[idx].ws = cand,
            Err(e) => tracing::warn!(error = %e, workspace = %ws, "could not persist attention"),
        }
    }

    /// Persist and apply `window.active_workspace = id` if it changed (emits `WorkspaceActivated`).
    fn set_active(&mut self, id: &WorkspaceId) -> Result<(), ModelError> {
        if self.window.active_workspace.as_ref() == Some(id) {
            return Ok(());
        }
        let mut window = self.window.clone();
        window.active_workspace = Some(id.clone());
        self.persist_window(&mut window)?;
        self.window = window;
        self.events.push(Ev::WorkspaceActivated {
            workspace: id.clone(),
        });
        Ok(())
    }

    /// The least-used accent among open workspaces (ties → earliest in the canonical cycle).
    fn next_accent(&self) -> AccentToken {
        let mut used = [0usize; AccentToken::ALL.len()];
        for e in &self.entries {
            if let Some(i) = AccentToken::ALL.iter().position(|a| *a == e.ws.accent) {
                used[i] += 1;
            }
        }
        let min = used.iter().copied().min().unwrap_or(0);
        AccentToken::nth(used.iter().position(|&n| n == min).unwrap_or(0))
    }

    /// Make every workspace's persisted `order` equal its strip index.
    pub(crate) fn sync_orders(&mut self) -> Result<(), ModelError> {
        for i in 0..self.entries.len() {
            let order = i64::try_from(i).unwrap_or(i64::MAX);
            if self.entries[i].ws.order != order {
                let mut ws = self.entries[i].ws.clone();
                ws.order = order;
                self.persist_ws(&mut ws)?;
                self.entries[i].ws = ws;
            }
        }
        Ok(())
    }
}

/// `true` if `order` contains exactly the items of `current`, each once.
pub(crate) fn is_permutation<T: PartialEq>(current: &[&T], order: &[T]) -> bool {
    order.len() == current.len()
        && order.iter().all(|o| current.contains(&o))
        && order.iter().enumerate().all(|(i, o)| !order[..i].contains(o))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use zenterm_store::Store;

    fn setup(n: usize) -> (Arc<Store>, WorkspaceModel, tempfile::TempDir, Vec<WorkspaceId>) {
        let store = Arc::new(Store::open_in_memory().unwrap());
        let mut m = WorkspaceModel::load(store.clone()).unwrap();
        let d = tempfile::tempdir().unwrap();
        let ids = (0..n)
            .map(|i| {
                let p = d.path().join(format!("p{i}"));
                std::fs::create_dir(&p).unwrap();
                match m.open_folder(&p, ConnectionRef::Local).unwrap() {
                    OpenOutcome::Opened(id) => id,
                    o => panic!("{o:?}"),
                }
            })
            .collect();
        m.drain_events();
        (store, m, d, ids)
    }

    fn strip(m: &WorkspaceModel) -> Vec<WorkspaceId> {
        m.workspaces().into_iter().map(|w| w.id).collect()
    }

    #[test]
    fn new_workspace_is_inserted_after_active_with_distinct_accents() {
        let (_s, mut m, d, ids) = setup(3);
        assert_eq!(strip(&m), ids);
        m.activate(&ids[0]).unwrap();
        let p = d.path().join("mid");
        std::fs::create_dir(&p).unwrap();
        let OpenOutcome::Opened(mid) = m.open_folder(&p, ConnectionRef::Local).unwrap() else {
            panic!()
        };
        assert_eq!(
            strip(&m),
            vec![ids[0].clone(), mid.clone(), ids[1].clone(), ids[2].clone()]
        );
        assert_eq!(m.active_id(), Some(&mid));
        let accents: Vec<_> = m.workspaces().iter().map(|w| w.accent).collect();
        let mut uniq = accents.clone();
        uniq.sort();
        uniq.dedup();
        assert_eq!(uniq.len(), 4, "{accents:?}");
        assert_eq!(m.workspaces()[0].accent, AccentToken::nth(0));
    }

    #[test]
    fn close_picks_right_then_left_neighbour() {
        let (_s, mut m, _d, ids) = setup(3);
        // Middle active → right neighbour.
        m.activate(&ids[1]).unwrap();
        let out = m.close_workspace(&ids[1], false).unwrap();
        assert_eq!(
            out,
            CloseOutcome::Closed {
                next_active: Some(ids[2].clone())
            }
        );
        // Last active → left neighbour.
        let out = m.close_workspace(&ids[2], false).unwrap();
        assert_eq!(
            out,
            CloseOutcome::Closed {
                next_active: Some(ids[0].clone())
            }
        );
        assert_eq!(strip(&m), vec![ids[0].clone()]);
    }

    #[test]
    fn closing_inactive_keeps_active_and_only_drops_own_children() {
        let (store, mut m, _d, ids) = setup(3);
        m.activate(&ids[2]).unwrap();
        let sibling_tab = m.new_term_tab(&ids[1]).unwrap();
        let doomed_tab = m.new_term_tab(&ids[0]).unwrap();
        m.drain_events();
        let out = m.close_workspace(&ids[0], false).unwrap();
        assert_eq!(
            out,
            CloseOutcome::Closed {
                next_active: Some(ids[2].clone())
            }
        );
        assert!(store.get_tab(&doomed_tab).unwrap().is_none());
        assert!(store.get_tab(&sibling_tab).unwrap().is_some());
        assert!(store.get_workspace(&ids[0]).unwrap().is_none());
        assert_eq!(
            m.drain_events(),
            vec![Ev::WorkspaceClosed {
                workspace: ids[0].clone()
            }]
        );
        let win = store.get_window().unwrap();
        assert_eq!(win.workspace_order, vec![ids[1].clone(), ids[2].clone()]);
    }

    #[test]
    fn last_workspace_requires_confirmation_and_is_kept() {
        let (store, mut m, _d, ids) = setup(1);
        assert_eq!(
            m.close_workspace(&ids[0], false).unwrap(),
            CloseOutcome::NeedsQuitConfirmation
        );
        assert!(m.drain_events().is_empty());
        assert_eq!(
            m.close_workspace(&ids[0], true).unwrap(),
            CloseOutcome::QuitRequested
        );
        assert_eq!(m.drain_events(), vec![Ev::QuitRequested]);
        assert_eq!(WorkspaceModel::load(store).unwrap().workspaces().len(), 1);
        assert!(m.close_workspace(&WorkspaceId::new("ws-x"), true).is_err());
    }

    #[test]
    fn rename_rules() {
        let (_s, mut m, _d, ids) = setup(2);
        m.rename(&ids[0], "  zen  ").unwrap();
        assert_eq!(m.workspaces()[0].display_alias.as_deref(), Some("zen"));
        assert!(m.rename(&ids[1], "zen").is_err(), "duplicate label");
        assert!(m.rename(&ids[1], "p0").is_ok(), "p0 is no longer a visible label");
        assert!(m.rename(&ids[0], "p0").is_err());
        assert!(m.rename(&ids[0], &"é".repeat(33)).is_err());
        assert!(m.rename(&ids[0], "a\tb").is_err());
        m.rename(&ids[0], "   ").unwrap();
        assert_eq!(m.workspaces()[0].display_alias, None);
        let ev = m.drain_events();
        assert!(matches!(ev.last(), Some(Ev::WorkspaceRenamed { alias, .. }) if alias.is_empty()));
    }

    #[test]
    fn reorder_requires_a_permutation_and_persists() {
        let (store, mut m, _d, ids) = setup(3);
        let rev: Vec<_> = ids.iter().rev().cloned().collect();
        assert!(m.reorder(&ids[..2]).is_err());
        assert!(
            m.reorder(&[ids[0].clone(), ids[0].clone(), ids[1].clone()])
                .is_err()
        );
        assert!(
            m.reorder(&[ids[0].clone(), ids[1].clone(), WorkspaceId::new("ws-x")])
                .is_err()
        );
        m.reorder(&rev).unwrap();
        assert_eq!(strip(&m), rev);
        assert_eq!(
            m.drain_events(),
            vec![Ev::WorkspacesReordered { order: rev.clone() }]
        );
        let m2 = WorkspaceModel::load(store).unwrap();
        assert_eq!(strip(&m2), rev);
        assert_eq!(m2.workspaces(), m.workspaces());
    }

    #[test]
    fn activate_refuses_missing_folder_and_attention_persists() {
        let (store, mut m, d, ids) = setup(2);
        std::fs::remove_dir(d.path().join("p0")).unwrap();
        assert!(m.activate(&ids[0]).is_err());
        assert_eq!(m.active_id(), Some(&ids[1]));
        m.bump_attention(&ids[0]);
        m.bump_attention(&ids[0]);
        m.bump_attention(&WorkspaceId::new("ws-unknown"));
        assert_eq!(m.workspaces()[0].attention, 2);
        assert_eq!(store.get_workspace(&ids[0]).unwrap().unwrap().attention, 2);
        m.clear_attention(&ids[0]);
        assert_eq!(WorkspaceModel::load(store).unwrap().workspaces()[0].attention, 0);
    }

    #[test]
    fn selecting_existing_activates_it() {
        let (_s, mut m, d, ids) = setup(2);
        let out = m
            .open_folder(&d.path().join("p0/"), ConnectionRef::Local)
            .unwrap();
        assert_eq!(out, OpenOutcome::Selected(ids[0].clone()));
        assert_eq!(m.active_id(), Some(&ids[0]));
        assert_eq!(
            m.drain_events(),
            vec![
                Ev::WorkspaceActivated {
                    workspace: ids[0].clone()
                },
                Ev::WorkspaceSelectedExisting {
                    workspace: ids[0].clone()
                },
            ]
        );
    }

    #[test]
    fn remote_workspaces_dedupe_lexically() {
        let (_s, mut m, _d, _ids) = setup(0);
        let ssh: ConnectionRef = "ssh://me@box".parse().unwrap();
        let OpenOutcome::Opened(a) = m.open_folder(Path::new("/srv/app"), ssh.clone()).unwrap() else {
            panic!()
        };
        let again = m.open_folder(Path::new("/srv/./x/../app/"), ssh).unwrap();
        assert_eq!(again, OpenOutcome::Selected(a));
        let local = m.open_folder(Path::new("/srv/app-does-not-exist"), ConnectionRef::Local);
        assert!(local.is_err());
    }

    #[test]
    fn permutation_helper() {
        let (a, b, c) = (1, 2, 3);
        assert!(is_permutation(&[&a, &b, &c], &[3, 1, 2]));
        assert!(!is_permutation(&[&a, &b, &c], &[1, 1, 2]));
        assert!(!is_permutation(&[&a, &b], &[1, 2, 3]));
    }
}
