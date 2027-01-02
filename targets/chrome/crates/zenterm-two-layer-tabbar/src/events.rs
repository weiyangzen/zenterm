//! Events the bar emits, the pure keyboard-route → event mapping, and a host helper that
//! applies events to a [`WorkspaceModel`].

use crate::geometry::{moved, wrap_step, wrap_step_in_range};
use crate::keys::{ChromeRoute, L1Action, L2Action, PaneAction};
use crate::labels::default_worktree_name;
use crate::snapshot::TabBarSnapshot;
use zenterm_core::{TabId, TabKind, WorkspaceId};
use zenterm_workspace_model::{CloseOutcome, TabCloseOutcome, WorkspaceModel};

/// What a pointer gesture landed on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TabHit {
    /// A Layer-1 card.
    Workspace(WorkspaceId),
    /// A Layer-2 tab.
    Tab(TabId),
}

/// Requests emitted by the bar. The host applies them (see [`apply_event`]) and pushes a
/// fresh [`TabBarSnapshot`] back.
#[derive(Clone, Debug, PartialEq)]
pub enum TabBarEvent {
    /// Activate a workspace.
    SelectWorkspace(WorkspaceId),
    /// Close a workspace (`[×]`, middle-click, `Cmd+Opt+W`).
    CloseWorkspace(WorkspaceId),
    /// Open the directory / SSH picker (`[+]`, `Cmd+Shift+O`).
    OpenFolder,
    /// Commit an inline alias rename (already validated).
    RenameWorkspace {
        /// Card.
        id: WorkspaceId,
        /// New alias.
        alias: String,
    },
    /// New Layer-1 order after a drag or `Cmd+Opt+Shift+←/→`.
    ReorderWorkspaces(Vec<WorkspaceId>),
    /// Pin or unpin a Layer-1 TAB (`CHR-025`).
    TogglePinWorkspace(WorkspaceId),
    /// Non-destructively push a Layer-1 TAB to the end of the strip (`CHR-025`).
    SendWorkspaceToBack(WorkspaceId),
    /// Activate a tab.
    SelectTab(TabId),
    /// Close a tab (never `Main`).
    CloseTab(TabId),
    /// New terminal tab (`[+]`, `Cmd+T`).
    NewTermTab,
    /// New worktree tab (`[▾ +wt]`, `Cmd+Shift+T`).
    NewWorktreeTab,
    /// Commit an inline tab rename (already validated).
    RenameTab {
        /// Tab.
        id: TabId,
        /// New title.
        title: String,
    },
    /// New Layer-2 order after a drag (`Main` stays first).
    ReorderTabs(Vec<TabId>),
    /// Pin or unpin a non-Main Layer-2 PAGE (`CHR-025`).
    TogglePinTab(TabId),
    /// Non-destructively push a non-Main Layer-2 PAGE to the end of the strip (`CHR-025`).
    SendTabToBack(TabId),
    /// Move a Layer-2 PAGE into another Layer-1 TAB (via drag-and-drop or Import PAGE ID).
    MoveTabToWorkspace {
        /// PAGE being moved.
        tab: TabId,
        /// Destination Layer-1 TAB.
        workspace: WorkspaceId,
    },
    /// Right-click: the host shows its context menu (Rename…, Environment…, Close).
    ContextMenu {
        /// Target.
        target: TabHit,
        /// Window position in logical px.
        x: f32,
        /// Window position in logical px.
        y: f32,
    },
    /// An inline rename closed explicitly via `Enter` or `Escape`; the host should return
    /// keyboard focus to the active block (`CHR-019`).
    RenameEnded,
    /// A pane route the bar does not own, forwarded to the canvas.
    Pane(PaneAction),
}

