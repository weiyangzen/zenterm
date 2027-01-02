//! Layer-2 operations: term tabs, git worktree tabs, close (dirty guard), activate, rename, reorder.
use crate::layer1::is_permutation;
use crate::names::{LabelError, TAB_TITLE_MAX_CHARS, WorktreeNameError, clean_label, validate_worktree_name};
use crate::{ModelError, TabCloseOutcome, WORKTREES_DIR, WorkspaceModel, git};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use zenterm_core::{Tab, TabId, TabKind, WorkspaceId};
use zenterm_view_api::TwoLayerChromeEvent as Ev;

impl WorkspaceModel {
    /// Append a free terminal tab rooted at the workspace folder and activate it.
    pub fn new_term_tab(&mut self, ws: &WorkspaceId) -> anyhow::Result<TabId> {
        let idx = self.index_of(ws)?;
        self.ensure_loaded_idx(idx)?;
        self.check_tab_room(idx)?;
        let ws_root = self.entries[idx].ws_clone().root_path;
        let existing_titles: HashSet<String> = self.entries[idx]
            .tabs
            .lock()
            .expect("entry tabs lock")
            .as_ref()
            .expect("loaded")
            .iter()
            .map(|x| x.title.clone())
            .collect();
        let title = lowest_free(|n| format!("term {n}"), |t| existing_titles.contains(t));
        let tab = Tab::new(ws.clone(), TabKind::TermTab, title, ws_root);
        Ok(self.push_tab(idx, tab)?)
    }

    /// Create a git worktree tab named `name` and activate it.
    ///
    /// `name` must pass [`validate_worktree_name`] and `git check-ref-format --branch`.
    /// The worktree is created with argv-only git at `<root>/.zenterm-worktrees/<name>` on a
    /// new branch `<name>`, or attached to branch `<name>` if it already exists. The tab's
    /// branch is read back from git.
    pub fn new_worktree_tab(&mut self, ws: &WorkspaceId, name: &str) -> anyhow::Result<TabId> {
        validate_worktree_name(name).map_err(ModelError::from)?;
        let idx = self.index_of(ws)?;
        self.ensure_loaded_idx(idx)?;
        self.check_tab_room(idx)?;
        let ws_snap = self.entries[idx].ws_clone();
        if !ws_snap.connection.is_local() {
            return Err(ModelError::RemoteUnsupported("git worktree tabs").into());
        }
        let worktree_exists = self.entries[idx]
            .tabs
            .lock()
            .expect("entry tabs lock")
            .as_ref()
            .expect("loaded")
            .iter()
            .any(|t| matches!(&t.kind, TabKind::GitWorktree { name: n, .. } if n == name));
        if worktree_exists {
            return Err(ModelError::WorktreeExists(name.to_owned()).into());
        }
        let root = PathBuf::from(&ws_snap.root_path);
        if !git::branch_name_ok(&root, name)? {
            return Err(ModelError::from(WorktreeNameError::GitRefFormat).into());
        }
        // Fails (not a repository) before anything is created on disk.
        let existing = git::branch_exists(&root, name)?;
        let (dest, created_dir) = prepare_worktree_dest(&root, name)?;
        if let Err(err) = git::worktree_add(&root, &dest, name, existing) {
            if created_dir {
                // Only succeeds while empty: never deletes anything git left behind.
                let _ = std::fs::remove_dir(root.join(WORKTREES_DIR));
            }
            return Err(err.into());
        }
        if let Err(err) = git::ensure_excluded(&root, WORKTREES_DIR) {
            tracing::warn!(error = %err, "could not add the worktree dir to info/exclude");
        }
        let dest_text = path_text(&dest)?;
        let branch = match git::current_branch(&dest) {
            Ok(b) => b,
            Err(err) => {
                rollback_worktree(&root, &dest);
                return Err(err.into());
            }
        };
        let kind = TabKind::GitWorktree {
            name: name.to_owned(),
            branch,
            root: dest_text.clone(),
        };
        let tab = Tab::new(ws.clone(), kind, name, dest_text);
        match self.push_tab(idx, tab) {
            Ok(id) => Ok(id),
            Err(err) => {
                rollback_worktree(&root, &dest);
                Err(err.into())
            }
        }
    }

