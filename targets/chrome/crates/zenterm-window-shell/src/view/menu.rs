//! The TAB (Layer 1) / PAGE (Layer 2) / Pane (Grid) context menus:
//! Rename…, Environment…, Copy ID, Import ID…, Pin/Unpin, Push to Back, Archive, Close.

use super::pane::elevation;
use super::{ContextMenu, ImportTarget, PaneContextMenu, WindowShell};
use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, MouseButton, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, anchored, deferred, div, point, prelude::FluentBuilder, px,
};
use zenterm_two_layer_tabbar::{TabBarEvent, TabHit};

/// One TAB / PAGE menu entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum MenuAction {
    Rename,
    Environment,
    CopyId,
    ImportId,
    TogglePin,
    SendToBack,
    Close,
}

/// One Pane (Grid) header menu entry.
#[derive(Clone, Debug, PartialEq, Eq)]
enum PaneMenuAction {
    CopyGridNum,
    CopyBlockId,
    TogglePin,
    Minimize,
    Archive,
    Close,
}

/// Width of the menu (canon: popovers on the 4 px grid).
const MENU_W: f32 = 224.0;

/// Entries for `target`: Copy/Import ID, Pin & Push-to-Back are always available;
/// Close is included whenever `closable` is true (always for TAB, whenever >1 PAGE for PAGE).
pub(crate) fn menu_items(target: &TabHit, closable: bool, pinned: bool) -> Vec<(MenuAction, &'static str)> {
    let mut items = vec![
        (MenuAction::Rename, "Rename…"),
        (MenuAction::Environment, "Environment…"),
    ];
    match target {
        TabHit::Tab(_) => {
            items.push((MenuAction::CopyId, "Copy PAGE ID"));
            items.push((MenuAction::ImportId, "Import Grid ID…"));
        }
        TabHit::Workspace(_) => {
            items.push((MenuAction::ImportId, "Import PAGE ID…"));
        }
    }
    items.push((
        MenuAction::TogglePin,
        match (target, pinned) {
            (TabHit::Workspace(_), false) => "Pin TAB",
            (TabHit::Workspace(_), true) => "Unpin TAB",
            (TabHit::Tab(_), false) => "Pin PAGE",
            (TabHit::Tab(_), true) => "Unpin PAGE",
        },
    ));
    items.push((
        MenuAction::SendToBack,
        match target {
            TabHit::Workspace(_) => "Push TAB to Back",
            TabHit::Tab(_) => "Push PAGE to Back",
        },
    ));
    if closable {
        items.push((
            MenuAction::Close,
            match target {
                TabHit::Workspace(_) => "Close TAB",
                TabHit::Tab(_) => "Close PAGE",
            },
        ));
    }
    items
}

impl WindowShell {
    fn run_menu(&mut self, target: TabHit, action: MenuAction, window: &mut Window, cx: &mut Context<Self>) {
        self.context_menu = None;
        match action {
            MenuAction::Rename => self.tabbar.update(cx, |b, cx| b.begin_rename(target, window, cx)),
            MenuAction::Environment => self.open_settings(Some(target), window, cx),
            MenuAction::CopyId => {
                if let TabHit::Tab(id) = target {
                    self.copy_page_id(&id, cx);
                }
            }
            MenuAction::ImportId => {
                let snap = self.tabbar.read(cx).snapshot().clone();
                let import_target = match target {
                    TabHit::Tab(id) => {
                        let title = snap
                            .tabs
                            .iter()
                            .find(|t| t.id == id)
                            .map(|t| t.title.clone())
                            .unwrap_or_else(|| id.as_str().to_owned());
                        ImportTarget::GridIntoPage {
                            tab_id: id,
                            tab_title: title,
                        }
                    }
                    TabHit::Workspace(id) => {
                        let name = snap
                            .workspaces
                            .iter()
                            .find(|w| w.id == id)
                            .map(|w| w.label.clone())
                            .unwrap_or_else(|| id.as_str().to_owned());
                        ImportTarget::PageIntoTab {
                            workspace_id: id,
                            workspace_name: name,
                        }
                    }
                };
                self.open_import_modal(import_target, cx);
            }
            MenuAction::TogglePin => {
                let ev = match target {
                    TabHit::Workspace(id) => TabBarEvent::TogglePinWorkspace(id),
                    TabHit::Tab(id) => TabBarEvent::TogglePinTab(id),
                };
                self.bar_event(ev, window, cx);
            }
            MenuAction::SendToBack => {
                let ev = match target {
                    TabHit::Workspace(id) => TabBarEvent::SendWorkspaceToBack(id),
                    TabHit::Tab(id) => TabBarEvent::SendTabToBack(id),
                };
                self.bar_event(ev, window, cx);
            }
            MenuAction::Close => {
                let ev = match target {
                    TabHit::Workspace(id) => TabBarEvent::CloseWorkspace(id),
                    TabHit::Tab(id) => TabBarEvent::CloseTab(id),
                };
                self.bar_event(ev, window, cx);
            }
        }
        cx.notify();
    }