/// Map a keyboard route onto bar events for the current snapshot (pure).
///
/// `L2Action::CloseActive` maps to closing the active tab when it is closable; hosts that
/// close panes first should intercept it before calling this.
pub fn route_to_events(snap: &TabBarSnapshot, route: &ChromeRoute) -> Vec<TabBarEvent> {
    let ws_ids = || snap.workspaces.iter().map(|c| c.id.clone()).collect::<Vec<_>>();
    let n_ws = snap.workspaces.len();
    let n_tabs = snap.tabs.len();
    let select_ws = |i: usize| {
        snap.workspaces
            .get(i)
            .map(|c| TabBarEvent::SelectWorkspace(c.id.clone()))
    };
    let select_tab = |i: usize| snap.tabs.get(i).map(|t| TabBarEvent::SelectTab(t.id.clone()));
    let ev = match route {
        ChromeRoute::Terminal => None,
        ChromeRoute::Pane(p) => Some(TabBarEvent::Pane(p.clone())),
        ChromeRoute::L1(a) => match a {
            L1Action::Jump(i) => select_ws(*i),
            L1Action::Prev | L1Action::Next => snap
                .active_workspace
                .and_then(|cur| select_ws(wrap_step(cur, n_ws, matches!(a, L1Action::Next), 0))),
            L1Action::OpenFolder => Some(TabBarEvent::OpenFolder),
            L1Action::MoveLeft | L1Action::MoveRight => snap.active_workspace.and_then(|cur| {
                let (lo, hi) = snap.l1_drag_range(cur);
                let to = wrap_step_in_range(cur, lo, hi + 1, matches!(a, L1Action::MoveRight));
                (to != cur).then(|| TabBarEvent::ReorderWorkspaces(moved(&ws_ids(), cur, to)))
            }),
            L1Action::Close => snap
                .active_card()
                .map(|c| TabBarEvent::CloseWorkspace(c.id.clone())),
        },
        ChromeRoute::L2(a) => match a {
            L2Action::Jump(i) => select_tab(*i),
            L2Action::Prev | L2Action::Next => snap
                .active_tab
                .and_then(|cur| select_tab(wrap_step(cur, n_tabs, matches!(a, L2Action::Next), 0))),
            L2Action::NewTermTab => Some(TabBarEvent::NewTermTab),
            L2Action::NewWorktreeTab => Some(TabBarEvent::NewWorktreeTab),
            L2Action::MoveLeft | L2Action::MoveRight => snap.active_tab.and_then(|cur| {
                // Wraps strictly within the PAGE's tier (pinned among pinned, normal among normal).
                let (lo, hi) = snap.l2_drag_range(cur);
                let to = wrap_step_in_range(cur, lo, hi + 1, matches!(a, L2Action::MoveRight));
                let ids: Vec<_> = snap.tabs.iter().map(|t| t.id.clone()).collect();
                (to != cur).then(|| TabBarEvent::ReorderTabs(moved(&ids, cur, to)))
            }),
            L2Action::CloseActive | L2Action::ClosePage => (snap.tabs.len() > 1)
                .then(|| snap.active_item())
                .flatten()
                .map(|t| TabBarEvent::CloseTab(t.id.clone())),
        },
    };
    ev.into_iter().collect()
}

/// Result of [`apply_event`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Applied {
    /// The model changed (or the event was a no-op for it).
    Done,
    /// Outcome of a workspace close (the host handles quit confirmation).
    Workspace(CloseOutcome),
    /// Outcome of a tab close (the host handles the dirty-worktree sheet).
    Tab(TabCloseOutcome),
    /// Host-level request the model does not own (picker, context menu, pane routes).
    Host,
}

