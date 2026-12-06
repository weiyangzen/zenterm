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
    Close,
}

/// Width of the menu (canon: popovers on the 4 px grid).
const MENU_W: f32 = 200.0;

/// Entries for `target`: Close only where closing is allowed (never the Main PAGE).
pub(crate) fn menu_items(target: &TabHit, closable: bool) -> Vec<(MenuAction, &'static str)> {
    let mut items = vec![
        (MenuAction::Rename, "Rename…"),
        (MenuAction::Environment, "Environment…"),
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
        let closable = match &target {
            TabHit::Workspace(_) => true,
            TabHit::Tab(id) => self
                .tabbar
                .read(cx)
                .snapshot()
                .tabs
                .iter()
                .any(|t| &t.id == id && t.closable()),
        };
        let t = &self.tokens;
        let c = &self.colors;
        let s = &t.spacing;
        let hover = !self.style.ignore_hover;
        let items = menu_items(&target, closable);
        let n = items.len();
        let rows = items.into_iter().enumerate().map(|(i, (action, label))| {
            let target = target.clone();
            let destructive = action == MenuAction::Close;
            div()
                .id(("ctx-item", i))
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
                .into_any_element()
        });
        let mut list: Vec<AnyElement> = Vec::with_capacity(n + 1);
        for (i, r) in rows.enumerate() {
            if i == 2 {
                list.push(
                    div()
                        .my(px(s.xs))
                        .h(px(t.geometry.hairline))
                        .bg(c.hairline)
                        .into_any_element(),
                );
            }
            list.push(r);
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
    fn environment_entry_on_both_layers_and_main_page_stays() {
        let tab = TabHit::Workspace(WorkspaceId::new("ws-1"));
        let labels: Vec<_> = menu_items(&tab, true).into_iter().map(|(_, l)| l).collect();
        assert_eq!(labels, ["Rename…", "Environment…", "Close TAB"]);
        let main = TabHit::Tab(TabId::new("tab-1"));
        let labels: Vec<_> = menu_items(&main, false).into_iter().map(|(_, l)| l).collect();
        assert_eq!(labels, ["Rename…", "Environment…"]);
    }
}