    /// Close a tab.
    ///
    /// * `Main` → [`TabCloseOutcome::RefusedMain`] (even with `force`).
    /// * `GitWorktree` with changes (`git status --porcelain`, untracked and ignored included)
    ///   → [`TabCloseOutcome::RefusedDirty`] unless `force`; otherwise the worktree is removed
    ///   with `git worktree remove` (`--force` only when forced). The branch is kept.
    /// * `TermTab` → closed.
    ///
    /// The tab's layout and blocks are dropped with it. If the active tab closes, its right
    /// neighbour (else left) becomes active.
    pub fn close_tab(&mut self, tab: &TabId, force: bool) -> anyhow::Result<TabCloseOutcome> {
        let (wi, ti) = self.locate_tab(tab)?;
        let ws_snap = self.entries[wi].ws_clone();
        let (tabs_len, tab_kind) = {
            let guard = self.entries[wi].tabs.lock().expect("entry tabs lock");
            let tabs = guard.as_ref().expect("loaded");
            (tabs.len(), tabs[ti].kind.clone())
        };
        if tabs_len <= 1 {
            return Ok(TabCloseOutcome::RefusedMain);
        }
        match &tab_kind {
            TabKind::Main | TabKind::TermTab => {}
            TabKind::GitWorktree { name, root: wt, .. } => {
                let root = PathBuf::from(&ws_snap.root_path);
                if let Some(changed_files) = remove_worktree(&root, name, Path::new(wt), force)? {
                    return Ok(TabCloseOutcome::RefusedDirty { changed_files });
                }
            }
        }

        let mut ws = ws_snap;
        ws.tab_order.retain(|t| t != tab);
        let was_active = ws.active_tab.as_ref() == Some(tab);
        if was_active || ws.active_tab.is_none() {
            let next = ti.min(ws.tab_order.len().saturating_sub(1));
            ws.active_tab = ws.tab_order.get(next).cloned();
        }
        // Workspace first: the delete then has nothing left to scrub from it.
        self.persist_ws(&mut ws)?;
        self.store.delete_tab(tab)?;

        let ws_id = ws.id.clone();
        let next_active = ws.active_tab.clone();
        *self.entries[wi].ws.lock().expect("entry ws lock") = ws;
        self.entries[wi]
            .tabs
            .lock()
            .expect("entry tabs lock")
            .as_mut()
            .expect("loaded")
            .remove(ti);
        self.tab_to_ws.remove(tab);
        self.renumber_tabs(wi)?;
        self.events.push(Ev::TabClosed {
            workspace: ws_id.clone(),
            tab: tab.clone(),
        });
        if was_active && let Some(next) = next_active {
            self.events.push(Ev::TabActivated {
                workspace: ws_id,
                tab: next,
            });
        }
        Ok(TabCloseOutcome::Closed)
    }

    /// Make `tab` the active tab of its workspace.
    pub fn activate_tab(&mut self, tab: &TabId) -> anyhow::Result<()> {
        let (wi, _) = self.locate_tab(tab)?;
        let mut ws = self.entries[wi].ws_clone();
        if ws.active_tab.as_ref() == Some(tab) {
            return Ok(());
        }
        ws.active_tab = Some(tab.clone());
        self.persist_ws(&mut ws)?;
        let workspace = ws.id.clone();
        *self.entries[wi].ws.lock().expect("entry ws lock") = ws;
        self.events.push(Ev::TabActivated {
            workspace,
            tab: tab.clone(),
        });
        Ok(())
    }

    /// Set a tab's title (label only — a worktree's branch and path never change).
    /// Trimmed; must be non-empty, at most [`TAB_TITLE_MAX_CHARS`], free of control/bidi
    /// characters and unique within the workspace.
    pub fn rename_tab(&mut self, tab: &TabId, title: &str) -> anyhow::Result<()> {
        let (wi, ti) = self.locate_tab(tab)?;
        let title = clean_label(title, TAB_TITLE_MAX_CHARS).map_err(ModelError::from)?;
        if title.is_empty() {
            return Err(ModelError::from(LabelError::Empty).into());
        }
        let mut cand = {
            let guard = self.entries[wi].tabs.lock().expect("entry tabs lock");
            let tabs = guard.as_ref().expect("loaded");
            if tabs.iter().any(|t| &t.id != tab && t.title == title) {
                return Err(ModelError::from(LabelError::Duplicate).into());
            }
            tabs[ti].clone()
        };
        cand.title = title.to_owned();
        self.store.put_tab(&cand)?;
        cand.version += 1;
        self.entries[wi]
            .tabs
            .lock()
            .expect("entry tabs lock")
            .as_mut()
            .expect("loaded")[ti] = cand;
        self.events.push(Ev::TabRenamed {
            tab: tab.clone(),
            title: title.to_owned(),
        });
        Ok(())
    }

    /// Pin or unpin any Layer-2 PAGE, preserving the tier order
    /// `[pinned PAGEs] ++ [normal PAGEs]` (`CHR-025`). The first PAGE behaves like any other.
    pub fn pin_tab(&mut self, tab: &TabId, pinned: bool) -> anyhow::Result<()> {
        let (wi, ti) = self.locate_tab(tab)?;
        let mut cand = {
            let guard = self.entries[wi].tabs.lock().expect("entry tabs lock");
            guard.as_ref().expect("loaded")[ti].clone()
        };
        if cand.is_pinned() == pinned {
            return Ok(());
        }
        cand.set_pinned(pinned);
        self.store.put_tab(&cand)?;
        cand.version += 1;
        {
            let mut guard = self.entries[wi].tabs.lock().expect("entry tabs lock");
            guard.as_mut().expect("loaded")[ti] = cand;
        }
        let (ws_id, order) = {
            let ws_id = self.entries[wi].ws_id();
            let guard = self.entries[wi].tabs.lock().expect("entry tabs lock");
            let tabs = guard.as_ref().expect("loaded");
            let pinned_others = tabs
                .iter()
                .enumerate()
                .filter(|(i, t)| *i != ti && t.is_pinned())
                .count();
            let mut ids: Vec<TabId> = tabs.iter().map(|t| t.id.clone()).collect();
            ids.remove(ti);
            let dest = pinned_others.min(ids.len());
            ids.insert(dest, tab.clone());
            (ws_id, ids)
        };
        self.apply_tab_order(wi, &ws_id, order)
    }