/// Apply a bar event to the model with the safe defaults: workspace close never confirms
/// quitting, tab close never forces removal of a dirty worktree.
pub fn apply_event(model: &mut WorkspaceModel, ev: &TabBarEvent) -> anyhow::Result<Applied> {
    let active = || {
        model
            .active_id()
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("no active workspace"))
    };
    Ok(match ev {
        TabBarEvent::SelectWorkspace(id) => {
            model.activate(id)?;
            Applied::Done
        }
        TabBarEvent::CloseWorkspace(id) => Applied::Workspace(model.close_workspace(id, false)?),
        TabBarEvent::RenameWorkspace { id, alias } => {
            model.rename(id, alias)?;
            Applied::Done
        }
        TabBarEvent::ReorderWorkspaces(order) => {
            model.reorder(order)?;
            Applied::Done
        }
        TabBarEvent::TogglePinWorkspace(id) => {
            let pinned = model
                .workspaces()
                .iter()
                .find(|w| &w.id == id)
                .is_some_and(|w| w.is_pinned());
            model.pin_workspace(id, !pinned)?;
            Applied::Done
        }
        TabBarEvent::SendWorkspaceToBack(id) => {
            model.send_workspace_to_back(id)?;
            Applied::Done
        }
        TabBarEvent::SelectTab(id) => {
            model.activate_tab(id)?;
            Applied::Done
        }
        TabBarEvent::CloseTab(id) => Applied::Tab(model.close_tab(id, false)?),
        TabBarEvent::NewTermTab => {
            let ws = active()?;
            model.new_term_tab(&ws)?;
            Applied::Done
        }
        TabBarEvent::NewWorktreeTab => {
            let ws = active()?;
            let tabs = model.tabs(&ws);
            let names: Vec<&str> = tabs
                .iter()
                .flat_map(|t| match &t.kind {
                    TabKind::GitWorktree { name, branch, .. } => {
                        vec![t.title.as_str(), name.as_str(), branch.as_str()]
                    }
                    _ => vec![t.title.as_str()],
                })
                .collect();
            let name = default_worktree_name(names.iter().copied());
            model.new_worktree_tab(&ws, &name)?;
            Applied::Done
        }
        TabBarEvent::RenameTab { id, title } => {
            model.rename_tab(id, title)?;
            Applied::Done
        }
        TabBarEvent::ReorderTabs(order) => {
            let ws = active()?;
            model.reorder_tabs(&ws, order)?;
            Applied::Done
        }
        TabBarEvent::TogglePinTab(id) => {
            let ws = active()?;
            let pinned = model
                .tabs(&ws)
                .iter()
                .find(|t| &t.id == id)
                .is_some_and(|t| t.is_pinned());
            model.pin_tab(id, !pinned)?;
            Applied::Done
        }
        TabBarEvent::SendTabToBack(id) => {
            model.send_tab_to_back(id)?;
            Applied::Done
        }
        TabBarEvent::MoveTabToWorkspace { tab, workspace } => {
            model.move_tab_to_workspace(tab, workspace)?;
            Applied::Done
        }
        TabBarEvent::OpenFolder
        | TabBarEvent::ContextMenu { .. }
        | TabBarEvent::RenameEnded
        | TabBarEvent::Pane(_) => Applied::Host,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snapshot::{L1Card, L2Item, L2Kind, LiveState, TabStatus};
    use std::sync::Arc;
    use zenterm_core::{AccentToken, ConnectionRef};

    fn snap() -> TabBarSnapshot {
        let card = |i: usize| L1Card {
            id: WorkspaceId::new(format!("ws-{i}")),
            label: format!("w{i}"),
            accent: AccentToken::nth(i),
            attention: 0,
            connection: ConnectionRef::Local,
            missing: false,
            env: None,
            pinned: false,
        };
        let tab = |i: usize, kind: L2Kind| L2Item {
            id: TabId::new(format!("tab-{i}")),
            kind,
            title: format!("t{i}"),
            status: TabStatus::Idle,
            cwd: None,
            env: None,
            pinned: false,
        };
        TabBarSnapshot {
            workspaces: (0..3).map(card).collect(),
            active_workspace: Some(0),
            tabs: vec![tab(0, L2Kind::Main), tab(1, L2Kind::Term)],
            active_tab: Some(0),
            home: None,
        }
    }

    #[test]
    fn layer_one_routes() {
        let s = snap();
        let ws = |i: usize| WorkspaceId::new(format!("ws-{i}"));
        assert_eq!(
            route_to_events(&s, &ChromeRoute::L1(L1Action::Jump(2))),
            vec![TabBarEvent::SelectWorkspace(ws(2))]
        );
        assert!(route_to_events(&s, &ChromeRoute::L1(L1Action::Jump(7))).is_empty());
        assert_eq!(
            route_to_events(&s, &ChromeRoute::L1(L1Action::Prev)),
            vec![TabBarEvent::SelectWorkspace(ws(2))],
            "prev wraps"
        );
        assert_eq!(
            route_to_events(&s, &ChromeRoute::L1(L1Action::MoveLeft)),
            vec![TabBarEvent::ReorderWorkspaces(vec![ws(1), ws(2), ws(0)])],
            "move wraps"
        );
        assert_eq!(
            route_to_events(&s, &ChromeRoute::L1(L1Action::Close)),
            vec![TabBarEvent::CloseWorkspace(ws(0))]
        );
    }

    #[test]
    fn layer_two_routes_treat_first_page_like_any_other() {
        let mut s = snap();
        assert_eq!(
            route_to_events(&s, &ChromeRoute::L2(L2Action::CloseActive)),
            vec![TabBarEvent::CloseTab(TabId::new("tab-0"))]
        );
        assert_eq!(
            route_to_events(&s, &ChromeRoute::L2(L2Action::MoveRight)),
            vec![TabBarEvent::ReorderTabs(vec![
                TabId::new("tab-1"),
                TabId::new("tab-0")
            ])]
        );
        s.active_tab = Some(1);
        assert_eq!(
            route_to_events(&s, &ChromeRoute::L2(L2Action::CloseActive)),
            vec![TabBarEvent::CloseTab(TabId::new("tab-1"))]
        );
        assert_eq!(
            route_to_events(&s, &ChromeRoute::L2(L2Action::Next)),
            vec![TabBarEvent::SelectTab(TabId::new("tab-0"))]
        );
        assert_eq!(route_to_events(&s, &ChromeRoute::Terminal), vec![]);
        assert_eq!(
            route_to_events(&s, &ChromeRoute::Pane(PaneAction::Search)),
            vec![TabBarEvent::Pane(PaneAction::Search)]
        );
        // Sole remaining page does not emit CloseTab.
        s.tabs.truncate(1);
        s.active_tab = Some(0);
        assert!(route_to_events(&s, &ChromeRoute::L2(L2Action::CloseActive)).is_empty());
    }

    #[test]
    fn apply_event_drives_the_model() {
        let store = Arc::new(zenterm_store::Store::open_in_memory().expect("store"));
        let mut model = WorkspaceModel::load(store).expect("model");
        let dirs: Vec<_> = (0..2).map(|_| tempfile::tempdir().expect("tmp")).collect();
        for d in &dirs {
            model.open_folder(d.path(), ConnectionRef::Local).expect("open");
        }
        let snap = TabBarSnapshot::from_model(&model, &LiveState::default());
        let order: Vec<_> = snap.workspaces.iter().rev().map(|c| c.id.clone()).collect();
        assert_eq!(
            apply_event(&mut model, &TabBarEvent::ReorderWorkspaces(order.clone())).expect("reorder"),
            Applied::Done
        );
        assert_eq!(
            model
                .workspaces()
                .iter()
                .map(|w| w.id.clone())
                .collect::<Vec<_>>(),
            order
        );
        apply_event(&mut model, &TabBarEvent::NewTermTab).expect("new tab");
        let ws = model.active_id().cloned().expect("active");
        assert_eq!(model.tabs(&ws).len(), 2);
        let first = model.tabs(&ws)[0].id.clone();
        assert_eq!(
            apply_event(&mut model, &TabBarEvent::CloseTab(first)).expect("close first"),
            Applied::Tab(TabCloseOutcome::Closed)
        );
        let sole = model.tabs(&ws)[0].id.clone();
        assert_eq!(
            apply_event(&mut model, &TabBarEvent::CloseTab(sole)).expect("close sole"),
            Applied::Tab(TabCloseOutcome::RefusedMain)
        );
        assert_eq!(
            apply_event(&mut model, &TabBarEvent::OpenFolder).expect("host"),
            Applied::Host
        );
    }
}
