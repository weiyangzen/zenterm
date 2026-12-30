//! Layer-1 operations: open / select, close, activate, rename, reorder, attention.
use crate::names::{ALIAS_MAX_CHARS, LabelError, clean_label};
use crate::path::{normalize_root, root_still_valid, workspace_id};
use crate::{CloseOutcome, Entry, MAIN_TAB_TITLE, ModelError, OpenOutcome, WorkspaceModel};
use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::path::Path;
use zenterm_core::{AccentToken, ConnectionRef, Tab, TabKind, Workspace, WorkspaceId};
use zenterm_view_api::TwoLayerChromeEvent as Ev;

impl WorkspaceModel {
    /// Open `path` as a workspace on `conn`.
    ///
    /// The path is canonicalized first; if that folder is already open its workspace is
    /// activated ([`OpenOutcome::Selected`], allowed even at the limit). Otherwise, below
    /// `self.limits.max_workspaces`, a new workspace with its `Main` tab is inserted right
    /// after the active one and activated ([`OpenOutcome::Opened`]).
    pub fn open_folder(&mut self, path: &Path, conn: ConnectionRef) -> anyhow::Result<OpenOutcome> {
        let root = normalize_root(path, &conn)?;
        let existing_id = self.entries.iter().find_map(|e| {
            let ws = e.ws.lock().expect("entry ws lock");
            (ws.connection == conn && ws.root_path == root).then(|| ws.id.clone())
        });
        if let Some(id) = existing_id {
            self.set_active(&id)?;
            self.events.push(Ev::WorkspaceSelectedExisting {
                workspace: id.clone(),
            });
            return Ok(OpenOutcome::Selected(id));
        }
        if self.entries.len() >= self.limits.max_workspaces {
            return Ok(OpenOutcome::LimitReached);
        }

        let mut ws = Workspace::new(root.clone(), conn, self.next_accent());
        ws.id = workspace_id(&ws.connection, &root);
        let pinned_prefix = self.pinned_workspace_count();
        let at = self
            .active_id()
            .and_then(|a| self.ws_index.get(a).copied())
            .map_or(self.entries.len(), |i| i + 1)
            .max(pinned_prefix);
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
        let main_id = main.id.clone();
        self.events.push(Ev::WorkspaceOpened {
            workspace: id.clone(),
            root,
        });
        self.events.push(Ev::TabOpened {
            workspace: id.clone(),
            tab: main_id.clone(),
            kind: TabKind::Main,
        });
        self.events.push(Ev::WorkspaceActivated {
            workspace: id.clone(),
        });
        self.tab_to_ws.insert(main_id, id.clone());
        self.entries.insert(at, Entry::new(ws, Some(vec![main])));
        self.rebuild_ws_index();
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
        self.tab_to_ws.retain(|_, w| w != id);
        self.rebuild_ws_index();
        let next_active = window.active_workspace.clone();
        self.window = window;
        self.events.push(Ev::WorkspaceClosed {
            workspace: id.clone(),
        });
        if was_active && let Some(n) = &next_active {
            if let Some(&nidx) = self.ws_index.get(n) {
                let _ = self.ensure_loaded_idx(nidx);
            }
            self.events.push(Ev::WorkspaceActivated { workspace: n.clone() });
        }
        self.sync_orders()?;
        Ok(CloseOutcome::Closed { next_active })
    }

    /// Make `id` the active workspace. Refused if its local folder vanished or moved (L1-07).
    pub fn activate(&mut self, id: &WorkspaceId) -> anyhow::Result<()> {
        let idx = self.index_of(id)?;
        let ws = self.entries[idx].ws_clone();
        if !root_still_valid(&ws.root_path, &ws.connection) {
            return Err(ModelError::FolderMissing(ws.root_path).into());
        }
        self.ensure_loaded_idx(idx)?;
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
            && self.entries.iter().any(|e| {
                let ws = e.ws.lock().expect("entry ws lock");
                &ws.id != id && ws.display_name() == alias
            })
        {
            return Err(ModelError::from(LabelError::Duplicate).into());
        }
        let mut ws = self.entries[idx].ws_clone();
        ws.display_alias = (!alias.is_empty()).then(|| alias.to_owned());
        self.persist_ws(&mut ws)?;
        *self.entries[idx].ws.lock().expect("entry ws lock") = ws;
        self.events.push(Ev::WorkspaceRenamed {
            workspace: id.clone(),
            alias: alias.to_owned(),
        });
        Ok(())
    }