    /// Non-destructively unpin (if pinned) and push any Layer-2 PAGE to the end of
    /// its workspace's tab strip (`CHR-025`).
    pub fn send_tab_to_back(&mut self, tab: &TabId) -> anyhow::Result<()> {
        let (wi, ti) = self.locate_tab(tab)?;
        let mut cand = {
            let guard = self.entries[wi].tabs.lock().expect("entry tabs lock");
            guard.as_ref().expect("loaded")[ti].clone()
        };
        if cand.is_pinned() {
            cand.set_pinned(false);
            self.store.put_tab(&cand)?;
            cand.version += 1;
            let mut guard = self.entries[wi].tabs.lock().expect("entry tabs lock");
            guard.as_mut().expect("loaded")[ti] = cand;
        }
        let (ws_id, order) = {
            let ws_id = self.entries[wi].ws_id();
            let guard = self.entries[wi].tabs.lock().expect("entry tabs lock");
            let tabs = guard.as_ref().expect("loaded");
            let mut ids: Vec<TabId> = tabs.iter().map(|t| t.id.clone()).collect();
            ids.remove(ti);
            ids.push(tab.clone());
            (ws_id, ids)
        };
        self.apply_tab_order(wi, &ws_id, order)
    }

    /// Replace the tab order of `ws`. `order` must be a permutation of its tabs with
    /// pinned PAGEs strictly before normal PAGEs (`CHR-025`); index 0 is not force-locked.
    pub fn reorder_tabs(&mut self, ws: &WorkspaceId, order: &[TabId]) -> anyhow::Result<()> {
        let wi = self.index_of(ws)?;
        self.ensure_loaded_idx(wi)?;
        let (current, pinned_set): (Vec<TabId>, HashSet<TabId>) = {
            let guard = self.entries[wi].tabs.lock().expect("entry tabs lock");
            let tabs = guard.as_ref().expect("loaded");
            let cur = tabs.iter().map(|t| t.id.clone()).collect();
            let pinned = tabs
                .iter()
                .filter(|t| t.is_pinned())
                .map(|t| t.id.clone())
                .collect();
            (cur, pinned)
        };
        let current_refs: Vec<&TabId> = current.iter().collect();
        if !is_permutation(&current_refs, order) {
            return Err(ModelError::InvalidOrder("not a permutation of the workspace's tabs").into());
        }
        let mut seen_unpinned = false;
        for id in order {
            if pinned_set.contains(id) {
                if seen_unpinned {
                    return Err(
                        ModelError::InvalidOrder("pinned tabs must stay before unpinned tabs").into(),
                    );
                }
            } else {
                seen_unpinned = true;
            }
        }
        self.apply_tab_order(wi, ws, order.to_vec())
    }

    /// Move an entire Layer-2 PAGE (`tab`) from its current Layer-1 TAB into `dest_ws`,
    /// preserving its `TabId`, layout, blocks, and live durable PTYs with zero restart.
    /// Refuses moving the sole remaining PAGE out of its source TAB.
    pub fn move_tab_to_workspace(
        &mut self,
        tab: &TabId,
        dest_ws: &WorkspaceId,
    ) -> anyhow::Result<crate::MoveTabOutcome> {
        let (src_wi, src_ti) = self.locate_tab(tab)?;
        let dst_wi = self.index_of(dest_ws)?;
        self.ensure_loaded_idx(dst_wi)?;
        let src_ws_id = self.entries[src_wi].ws_id();

        if src_wi == dst_wi {
            let title = self.entries[src_wi]
                .tabs
                .lock()
                .expect("entry tabs lock")
                .as_ref()
                .expect("loaded")[src_ti]
                .title
                .clone();
            return Ok(crate::MoveTabOutcome {
                tab_id: tab.clone(),
                from_ws: src_ws_id,
                to_ws: dest_ws.clone(),
                title,
                moved: false,
            });
        }

        let src_len = self.entries[src_wi]
            .tabs
            .lock()
            .expect("entry tabs lock")
            .as_ref()
            .expect("loaded")
            .len();
        if src_len <= 1 {
            anyhow::bail!("cannot move the sole remaining PAGE out of its TAB");
        }
        self.check_tab_room(dst_wi)?;

        let mut moving = self.entries[src_wi]
            .tabs
            .lock()
            .expect("entry tabs lock")
            .as_ref()
            .expect("loaded")[src_ti]
            .clone();

        // Ensure unique title within destination TAB.
        let dst_titles: HashSet<String> = self.entries[dst_wi]
            .tabs
            .lock()
            .expect("entry tabs lock")
            .as_ref()
            .expect("loaded")
            .iter()
            .map(|t| t.title.clone())
            .collect();
        let mut final_title = moving.title.clone();
        if dst_titles.contains(&final_title) {
            let base = final_title.clone();
            for n in 2..=999 {
                let suffix = format!(" #{n}");
                let budget = TAB_TITLE_MAX_CHARS.saturating_sub(suffix.chars().count()).max(4);
                let trimmed: String = base.chars().take(budget).collect();
                let cand = format!("{}{suffix}", trimmed.trim_end());
                if !dst_titles.contains(&cand) {
                    final_title = cand;
                    break;
                }
            }
        }
        let title_changed = final_title != moving.title;
        moving.workspace_id = dest_ws.clone();
        moving.title = final_title.clone();

        // 1. Atomically reassign workspace ownership in SQLite first (preserves blocks/layouts/jobs).
        if !self.store.move_tab_to_workspace(tab, dest_ws)? {
            return Err(ModelError::UnknownTab(tab.clone()).into());
        }
        if title_changed {
            self.store.put_tab(&moving)?;
            moving.version += 1;
        }

        // 2. Update source workspace (`tab_order` & `active_tab`).
        let mut src_ws = self.entries[src_wi].ws_clone();
        src_ws.tab_order.retain(|t| t != tab);
        if src_ws.active_tab.as_ref() == Some(tab) || src_ws.active_tab.is_none() {
            let next = src_ti.min(src_ws.tab_order.len().saturating_sub(1));
            src_ws.active_tab = src_ws.tab_order.get(next).cloned();
        }
        self.persist_ws(&mut src_ws)?;

        // 3. Insert into destination workspace obeying `[pinned] ++ [normal]` tier order.
        let insert_idx = {
            let guard = self.entries[dst_wi].tabs.lock().expect("entry tabs lock");
            let tabs = guard.as_ref().expect("loaded");
            if moving.is_pinned() {
                tabs.iter().filter(|t| t.is_pinned()).count()
            } else {
                tabs.len()
            }
        };
        let mut dst_ws = self.entries[dst_wi].ws_clone();
        dst_ws.tab_order.retain(|t| t != tab);
        let clamped_idx = insert_idx.min(dst_ws.tab_order.len());
        dst_ws.tab_order.insert(clamped_idx, tab.clone());
        dst_ws.active_tab = Some(tab.clone());
        self.persist_ws(&mut dst_ws)?;

        // 4. Commit in-memory entries & renumber both workspaces.
        *self.entries[src_wi].ws.lock().expect("entry ws lock") = src_ws;
        self.entries[src_wi]
            .tabs
            .lock()
            .expect("entry tabs lock")
            .as_mut()
            .expect("loaded")
            .remove(src_ti);
        *self.entries[dst_wi].ws.lock().expect("entry ws lock") = dst_ws;
        {
            let mut guard = self.entries[dst_wi].tabs.lock().expect("entry tabs lock");
            let dst_tabs = guard.as_mut().expect("loaded");
            let idx = clamped_idx.min(dst_tabs.len());
            dst_tabs.insert(idx, moving);
        }
        self.tab_to_ws.insert(tab.clone(), dest_ws.clone());
        self.renumber_tabs(src_wi)?;
        self.renumber_tabs(dst_wi)?;

        // Activate destination workspace so the moved PAGE is immediately visible.
        let _ = self.activate(dest_ws);
        self.events.push(Ev::TabActivated {
            workspace: dest_ws.clone(),
            tab: tab.clone(),
        });

        Ok(crate::MoveTabOutcome {
            tab_id: tab.clone(),
            from_ws: src_ws_id,
            to_ws: dest_ws.clone(),
            title: final_title,
            moved: true,
        })
    }

