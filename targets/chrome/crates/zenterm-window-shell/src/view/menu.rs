//! The TAB (Layer 1) / PAGE (Layer 2) context menu: Rename…, Environment…, Close.

use super::pane::elevation;
use super::{ContextMenu, WindowShell};
use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled, Window, anchored, deferred, div, point, prelude::FluentBuilder, px,
};
use zenterm_two_layer_tabbar::{TabBarEvent, TabHit};

/// One menu entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum MenuAction {
    Rename,
    Environment,
    TogglePin,
    SendToBack,
    Close,
}

/// Width of the menu (canon: popovers on the 4 px grid).
const MENU_W: f32 = 208.0;

/// Entries for `target`: Pin & Push-to-Back are always available on every TAB and PAGE;
/// Close is included whenever `closable` is true (always for TAB, whenever >1 PAGE for PAGE).
pub(crate) fn menu_items(target: &TabHit, closable: bool, pinned: bool) -> Vec<(MenuAction, &'static str)> {
    let mut items = vec![
        (MenuAction::Rename, "Rename…"),
        (MenuAction::Environment, "Environment…"),
        (
            MenuAction::TogglePin,
            match (target, pinned) {
                (TabHit::Workspace(_), false) => "Pin TAB",
                (TabHit::Workspace(_), true) => "Unpin TAB",
                (TabHit::Tab(_), false) => "Pin PAGE",
                (TabHit::Tab(_), true) => "Unpin PAGE",
            },
        ),
        (
            MenuAction::SendToBack,
            match target {
                TabHit::Workspace(_) => "Push TAB to Back",
                TabHit::Tab(_) => "Push PAGE to Back",
            },
        ),
    ];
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
        let mut list: Vec<AnyElement> = Vec::with_capacity(n + 2);
        for (i, (action, label)) in items.into_iter().enumerate() {
            if action == MenuAction::TogglePin || action == MenuAction::Close {
                list.push(
                    div()
                        .my(px(s.xs))
                        .h(px(t.geometry.hairline))
                        .bg(c.hairline)
                        .into_any_element(),
                );
            }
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use zenterm_view_api::{TabId, WorkspaceId};

    #[test]
    fn environment_pin_back_and_close_entries_respect_main_page() {
        let tab = TabHit::Workspace(WorkspaceId::new("ws-1"));
        let labels: Vec<_> = menu_items(&tab, true, false)
            .into_iter()
            .map(|(_, l)| l)
            .collect();
        assert_eq!(
            labels,
            ["Rename…", "Environment…", "Pin TAB", "Push TAB to Back", "Close TAB"]
        );
        let pinned_labels: Vec<_> = menu_items(&tab, true, true)
            .into_iter()
            .map(|(_, l)| l)
            .collect();
        assert_eq!(
            pinned_labels,
            ["Rename…", "Environment…", "Unpin TAB", "Push TAB to Back", "Close TAB"]
        );
        let page = TabHit::Tab(TabId::new("tab-2"));
        let page_labels: Vec<_> = menu_items(&page, true, false)
            .into_iter()
            .map(|(_, l)| l)
            .collect();
        assert_eq!(
            page_labels,
            ["Rename…", "Environment…", "Pin PAGE", "Push PAGE to Back", "Close PAGE"]
        );
        let sole = TabHit::Tab(TabId::new("tab-1"));
        let labels: Vec<_> = menu_items(&sole, false, false)
            .into_iter()
            .map(|(_, l)| l)
            .collect();
        assert_eq!(
            labels,
            ["Rename…", "Environment…", "Pin PAGE", "Push PAGE to Back"]
        );
    }
}