    /// Count of pinned Layer-1 workspaces currently locked at the front of the strip (`CHR-025`).
    pub fn pinned_workspace_count(&self) -> usize {
        self.entries
            .iter()
            .filter(|e| e.ws.lock().expect("entry ws lock").is_pinned())
            .count()
    }

    /// Pin or unpin Layer-1 workspace `id`, preserving the tiered order
    /// `[pinned workspaces] ++ [normal workspaces]` (`CHR-025`).
    pub fn pin_workspace(&mut self, id: &WorkspaceId, pinned: bool) -> anyhow::Result<()> {
        let idx = self.index_of(id)?;
        let mut ws = self.entries[idx].ws_clone();
        if ws.is_pinned() == pinned {
            return Ok(());
        }
        ws.set_pinned(pinned);
        self.persist_ws(&mut ws)?;
        *self.entries[idx].ws.lock().expect("entry ws lock") = ws;

        let mut order: Vec<WorkspaceId> = self.entries.iter().map(Entry::ws_id).collect();
        order.remove(idx);
        let pinned_others = self
            .entries
            .iter()
            .enumerate()
            .filter(|(i, e)| *i != idx && e.ws.lock().expect("entry ws lock").is_pinned())
            .count();
        // Pinning appends to the pinned prefix; unpinning places at the head of normal tier.
        let dest = pinned_others.min(order.len());
        order.insert(dest, id.clone());
        self.apply_workspace_order(order)
    }

    /// Non-destructively unpin (if pinned) and move Layer-1 workspace `id` to the very end
    /// of the strip without archiving or closing any tabs/panes (`CHR-025`).
    pub fn send_workspace_to_back(&mut self, id: &WorkspaceId) -> anyhow::Result<()> {
        let idx = self.index_of(id)?;
        let mut ws = self.entries[idx].ws_clone();
        if ws.is_pinned() {
            ws.set_pinned(false);
            self.persist_ws(&mut ws)?;
            *self.entries[idx].ws.lock().expect("entry ws lock") = ws;
        }
        let mut order: Vec<WorkspaceId> = self.entries.iter().map(Entry::ws_id).collect();
        order.remove(idx);
        order.push(id.clone());
        self.apply_workspace_order(order)
    }

    /// Replace the strip order. `order` must be a permutation of the open workspaces and
    /// preserve the pinned-before-normal tier boundary (`CHR-025`).
    pub fn reorder(&mut self, order: &[WorkspaceId]) -> anyhow::Result<()> {
        let current: Vec<WorkspaceId> = self.entries.iter().map(Entry::ws_id).collect();
        let current_refs: Vec<&WorkspaceId> = current.iter().collect();
        if !is_permutation(&current_refs, order) {
            return Err(ModelError::InvalidOrder("not a permutation of the open workspaces").into());
        }
        let pinned_set: HashSet<WorkspaceId> = self
            .entries
            .iter()
            .filter_map(|e| {
                let ws = e.ws.lock().expect("entry ws lock");
                ws.is_pinned().then(|| ws.id.clone())
            })
            .collect();
        let mut seen_unpinned = false;
        for id in order {
            if pinned_set.contains(id) {
                if seen_unpinned {
                    return Err(
                        ModelError::InvalidOrder("pinned workspaces must stay before unpinned workspaces")
                            .into(),
                    );
                }
            } else {
                seen_unpinned = true;
            }
        }
        self.apply_workspace_order(order.to_vec())
    }

    fn apply_workspace_order(&mut self, order: Vec<WorkspaceId>) -> anyhow::Result<()> {
        let current: Vec<WorkspaceId> = self.entries.iter().map(Entry::ws_id).collect();
        if current == order {
            return Ok(());
        }
        let mut window = self.window.clone();
        window.workspace_order = order.clone();
        self.persist_window(&mut window)?;
        self.window = window;
        let rank: HashMap<&WorkspaceId, usize> = order.iter().enumerate().map(|(i, id)| (id, i)).collect();
        self.entries
            .sort_by_key(|e| rank.get(&e.ws_id()).copied().unwrap_or(usize::MAX));
        self.rebuild_ws_index();
        self.events.push(Ev::WorkspacesReordered { order });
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
        let mut cand = self.entries[idx].ws_clone();
        let next = f(cand.attention);
        if next == cand.attention {
            return;
        }
        cand.attention = next;
        match self.persist_ws(&mut cand) {
            Ok(()) => *self.entries[idx].ws.lock().expect("entry ws lock") = cand,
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
            let accent = e.ws.lock().expect("entry ws lock").accent;
            if let Some(i) = AccentToken::ALL.iter().position(|a| *a == accent) {
                used[i] += 1;
            }
        }
        let min = used.iter().copied().min().unwrap_or(0);
        AccentToken::nth(used.iter().position(|&n| n == min).unwrap_or(0))
    }