    fn apply_tab_order(&mut self, wi: usize, ws: &WorkspaceId, order: Vec<TabId>) -> anyhow::Result<()> {
        let unchanged = {
            let guard = self.entries[wi].tabs.lock().expect("entry tabs lock");
            guard
                .as_ref()
                .expect("loaded")
                .iter()
                .map(|t| &t.id)
                .eq(order.iter())
        };
        if unchanged {
            return Ok(());
        }
        let mut cand = self.entries[wi].ws_clone();
        cand.tab_order = order.clone();
        self.persist_ws(&mut cand)?;
        *self.entries[wi].ws.lock().expect("entry ws lock") = cand;
        let rank: HashMap<&TabId, usize> = order.iter().enumerate().map(|(i, id)| (id, i)).collect();
        self.entries[wi]
            .tabs
            .lock()
            .expect("entry tabs lock")
            .as_mut()
            .expect("loaded")
            .sort_by_key(|t| rank.get(&t.id).copied().unwrap_or(usize::MAX));
        self.renumber_tabs(wi)?;
        self.events.push(Ev::TabsReordered {
            workspace: ws.clone(),
            order,
        });
        Ok(())
    }

    /// Re-read the branch of a worktree tab from git (Z-9) and persist it if it changed.
    /// Returns the current branch label (`None` for non-worktree tabs).
    pub fn refresh_branch(&mut self, tab: &TabId) -> anyhow::Result<Option<String>> {
        let (wi, ti) = self.locate_tab(tab)?;
        let mut cand = self.entries[wi]
            .tabs
            .lock()
            .expect("entry tabs lock")
            .as_ref()
            .expect("loaded")[ti]
            .clone();
        let TabKind::GitWorktree { branch, root, .. } = &mut cand.kind else {
            return Ok(None);
        };
        let now = git::current_branch(Path::new(root.as_str()))?;
        if *branch != now {
            branch.clone_from(&now);
            self.store.put_tab(&cand)?;
            cand.version += 1;
            self.entries[wi]
                .tabs
                .lock()
                .expect("entry tabs lock")
                .as_mut()
                .expect("loaded")[ti] = cand;
        }
        Ok(Some(now))
    }

    fn check_tab_room(&self, idx: usize) -> Result<(), ModelError> {
        let len = self.entries[idx]
            .tabs
            .lock()
            .expect("entry tabs lock")
            .as_ref()
            .map_or(0, Vec::len);
        if len >= self.limits.max_tabs_per_workspace {
            return Err(ModelError::TabLimit(self.limits.max_tabs_per_workspace));
        }
        Ok(())
    }

    fn locate_tab(&mut self, tab: &TabId) -> Result<(usize, usize), ModelError> {
        let ws_id = if let Some(ws) = self.tab_to_ws.get(tab).cloned() {
            Some(ws)
        } else {
            self.store.get_tab(tab)?.map(|t| t.workspace_id)
        };
        if let Some(ws) = ws_id
            && let Some(&wi) = self.ws_index.get(&ws)
        {
            self.ensure_loaded_idx(wi)?;
            if let Some(ti) = self.entries[wi]
                .tabs
                .lock()
                .expect("entry tabs lock")
                .as_ref()
                .and_then(|tabs| tabs.iter().position(|t| &t.id == tab))
            {
                return Ok((wi, ti));
            }
        }
        Err(ModelError::UnknownTab(tab.clone()))
    }