    pub(super) fn render_context_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let ContextMenu { target, x, y } = self.context_menu.clone()?;
        let snap = self.tabbar.read(cx).snapshot();
        let (closable, pinned) = match &target {
            TabHit::Workspace(id) => (
                true,
                snap.workspaces.iter().any(|w| &w.id == id && w.pinned),
            ),
            TabHit::Tab(id) => snap
                .tabs
                .iter()
                .find(|t| &t.id == id)
                .map_or((false, false), |t| (snap.tabs.len() > 1, t.pinned)),
        };
        let t = &self.tokens;
        let c = &self.colors;
        let s = &t.spacing;
        let hover = !self.style.ignore_hover;
        let items = menu_items(&target, closable, pinned);
        let n = items.len();
        let mut list: Vec<AnyElement> = Vec::with_capacity(n + 3);
        let mut prev_group: u8 = 0;
        for (i, (action, label)) in items.into_iter().enumerate() {
            let group = match action {
                MenuAction::Rename | MenuAction::Environment => 0,
                MenuAction::CopyId | MenuAction::ImportId => 1,
                MenuAction::TogglePin | MenuAction::SendToBack => 2,
                MenuAction::Close => 3,
            };
            if i > 0 && group != prev_group {
                list.push(
                    div()
                        .my(px(s.xs))
                        .h(px(t.geometry.hairline))
                        .bg(c.hairline)
                        .into_any_element(),
                );
            }
            prev_group = group;
            let target = target.clone();
            let destructive = action == MenuAction::Close;
            let debug_id = format!("ctx-item-{i}");
            list.push(
                div()
                    .id(("ctx-item", i))
                    .debug_selector(move || debug_id.clone())
                    .h(px(s.lg + s.sm))
                    .px(px(s.sm))
                    .flex()
                    .items_center()
                    .rounded(px(t.geometry.tab_radius))
                    .cursor_pointer()
                    .text_color(if destructive { c.error } else { c.text })
                    .when(hover, |d| d.hover(|d| d.bg(c.hover)))
                    .child(label)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.run_menu(target.clone(), action.clone(), window, cx)
                    }))
                    .into_any_element(),
            );
        }
        Some(
            deferred(
                anchored().position(point(px(x), px(y))).child(
                    div()
                        .id("tab-context-menu")
                        .w(px(MENU_W))
                        .p(px(s.xs))
                        .flex()
                        .flex_col()
                        .rounded(px(s.sm + s.xxs))
                        .bg(c.elevated)
                        .border_1()
                        .border_color(c.hairline_strong)
                        .shadow(elevation(c, s.xs, s.lg))
                        .text_size(px(t.typography.ui_size))
                        .children(list)
                        .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                            this.context_menu = None;
                            cx.notify();
                        }))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()),
                ),
            )
            .with_priority(2)
            .into_any_element(),
        )
    }

    pub(super) fn render_pane_context_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let PaneContextMenu {
            block_id,
            grid_num,
            x,
            y,
        } = self.pane_context_menu.clone()?;
        let t = &self.tokens;
        let c = &self.colors;
        let s = &t.spacing;
        let hover = !self.style.ignore_hover;
        let pinned = self.core.is_block_pinned(&block_id);
        let in_archived = self.core.is_active_workspace_archived();

        let copy_num_label = match grid_num {
            Some(n) => format!("Copy Grid ID (#{n})"),
            None => "Copy Grid ID".to_owned(),
        };
        let short_blk: String = block_id.as_str().chars().take(12).collect();
        let mut entries: Vec<(PaneMenuAction, String, u8)> = vec![
            (PaneMenuAction::CopyGridNum, copy_num_label, 0),
            (PaneMenuAction::CopyBlockId, format!("Copy Block ID ({short_blk}…)"), 0),
            (
                PaneMenuAction::TogglePin,
                if pinned { "Unpin Grid" } else { "Pin Grid" }.to_owned(),
                1,
            ),
            (PaneMenuAction::Minimize, "Minimize Grid".to_owned(), 1),
        ];
        if !in_archived {
            entries.push((PaneMenuAction::Archive, "Archive Grid".to_owned(), 1));
        }
        entries.push((PaneMenuAction::Close, "Close Grid".to_owned(), 2));

        let mut list: Vec<AnyElement> = Vec::with_capacity(entries.len() + 2);
        let mut prev_group = 0u8;
        for (i, (action, label, group)) in entries.into_iter().enumerate() {
            if i > 0 && group != prev_group {
                list.push(
                    div()
                        .my(px(s.xs))
                        .h(px(t.geometry.hairline))
                        .bg(c.hairline)
                        .into_any_element(),
                );
            }
            prev_group = group;
            let blk = block_id.clone();
            let destructive = action == PaneMenuAction::Close;
            let debug_id = format!("pane-ctx-item-{i}");
            list.push(
                div()
                    .id(("pane-ctx-item", i))
                    .debug_selector(move || debug_id.clone())
                    .h(px(s.lg + s.sm))
                    .px(px(s.sm))
                    .flex()
                    .items_center()
                    .rounded(px(t.geometry.tab_radius))
                    .cursor_pointer()
                    .text_color(if destructive { c.error } else { c.text })
                    .when(hover, |d| d.hover(|d| d.bg(c.hover)))
                    .child(SharedString::from(label))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.pane_context_menu = None;
                        match action {
                            PaneMenuAction::CopyGridNum => {
                                this.copy_grid_id(&blk, grid_num, false, cx);
                            }
                            PaneMenuAction::CopyBlockId => {
                                this.copy_grid_id(&blk, grid_num, true, cx);
                            }
                            PaneMenuAction::TogglePin => this.toggle_pane_pin(&blk, window, cx),
                            PaneMenuAction::Minimize => this.minimize_pane(&blk, window, cx),
                            PaneMenuAction::Archive => this.archive_pane(&blk, window, cx),
                            PaneMenuAction::Close => this.close_block(&blk, window, cx),
                        }
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }

        Some(
            deferred(
                anchored().position(point(px(x), px(y))).child(
                    div()
                        .id("pane-context-menu")
                        .w(px(MENU_W))
                        .p(px(s.xs))
                        .flex()
                        .flex_col()
                        .rounded(px(s.sm + s.xxs))
                        .bg(c.elevated)
                        .border_1()
                        .border_color(c.hairline_strong)
                        .shadow(elevation(c, s.xs, s.lg))
                        .text_size(px(t.typography.ui_size))
                        .children(list)
                        .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                            this.pane_context_menu = None;
                            cx.notify();
                        }))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()),
                ),
            )
            .with_priority(2)
            .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zenterm_view_api::{TabId, WorkspaceId};

    #[test]
    fn environment_id_import_pin_back_and_close_entries() {
        let tab = TabHit::Workspace(WorkspaceId::new("ws-1"));
        let labels: Vec<_> = menu_items(&tab, true, false)
            .into_iter()
            .map(|(_, l)| l)
            .collect();
        assert_eq!(
            labels,
            [
                "Rename…",
                "Environment…",
                "Import PAGE ID…",
                "Pin TAB",
                "Push TAB to Back",
                "Close TAB",
            ]
        );
        let pinned_labels: Vec<_> = menu_items(&tab, true, true)
            .into_iter()
            .map(|(_, l)| l)
            .collect();
        assert_eq!(
            pinned_labels,
            [
                "Rename…",
                "Environment…",
                "Import PAGE ID…",
                "Unpin TAB",
                "Push TAB to Back",
                "Close TAB",
            ]
        );
        let page = TabHit::Tab(TabId::new("tab-2"));
        let page_labels: Vec<_> = menu_items(&page, true, false)
            .into_iter()
            .map(|(_, l)| l)
            .collect();
        assert_eq!(
            page_labels,
            [
                "Rename…",
                "Environment…",
                "Copy PAGE ID",
                "Import Grid ID…",
                "Pin PAGE",
                "Push PAGE to Back",
                "Close PAGE",
            ]
        );
        let sole = TabHit::Tab(TabId::new("tab-1"));
        let labels: Vec<_> = menu_items(&sole, false, false)
            .into_iter()
            .map(|(_, l)| l)
            .collect();
        assert_eq!(
            labels,
            [
                "Rename…",
                "Environment…",
                "Copy PAGE ID",
                "Import Grid ID…",
                "Pin PAGE",
                "Push PAGE to Back",
            ]
        );
    }
}