    /// Make every workspace's persisted `order` equal its strip index in ONE batched transaction (`CHR-017`).
    pub(crate) fn sync_orders(&mut self) -> Result<(), ModelError> {
        let mut updates: Vec<(WorkspaceId, i64)> = Vec::new();
        for (i, entry) in self.entries.iter().enumerate() {
            let order = i64::try_from(i).unwrap_or(i64::MAX);
            let ws = entry.ws.lock().expect("entry ws lock");
            if ws.order != order {
                updates.push((ws.id.clone(), order));
            }
        }
        if updates.is_empty() {
            return Ok(());
        }
        self.store.batch_update_workspace_orders(&updates)?;
        for (i, entry) in self.entries.iter().enumerate() {
            let order = i64::try_from(i).unwrap_or(i64::MAX);
            let mut ws = entry.ws.lock().expect("entry ws lock");
            if ws.order != order {
                ws.order = order;
                ws.version += 1;
            }
        }
        Ok(())
    }
}

/// `true` if `order` contains exactly the items of `current`, each once — O(N) (`CHR-017`).
pub(crate) fn is_permutation<T: Eq + Hash>(current: &[&T], order: &[T]) -> bool {
    if order.len() != current.len() {
        return false;
    }
    let set: HashSet<&T> = current.iter().copied().collect();
    let mut seen: HashSet<&T> = HashSet::with_capacity(order.len());
    order.iter().all(|o| set.contains(o) && seen.insert(o))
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
    fn pin_and_send_workspace_to_back_preserve_tier_and_allow_same_tier_reorder() {
        let (store, mut m, d, ids) = setup(4);
        // Pin ids[2], then ids[3] -> pinned prefix [ids[2], ids[3]], normal [ids[0], ids[1]].
        m.pin_workspace(&ids[2], true).unwrap();
        m.pin_workspace(&ids[3], true).unwrap();
        assert_eq!(
            strip(&m),
            vec![ids[2].clone(), ids[3].clone(), ids[0].clone(), ids[1].clone()]
        );
        assert_eq!(m.pinned_workspace_count(), 2);

        // Same-tier reorders succeed in both pinned and normal tiers.
        m.reorder(&[ids[3].clone(), ids[2].clone(), ids[1].clone(), ids[0].clone()])
            .unwrap();
        assert_eq!(
            strip(&m),
            vec![ids[3].clone(), ids[2].clone(), ids[1].clone(), ids[0].clone()]
        );

        // Cross-tier reorder is rejected.
        assert!(
            m.reorder(&[ids[3].clone(), ids[1].clone(), ids[2].clone(), ids[0].clone()])
                .is_err()
        );

        // Opening a new workspace while a pinned workspace is active inserts after pinned prefix.
        m.activate(&ids[3]).unwrap();
        let p_new = d.path().join("p_new");
        std::fs::create_dir(&p_new).unwrap();
        let OpenOutcome::Opened(new_ws) = m.open_folder(&p_new, ConnectionRef::Local).unwrap() else {
            panic!()
        };
        assert_eq!(
            strip(&m),
            vec![
                ids[3].clone(),
                ids[2].clone(),
                new_ws.clone(),
                ids[1].clone(),
                ids[0].clone(),
            ]
        );

        // Send pinned workspace to back unpins it and moves it to the end non-destructively.
        m.send_workspace_to_back(&ids[3]).unwrap();
        assert_eq!(
            strip(&m),
            vec![
                ids[2].clone(),
                new_ws.clone(),
                ids[1].clone(),
                ids[0].clone(),
                ids[3].clone(),
            ]
        );
        assert!(!m.workspaces().last().unwrap().is_pinned());
        assert!(m.workspaces()[0].is_pinned());

        // Persisted cleanly across reload.
        let m2 = WorkspaceModel::load(store).unwrap();
        assert_eq!(strip(&m2), strip(&m));
        assert_eq!(m2.pinned_workspace_count(), 1);
    }

    #[test]
    fn permutation_helper() {
        let (a, b, c) = (1, 2, 3);
        assert!(is_permutation(&[&a, &b, &c], &[3, 1, 2]));
        assert!(!is_permutation(&[&a, &b, &c], &[1, 1, 2]));
        assert!(!is_permutation(&[&a, &b], &[1, 2, 3]));
    }
}