    /// Persist a new tab at the end of workspace `idx`, make it active, and emit events.
    fn push_tab(&mut self, idx: usize, mut tab: Tab) -> Result<TabId, ModelError> {
        let next_order = self.entries[idx]
            .tabs
            .lock()
            .expect("entry tabs lock")
            .as_ref()
            .map_or(0, Vec::len);
        tab.order = i64::try_from(next_order).unwrap_or(i64::MAX);
        let mut ws = self.entries[idx].ws_clone();
        ws.tab_order.push(tab.id.clone());
        ws.active_tab = Some(tab.id.clone());
        // Tab row first (FK parent exists); a crash before the workspace write leaves an
        // orphan row that `load` re-attaches at the end.
        self.store.put_tab(&tab)?;
        if let Err(e) = self.persist_ws(&mut ws) {
            if let Err(undo) = self.store.delete_tab(&tab.id) {
                tracing::warn!(error = %undo, "could not roll back a half-created tab");
            }
            return Err(e);
        }
        tab.version += 1;
        let id = tab.id.clone();
        let ws_id = ws.id.clone();
        self.events.push(Ev::TabOpened {
            workspace: ws_id.clone(),
            tab: id.clone(),
            kind: tab.kind.clone(),
        });
        self.events.push(Ev::TabActivated {
            workspace: ws_id.clone(),
            tab: id.clone(),
        });
        *self.entries[idx].ws.lock().expect("entry ws lock") = ws;
        self.entries[idx]
            .tabs
            .lock()
            .expect("entry tabs lock")
            .as_mut()
            .expect("loaded")
            .push(tab);
        self.tab_to_ws.insert(id.clone(), ws_id);
        Ok(id)
    }

    /// Make every tab's persisted `order` equal its index in ONE batched transaction (`CHR-017`).
    fn renumber_tabs(&mut self, wi: usize) -> Result<(), ModelError> {
        let mut updates: Vec<(TabId, i64)> = Vec::new();
        {
            let guard = self.entries[wi].tabs.lock().expect("entry tabs lock");
            if let Some(tabs) = guard.as_ref() {
                for (i, t) in tabs.iter().enumerate() {
                    let order = i64::try_from(i).unwrap_or(i64::MAX);
                    if t.order != order {
                        updates.push((t.id.clone(), order));
                    }
                }
            }
        }
        if updates.is_empty() {
            return Ok(());
        }
        self.store.batch_update_tab_orders(&updates)?;
        let mut guard = self.entries[wi].tabs.lock().expect("entry tabs lock");
        if let Some(tabs) = guard.as_mut() {
            for (i, t) in tabs.iter_mut().enumerate() {
                let order = i64::try_from(i).unwrap_or(i64::MAX);
                if t.order != order {
                    t.order = order;
                    t.version += 1;
                }
            }
        }
        Ok(())
    }
}

/// `make(n)` for the lowest `n >= 1` not `taken`.
fn lowest_free(make: impl Fn(usize) -> String, taken: impl Fn(&str) -> bool) -> String {
    (1..)
        .map(make)
        .find(|s| !taken(s))
        .unwrap_or_else(|| "term".to_owned())
}

fn path_text(p: &Path) -> Result<String, ModelError> {
    p.to_str()
        .map(str::to_owned)
        .ok_or_else(|| ModelError::UnsafeWorktreePath {
            path: p.to_path_buf(),
            reason: "path is not valid UTF-8",
        })
}

fn same_worktree_path(a: &Path, b: &Path) -> bool {
    let norm =
        |p: &Path| zenterm_view_api::platform::strip_verbatim_str(&p.to_string_lossy()).replace('\\', "/");
    let (a, b) = (norm(a), norm(b));
    if cfg!(windows) {
        a.eq_ignore_ascii_case(&b)
    } else {
        a == b
    }
}

/// The managed directory `<root>/.zenterm-worktrees`, which must be a real (non-symlink)
/// directory that canonicalizes to itself. Created if missing when `create` is set; the
/// flag in the result tells whether this call created it.
fn managed_dir(root: &Path, create: bool) -> Result<(PathBuf, bool), ModelError> {
    let dir = root.join(WORKTREES_DIR);
    let mut created = false;
    let unsafe_dir = |reason| ModelError::UnsafeWorktreePath {
        path: dir.clone(),
        reason,
    };
    match std::fs::symlink_metadata(&dir) {
        Ok(md) if md.file_type().is_symlink() => return Err(unsafe_dir("is a symlink")),
        Ok(md) if !md.is_dir() => return Err(unsafe_dir("is not a directory")),
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && create => {
            std::fs::create_dir(&dir).map_err(|_| unsafe_dir("could not be created"))?;
            created = true;
        }
        Err(_) => return Err(unsafe_dir("is not accessible")),
    }
    match std::fs::canonicalize(&dir) {
        Ok(c) if zenterm_view_api::platform::strip_verbatim_path(&c) == dir => Ok((dir, created)),
        _ => Err(unsafe_dir("escapes the workspace root")),
    }
}

/// Validate and return the destination `<root>/.zenterm-worktrees/<name>` (which must not
/// exist) and whether the managed directory was created by this call.
fn prepare_worktree_dest(root: &Path, name: &str) -> Result<(PathBuf, bool), ModelError> {
    let (dir, created) = managed_dir(root, true)?;
    let dest = dir.join(name);
    match std::fs::symlink_metadata(&dest) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok((dest, created)),
        Ok(_) => Err(ModelError::WorktreeExists(name.to_owned())),
        Err(_) => Err(ModelError::UnsafeWorktreePath {
            path: dest,
            reason: "is not accessible",
        }),
    }
}

/// Remove the managed worktree `wt` of tab `name` unless it is dirty and not `force`d.
/// Returns `Some(changed_files)` when refused. A directory that is already gone is pruned;
/// a directory that is not a registered worktree of this repository is left untouched.
fn remove_worktree(root: &Path, name: &str, wt: &Path, force: bool) -> Result<Option<usize>, ModelError> {
    let expected = root.join(WORKTREES_DIR).join(name);
    if wt != expected {
        return Err(ModelError::UnsafeWorktreePath {
            path: wt.to_path_buf(),
            reason: "is not the managed worktree path",
        });
    }
    match std::fs::symlink_metadata(wt) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if let Err(err) = git::worktree_prune(root) {
                tracing::warn!(error = %err, "git worktree prune failed");
            }
            return Ok(None);
        }
        Ok(md) if md.is_dir() && !md.file_type().is_symlink() => {}
        _ => {
            return Err(ModelError::UnsafeWorktreePath {
                path: wt.to_path_buf(),
                reason: "is not a real directory",
            });
        }
    }
    managed_dir(root, false)?;
    if !git::registered_worktrees(root)?
        .iter()
        .any(|p| same_worktree_path(p, wt))
    {
        tracing::warn!(path = %wt.display(), "not a registered worktree; leaving it on disk");
        return Ok(None);
    }
    let changed = git::dirty_count(wt)?;
    if changed > 0 && !force {
        return Ok(Some(changed));
    }
    git::worktree_remove(root, wt, changed > 0)?;
    Ok(None)
}

/// Best-effort removal of a worktree we just created when a later step failed.
fn rollback_worktree(root: &Path, dest: &Path) {
    if let Err(e) = git::worktree_remove(root, dest, false) {
        tracing::warn!(error = %e, path = %dest.display(), "could not roll back worktree");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MAX_TABS_PER_WORKSPACE;
    use crate::OpenOutcome;
    use std::process::Command;
    use std::sync::Arc;
    use zenterm_core::ConnectionRef;
    use zenterm_store::Store;

    fn run_git(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }

    fn repo() -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        for a in [
            &["init", "-q", "-b", "main"][..],
            &["config", "user.email", "t@t"],
            &["config", "user.name", "t"],
        ] {
            run_git(d.path(), a);
        }
        std::fs::write(d.path().join("README"), "x").unwrap();
        run_git(d.path(), &["add", "."]);
        run_git(d.path(), &["commit", "-qm", "init"]);
        d
    }

    fn open(dir: &Path) -> (Arc<Store>, WorkspaceModel, WorkspaceId) {
        let store = Arc::new(Store::open_in_memory().unwrap());
        let mut m = WorkspaceModel::load(store.clone()).unwrap();
        let OpenOutcome::Opened(ws) = m.open_folder(dir, ConnectionRef::Local).unwrap() else {
            panic!()
        };
        m.drain_events();
        (store, m, ws)
    }

    fn canon(p: &Path) -> PathBuf {
        zenterm_view_api::platform::strip_verbatim_path(&p.canonicalize().unwrap())
    }

    #[test]
    fn term_tabs_get_unique_titles_and_follow_neighbour_on_close() {
        let d = tempfile::tempdir().unwrap();
        let (store, mut m, ws) = open(d.path());
        let a = m.new_term_tab(&ws).unwrap();
        let b = m.new_term_tab(&ws).unwrap();
        let c = m.new_term_tab(&ws).unwrap();
        let titles: Vec<_> = m.tabs(&ws).into_iter().map(|t| t.title).collect();
        assert_eq!(titles, ["main", "term 1", "term 2", "term 3"]);
        m.activate_tab(&b).unwrap();
        assert_eq!(m.close_tab(&b, false).unwrap(), TabCloseOutcome::Closed);
        assert_eq!(m.active_tab(&ws).unwrap().id, c, "right neighbour");
        assert_eq!(m.close_tab(&c, false).unwrap(), TabCloseOutcome::Closed);
        assert_eq!(m.active_tab(&ws).unwrap().id, a, "left neighbour");
        let n = m.new_term_tab(&ws).unwrap();
        assert_eq!(m.tabs(&ws).last().unwrap().title, "term 2");
        assert!(store.get_tab(&b).unwrap().is_none());
        let orders: Vec<_> = store.list_tabs(&ws).unwrap().iter().map(|t| t.order).collect();
        assert_eq!(orders, [0, 1, 2]);
        assert_eq!(
            WorkspaceModel::load(store).unwrap().active_tab(&ws).unwrap().id,
            n
        );
        assert!(m.close_tab(&TabId::new("tab-x"), false).is_err());
    }

    #[test]
    fn tab_limit_and_first_page_behaves_like_any_other() {
        let d = tempfile::tempdir().unwrap();
        let (_s, mut m, ws) = open(d.path());
        for _ in 1..MAX_TABS_PER_WORKSPACE {
            m.new_term_tab(&ws).unwrap();
        }
        let err = m.new_term_tab(&ws).unwrap_err();
        assert!(matches!(
            err.downcast_ref::<ModelError>(),
            Some(ModelError::TabLimit(32))
        ));
        let ids: Vec<_> = m.tabs(&ws).into_iter().map(|t| t.id).collect();
        let first = ids[0].clone();
        // First page can move freely with other normal pages.
        let mut moved = ids.clone();
        moved.swap(0, 1);
        m.reorder_tabs(&ws, &moved).unwrap();
        assert_eq!(m.tabs(&ws).into_iter().map(|t| t.id).collect::<Vec<_>>(), moved);
        let mut rev = moved.clone();
        rev.reverse();
        m.reorder_tabs(&ws, &rev).unwrap();
        assert_eq!(m.tabs(&ws).into_iter().map(|t| t.id).collect::<Vec<_>>(), rev);
        assert!(m.reorder_tabs(&ws, &rev[..3]).is_err());
        // First page can close when other pages exist.
        assert_eq!(m.close_tab(&first, false).unwrap(), TabCloseOutcome::Closed);
        // Only the last remaining page refuses close.
        while m.tabs(&ws).len() > 1 {
            let victim = m.tabs(&ws)[0].id.clone();
            assert_eq!(m.close_tab(&victim, false).unwrap(), TabCloseOutcome::Closed);
        }
        let sole = m.tabs(&ws)[0].id.clone();
        assert_eq!(m.close_tab(&sole, true).unwrap(), TabCloseOutcome::RefusedMain);
    }

    #[test]
    fn rename_tab_rules() {
        let d = tempfile::tempdir().unwrap();
        let (store, mut m, ws) = open(d.path());
        let t = m.new_term_tab(&ws).unwrap();
        m.rename_tab(&t, "  build  ").unwrap();
        assert!(m.rename_tab(&t, "main").is_err(), "duplicate");
        assert!(m.rename_tab(&t, "  ").is_err(), "empty");
        assert!(m.rename_tab(&t, "x\u{7}").is_err(), "control");
        assert!(m.rename_tab(&t, &"x".repeat(TAB_TITLE_MAX_CHARS + 1)).is_err());
        assert_eq!(store.get_tab(&t).unwrap().unwrap().title, "build");
        let ev = m.drain_events();
        assert!(ev.contains(&Ev::TabRenamed {
            tab: t,
            title: "build".into()
        }));
    }

    #[test]
    fn worktree_lifecycle_branch_from_git_and_dirty_guard() {
        let r = repo();
        let (store, mut m, ws) = open(r.path());
        let wt = m.new_worktree_tab(&ws, "feat").unwrap();
        let dir = canon(r.path()).join(".zenterm-worktrees").join("feat");
        assert!(dir.join("README").exists());
        let tab = m.tabs(&ws).into_iter().find(|t| t.id == wt).unwrap();
        assert_eq!(tab.branch(), Some("feat"));
        assert_eq!(tab.root_path, dir.to_str().unwrap());
        // The managed dir never shows up as untracked in the main checkout.
        assert_eq!(run_git(r.path(), &["status", "--porcelain"]), "");
        assert!(m.new_worktree_tab(&ws, "feat").is_err(), "duplicate name");

        // Rename changes only the label; the branch is read from git.
        m.rename_tab(&wt, "work").unwrap();
        run_git(&dir, &["checkout", "-q", "-b", "other"]);
        assert_eq!(m.refresh_branch(&wt).unwrap().as_deref(), Some("other"));
        let t = store.get_tab(&wt).unwrap().unwrap();
        assert_eq!((t.title.as_str(), t.branch()), ("work", Some("other")));

        std::fs::write(dir.join("wip.txt"), "x").unwrap();
        assert_eq!(
            m.close_tab(&wt, false).unwrap(),
            TabCloseOutcome::RefusedDirty { changed_files: 1 }
        );
        assert!(dir.join("wip.txt").exists());
        assert_eq!(m.tabs(&ws).len(), 2);
        assert_eq!(m.close_tab(&wt, true).unwrap(), TabCloseOutcome::Closed);
        assert!(!dir.exists(), "forced close removes the worktree");
        // Branches are never deleted.
        run_git(r.path(), &["show-ref", "--verify", "refs/heads/feat"]);
        assert_eq!(m.tabs(&ws).len(), 1);
    }

    #[test]
    fn existing_branch_is_attached_and_clean_close_removes() {
        let r = repo();
        run_git(r.path(), &["branch", "topic"]);
        let (_s, mut m, ws) = open(r.path());
        let wt = m.new_worktree_tab(&ws, "topic").unwrap();
        let dir = canon(r.path()).join(".zenterm-worktrees/topic");
        assert_eq!(run_git(&dir, &["branch", "--show-current"]).trim(), "topic");
        assert_eq!(m.close_tab(&wt, false).unwrap(), TabCloseOutcome::Closed);
        assert!(!dir.exists());
    }

    #[test]
    fn deleted_worktree_dir_still_closes() {
        let r = repo();
        let (_s, mut m, ws) = open(r.path());
        let wt = m.new_worktree_tab(&ws, "gone").unwrap();
        std::fs::remove_dir_all(canon(r.path()).join(".zenterm-worktrees/gone")).unwrap();
        assert_eq!(m.close_tab(&wt, false).unwrap(), TabCloseOutcome::Closed);
        assert!(!run_git(r.path(), &["worktree", "list"]).contains("gone"));
    }

    #[test]
    fn worktree_refusals_spawn_nothing_harmful() {
        let r = repo();
        let (_s, mut m, ws) = open(r.path());
        for bad in ["a b", "../x", "-f", "--help", "$(id)", "x.lock", "HEAD"] {
            assert!(m.new_worktree_tab(&ws, bad).is_err(), "{bad}");
        }
        assert!(
            !r.path().join(".zenterm-worktrees").exists(),
            "rejected before touching disk"
        );

        #[cfg(unix)]
        {
            // A symlinked managed dir is refused (E-10).
            let elsewhere = tempfile::tempdir().unwrap();
            std::os::unix::fs::symlink(elsewhere.path(), r.path().join(".zenterm-worktrees")).unwrap();
            let err = m.new_worktree_tab(&ws, "ok").unwrap_err();
            assert!(matches!(
                err.downcast_ref::<ModelError>(),
                Some(ModelError::UnsafeWorktreePath { .. })
            ));
            assert_eq!(std::fs::read_dir(elsewhere.path()).unwrap().count(), 0);
        }
    }

    #[test]
    fn non_git_folder_fails_cleanly() {
        let d = tempfile::tempdir().unwrap();
        let (_s, mut m, ws) = open(d.path());
        assert!(m.new_worktree_tab(&ws, "wt").is_err());
        assert_eq!(m.tabs(&ws).len(), 1);
        assert!(!d.path().join(WORKTREES_DIR).exists());
    }

    #[test]
    fn pin_and_send_tab_to_back_preserve_tier_and_allow_same_tier_reorder() {
        let d = tempfile::tempdir().unwrap();
        let (store, mut m, ws) = open(d.path());
        let first = m.tabs(&ws)[0].id.clone();
        let a = m.new_term_tab(&ws).unwrap();
        let b = m.new_term_tab(&ws).unwrap();
        let c = m.new_term_tab(&ws).unwrap();
        let e = m.new_term_tab(&ws).unwrap();
        let ids = |m: &WorkspaceModel| m.tabs(&ws).into_iter().map(|t| t.id).collect::<Vec<_>>();

        // First page can be pinned and pushed to back just like any other page.
        m.pin_tab(&first, true).unwrap();
        assert!(m.tabs(&ws)[0].is_pinned());
        m.send_tab_to_back(&first).unwrap();
        assert_eq!(ids(&m), vec![a.clone(), b.clone(), c.clone(), e.clone(), first.clone()]);
        assert!(!m.tabs(&ws).last().unwrap().is_pinned());

        // Pin c then e -> [c(P), e(P), a, b, first].
        m.pin_tab(&c, true).unwrap();
        m.pin_tab(&e, true).unwrap();
        assert_eq!(ids(&m), vec![c.clone(), e.clone(), a.clone(), b.clone(), first.clone()]);

        // Same-tier reorders work in both pinned and normal tiers (including index 0!).
        m.reorder_tabs(&ws, &[e.clone(), c.clone(), first.clone(), b.clone(), a.clone()])
            .unwrap();
        assert_eq!(ids(&m), vec![e.clone(), c.clone(), first.clone(), b.clone(), a.clone()]);

        // Cross-tier reorder is rejected.
        assert!(
            m.reorder_tabs(&ws, &[e.clone(), b.clone(), c.clone(), first.clone(), a.clone()])
                .is_err()
        );

        // Push pinned tab e to back unpins it and moves it to the end without closing.
        m.send_tab_to_back(&e).unwrap();
        assert_eq!(ids(&m), vec![c.clone(), first.clone(), b.clone(), a.clone(), e.clone()]);
        assert!(!m.tabs(&ws).last().unwrap().is_pinned());
        assert!(m.tabs(&ws)[0].is_pinned());

        // Persisted cleanly across reload.
        let m2 = WorkspaceModel::load(store).unwrap();
        assert_eq!(ids(&m2), ids(&m));
        assert!(m2.tabs(&ws)[0].is_pinned());
    }

    #[test]
    fn remote_workspace_has_no_worktrees() {
        let store = Arc::new(Store::open_in_memory().unwrap());
        let mut m = WorkspaceModel::load(store).unwrap();
        let ssh: ConnectionRef = "ssh://box".parse().unwrap();
        let OpenOutcome::Opened(ws) = m.open_folder(Path::new("/srv"), ssh).unwrap() else {
            panic!()
        };
        let err = m.new_worktree_tab(&ws, "wt").unwrap_err();
        assert!(matches!(
            err.downcast_ref::<ModelError>(),
            Some(ModelError::RemoteUnsupported(_))
        ));
    }

    #[test]
    fn move_tab_to_workspace_preserves_id_handles_duplicate_title_and_guards_sole_page() {
        let d1 = tempfile::tempdir().unwrap();
        let d2 = tempfile::tempdir().unwrap();
        let (store, mut m, ws1) = open(d1.path());
        let OpenOutcome::Opened(ws2) = m.open_folder(d2.path(), ConnectionRef::Local).unwrap() else {
            panic!()
        };
        // Sole page in ws1 cannot be moved out.
        let sole = m.tabs(&ws1)[0].id.clone();
        assert!(m.move_tab_to_workspace(&sole, &ws2).is_err());

        // Add a second page in ws1 with the same title as ws2's existing page ("main").
        let p2 = m.new_term_tab(&ws1).unwrap();
        m.rename_tab(&p2, "shared").unwrap();
        let ws2_dup = m.new_term_tab(&ws2).unwrap();
        m.rename_tab(&ws2_dup, "shared").unwrap();

        let out = m.move_tab_to_workspace(&p2, &ws2).expect("move page");
        assert!(out.moved);
        assert_eq!(out.tab_id, p2);
        assert_eq!(out.from_ws, ws1);
        assert_eq!(out.to_ws, ws2);
        assert_eq!(out.title, "shared #2");
        assert_eq!(m.workspace_of_tab(&p2), Some(ws2.clone()));
        assert_eq!(m.tabs(&ws1).len(), 1);
        assert_eq!(m.tabs(&ws2).len(), 3);

        // Persisted cleanly across reload.
        let m2 = WorkspaceModel::load(store).unwrap();
        assert_eq!(m2.tabs(&ws1).len(), 1);
        assert_eq!(m2.tabs(&ws2).len(), 3);
        assert!(m2.tabs(&ws2).iter().any(|t| t.id == p2 && t.title == "shared #2"));
    }
}
