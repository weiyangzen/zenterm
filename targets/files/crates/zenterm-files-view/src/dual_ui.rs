//! Dual-Pane SFTP Transfer UI, collapsible Transfer Queue drawer, and `chmod` Permissions
//! modal for [`FilesView`] (`V15` §2.5, `DEC-10`).
use crate::format::human_size;
use crate::theme::{RADIUS_SM, Theme};
use crate::ui::{button, icon_button};
use crate::view::FilesView;
use gpui::{
    AnyElement, AppContext, Context, Div, FontWeight, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px,
};
use zenterm_files_model::{ConflictPolicy, PaneSide, TransferProgress, TransferState, format_octal_mode};

/// Payload carried when dragging a file/folder between Dual-Pane SFTP panes (`Y6`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DualDraggedEntry {
    pub from_side: PaneSide,
    pub name: String,
}

impl gpui::Render for DualDraggedEntry {
    fn render(&mut self, _: &mut gpui::Window, _: &mut Context<Self>) -> impl IntoElement {
        div().child(SharedString::from(self.name.clone()))
    }
}

/// Active `chmod` Permissions modal state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChmodModal {
    pub side: Option<PaneSide>,
    pub path: String,
    pub name: String,
    pub mode: u32,
}

impl ChmodModal {
    pub fn new(side: Option<PaneSide>, path: String, name: String, mode: u32) -> Self {
        Self {
            side,
            path,
            name,
            mode: mode & 0o777,
        }
    }

    pub fn toggle_bit(&mut self, bit: u32) {
        self.mode ^= bit;
    }

    pub fn has_bit(&self, bit: u32) -> bool {
        (self.mode & bit) != 0
    }

    pub fn octal(&self) -> String {
        format_octal_mode(self.mode)
    }
}

fn state_label(s: TransferState) -> &'static str {
    match s {
        TransferState::Queued => "Queued",
        TransferState::Running => "Running",
        TransferState::Paused => "Paused",
        TransferState::Completed => "Done",
        TransferState::Cancelled => "Cancelled",
        TransferState::Failed => "Failed",
    }
}

fn conflict_label(p: ConflictPolicy) -> &'static str {
    match p {
        ConflictPolicy::Overwrite => "Overwrite",
        ConflictPolicy::Skip => "Skip",
        ConflictPolicy::Rename => "Rename",
    }
}

fn next_conflict(p: ConflictPolicy) -> ConflictPolicy {
    match p {
        ConflictPolicy::Overwrite => ConflictPolicy::Skip,
        ConflictPolicy::Skip => ConflictPolicy::Rename,
        ConflictPolicy::Rename => ConflictPolicy::Overwrite,
    }
}

impl FilesView {
    /// Render the Dual-Pane SFTP split body (`Left` + `Right` panes).
    pub(crate) fn render_dual_panes(&self, cx: &mut Context<Self>) -> AnyElement {
        let th = &self.theme;
        let Some(dual) = &self.dual else {
            return div().into_any_element();
        };
        let left = self.render_dual_side(PaneSide::Left, dual.side(PaneSide::Left), th, cx);
        let right = self.render_dual_side(PaneSide::Right, dual.side(PaneSide::Right), th, cx);
        div()
            .flex()
            .flex_row()
            .flex_1()
            .min_h_0()
            .child(left)
            .child(div().w(px(1.0)).h_full().bg(th.hairline_strong))
            .child(right)
            .into_any_element()
    }

    fn render_dual_side(
        &self,
        side: PaneSide,
        pane: &zenterm_files_model::DualPaneSide,
        th: &Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        let side_tag = match side {
            PaneSide::Left => "left",
            PaneSide::Right => "right",
        };
        let copy_label = match side {
            PaneSide::Left => "Copy →",
            PaneSide::Right => "← Copy",
        };
        let has_sel = pane.selected_entry().is_some();
        let can_chmod = has_sel && !(cfg!(windows) && pane.connection.is_local());
        let conn_label = pane.connection.short_label();
        let mut rows = div()
            .id(SharedString::from(format!("dual-scroll-{side_tag}")))
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();

        if pane.loading {
            rows = rows.child(
                div()
                    .p(th.space(3))
                    .text_size(th.small_size())
                    .text_color(th.muted)
                    .child(SharedString::from(format!("Connecting & reading {conn_label}…"))),
            );
        } else if let Some(err) = &pane.last_error {
            rows = rows.child(
                div()
                    .p(th.space(3))
                    .text_size(th.small_size())
                    .text_color(th.error)
                    .child(SharedString::from(format!("Error: {err}"))),
            );
        } else {
            for (idx, entry) in pane.entries.iter().enumerate() {
                let selected = pane.selected == Some(idx);
                let is_dir = entry.is_dir;
                let entry_path = entry.path.clone();
                let entry_name = entry.name.clone();
                let drag_name = entry_name.clone();
                let mode_str = format_octal_mode(entry.mode);
                let size_str = if is_dir {
                    "—".to_string()
                } else {
                    human_size(entry.size)
                };
                rows = rows.child(
                    div()
                        .id((SharedString::from(format!("dual-row-{side_tag}")), idx))
                        .flex()
                        .items_center()
                        .h(px(26.0))
                        .px(th.space(2))
                        .gap(th.space(2))
                        .cursor_pointer()
                        .when(selected, |d| d.bg(th.selected))
                        .on_drag(
                            DualDraggedEntry {
                                from_side: side,
                                name: drag_name,
                            },
                            |drag, _, _, cx| cx.new(|_| drag.clone()),
                        )
                        .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, _, cx| {
                            if ev.click_count() >= 2 && is_dir {
                                this.dual_navigate(side, &entry_path, cx);
                            } else if let Some(d) = &mut this.dual {
                                d.side_mut(side).selected = Some(idx);
                                cx.notify();
                            }
                        }))
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .font_weight(if is_dir {
                                    FontWeight::MEDIUM
                                } else {
                                    FontWeight::NORMAL
                                })
                                .child(SharedString::from(if is_dir {
                                    format!("{entry_name}/")
                                } else {
                                    entry_name
                                })),
                        )
                        .child(
                            div()
                                .font(th.mono_font())
                                .text_size(th.small_size())
                                .text_color(th.muted)
                                .child(SharedString::from(mode_str)),
                        )
                        .child(
                            div()
                                .w(px(64.0))
                                .text_right()
                                .font(th.mono_font())
                                .text_size(th.small_size())
                                .text_color(th.text_secondary)
                                .child(SharedString::from(size_str)),
                        ),
                );
            }
        }

        let header = div()
            .flex()
            .items_center()
            .gap(th.space(2))
            .h(px(32.0))
            .px(th.space(2))
            .bg(th.header)
            .border_b_1()
            .border_color(th.hairline)
            .child(
                div()
                    .id(SharedString::from(format!("dual-ep-{side_tag}")))
                    .px(px(6.0))
                    .py(px(2.0))
                    .rounded(px(RADIUS_SM))
                    .bg(th.selected)
                    .cursor_pointer()
                    .text_size(th.small_size())
                    .font(th.mono_font())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.dual_endpoint_picker = if this.dual_endpoint_picker == Some(side) {
                            None
                        } else {
                            Some(side)
                        };
                        cx.notify();
                    }))
                    .child(SharedString::from(format!("{conn_label} ▾"))),
            )
            .child(
                div()
                    .flex_1()
                    .truncate()
                    .text_size(th.small_size())
                    .text_color(th.text_secondary)
                    .child(SharedString::from(pane.path.clone())),
            )
            .child(
                icon_button(
                    match side {
                        PaneSide::Left => "dual-up-l",
                        PaneSide::Right => "dual-up-r",
                    },
                    "↑",
                    th,
                    !zenterm_files_model::path::is_root_location(&pane.path),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.dual_go_up(side, cx);
                })),
            )
            .child(
                button(
                    match side {
                        PaneSide::Left => "dual-chmod-l",
                        PaneSide::Right => "dual-chmod-r",
                    },
                    "chmod",
                    th,
                    can_chmod,
                )
                .when(can_chmod, |b| {
                    b.on_click(cx.listener(move |this, _, _, cx| {
                        this.open_chmod_for_dual(side, cx);
                    }))
                }),
            )
            .child(
                button(
                    match side {
                        PaneSide::Left => "dual-copy-l2r",
                        PaneSide::Right => "dual-copy-r2l",
                    },
                    copy_label,
                    th,
                    has_sel,
                )
                .when(has_sel, |b| {
                    b.on_click(cx.listener(move |this, _, _, cx| {
                        this.dual_copy(side, cx);
                    }))
                }),
            );

        let picker_open = self.dual_endpoint_picker == Some(side);
        let picker = if picker_open {
            let eps = self
                .dual
                .as_ref()
                .map(|d| d.available_endpoints())
                .unwrap_or_default();
            let mut list = div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .p(th.space(2))
                .bg(th.header)
                .border_b_1()
                .border_color(th.hairline_strong)
                .child(
                    div()
                        .text_size(th.small_size())
                        .text_color(th.muted)
                        .child("Switch Endpoint (Local ↔ Remote / Remote ↔ Remote):"),
                );
            for (ep_idx, ep) in eps.into_iter().enumerate() {
                let active_ep = pane.connection == ep;
                let ep_label = if ep.is_local() {
                    "local".to_string()
                } else {
                    ep.to_string()
                };
                list = list.child(
                    div()
                        .id((SharedString::from(format!("dual-ep-opt-{side_tag}")), ep_idx))
                        .px(px(6.0))
                        .py(px(3.0))
                        .rounded(px(RADIUS_SM))
                        .cursor_pointer()
                        .when(active_ep, |d| d.bg(th.selected))
                        .text_size(th.small_size())
                        .font(th.mono_font())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.dual_set_endpoint(side, ep.clone(), cx);
                        }))
                        .child(SharedString::from(ep_label)),
                );
            }
            Some(list)
        } else {
            None
        };

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .on_drop::<DualDraggedEntry>(cx.listener(move |this, dragged: &DualDraggedEntry, _, cx| {
                if dragged.from_side != side {
                    this.dual_copy_entry(dragged.from_side, Some(dragged.name.clone()), cx);
                }
            }))
            .child(header)
            .children(picker)
            .child(rows)
    }

    /// Render the collapsible bottom Transfer Queue strip (`V15` §2.5).
    pub(crate) fn render_transfer_queue(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let dual = self.dual.as_ref()?;
        let items = dual.queue();
        if items.is_empty() && !self.queue_open {
            return None;
        }
        let th = &self.theme;
        let conflict = dual.conflict_policy;
        let header = div()
            .flex()
            .items_center()
            .gap(th.space(2))
            .h(px(28.0))
            .px(th.space(2))
            .bg(th.header)
            .border_t_1()
            .border_color(th.hairline_strong)
            .child(
                div()
                    .id("queue-toggle")
                    .cursor_pointer()
                    .text_size(th.small_size())
                    .font_weight(FontWeight::MEDIUM)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.queue_open = !this.queue_open;
                        cx.notify();
                    }))
                    .child(SharedString::from(format!(
                        "{} Transfers ({})",
                        if self.queue_open { "▾" } else { "▸" },
                        items.len()
                    ))),
            )
            .child(div().flex_1())
            .child(
                button(
                    "queue-conflict",
                    format!("On conflict: {}", conflict_label(conflict)),
                    th,
                    true,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Some(d) = &mut this.dual {
                        d.conflict_policy = next_conflict(d.conflict_policy);
                        cx.notify();
                    }
                })),
            );

        let mut box_el = div().flex().flex_col().child(header);
        if self.queue_open {
            let mut list = div()
                .id("dual-queue-scroll")
                .flex()
                .flex_col()
                .max_h(px(140.0))
                .overflow_y_scroll();
            for item in items.iter().rev() {
                list = list.child(self.render_transfer_row(item, th, cx));
            }
            box_el = box_el.child(list);
        }
        Some(box_el.into_any_element())
    }

    fn render_transfer_row(&self, item: &TransferProgress, th: &Theme, cx: &mut Context<Self>) -> Div {
        let pct = item
            .bytes_done
            .saturating_mul(100)
            .checked_div(item.bytes_total)
            .map(|p| p.min(100))
            .unwrap_or(if item.state == TransferState::Completed {
                100
            } else {
                0
            });
        let id_pause = item.id.clone();
        let id_cancel = item.id.clone();
        let id_retry = item.id.clone();
        let is_paused = item.state == TransferState::Paused;
        let can_pause = matches!(item.state, TransferState::Running | TransferState::Paused);
        let can_retry = matches!(item.state, TransferState::Failed | TransferState::Cancelled);

        div()
            .flex()
            .items_center()
            .gap(th.space(2))
            .h(px(26.0))
            .px(th.space(2))
            .border_t_1()
            .border_color(th.hairline)
            .text_size(th.small_size())
            .child(div().flex_1().truncate().child(SharedString::from(format!(
                "{} → {}",
                item.src_path, item.dst_path
            ))))
            .child(
                div()
                    .font(th.mono_font())
                    .text_color(th.text_secondary)
                    .child(SharedString::from(format!(
                        "{} · {}% · {}/s",
                        state_label(item.state),
                        pct,
                        human_size(item.rate_bps)
                    ))),
            )
            .when(can_pause, |d| {
                d.child(
                    button(
                        SharedString::from(format!("xfer-pause-{}", item.id)),
                        if is_paused { "Resume" } else { "Pause" },
                        th,
                        true,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(d) = &this.dual {
                            if is_paused {
                                d.engine.resume(&id_pause);
                            } else {
                                d.engine.pause(&id_pause);
                            }
                            cx.notify();
                        }
                    })),
                )
            })
            .when(can_retry, |d| {
                d.child(
                    button(
                        SharedString::from(format!("xfer-retry-{}", item.id)),
                        "Retry",
                        th,
                        true,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(d) = &this.dual {
                            d.engine.retry(&id_retry);
                            cx.notify();
                        }
                    })),
                )
            })
            .when(
                !matches!(item.state, TransferState::Completed | TransferState::Cancelled),
                |d| {
                    d.child(
                        button(
                            SharedString::from(format!("xfer-cancel-{}", item.id)),
                            "Cancel",
                            th,
                            true,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(d) = &this.dual {
                                d.engine.cancel(&id_cancel);
                                cx.notify();
                            }
                        })),
                    )
                },
            )
    }

    /// Render the `chmod` Permissions modal overlay (`Owner / Group / Other × R / W / X` + octal).
    pub(crate) fn render_chmod_modal(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let modal = self.chmod_modal.as_ref()?;
        let th = &self.theme;
        let rows = [
            ("Owner", 0o400u32, 0o200u32, 0o100u32),
            ("Group", 0o040u32, 0o020u32, 0o010u32),
            ("Other", 0o004u32, 0o002u32, 0o001u32),
        ];

        let mut grid = div().flex().flex_col().gap(th.space(2));
        for (label, r_bit, w_bit, x_bit) in rows {
            let mut row = div().flex().items_center().gap(th.space(2)).child(
                div()
                    .w(px(64.0))
                    .text_size(th.small_size())
                    .text_color(th.text_secondary)
                    .child(label),
            );
            for (tag, bit) in [("R", r_bit), ("W", w_bit), ("X", x_bit)] {
                let on = modal.has_bit(bit);
                row = row.child(
                    div()
                        .id(SharedString::from(format!("chmod-{label}-{tag}")))
                        .px(px(10.0))
                        .py(px(4.0))
                        .rounded(px(RADIUS_SM))
                        .border_1()
                        .border_color(if on { th.focus } else { th.hairline_strong })
                        .bg(if on { th.selected } else { th.canvas })
                        .cursor_pointer()
                        .text_size(th.small_size())
                        .font_weight(FontWeight::MEDIUM)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(m) = &mut this.chmod_modal {
                                m.toggle_bit(bit);
                                cx.notify();
                            }
                        }))
                        .child(tag),
                );
            }
            grid = grid.child(row);
        }

        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(gpui::hsla(0.0, 0.0, 0.0, 0.45))
                .child(
                    div()
                        .w(px(320.0))
                        .p(th.space(4))
                        .rounded(px(8.0))
                        .bg(th.header)
                        .border_1()
                        .border_color(th.hairline_strong)
                        .flex()
                        .flex_col()
                        .gap(th.space(3))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(SharedString::from(format!("Permissions · {}", modal.name))),
                                )
                                .child(
                                    div()
                                        .font(th.mono_font())
                                        .text_color(th.focus)
                                        .child(SharedString::from(modal.octal())),
                                ),
                        )
                        .child(grid)
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap(th.space(2))
                                .child(button("chmod-cancel", "Cancel", th, true).on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.chmod_modal = None;
                                        cx.notify();
                                    },
                                )))
                                .child(
                                    button("chmod-apply", "Apply chmod", th, true)
                                        .bg(th.selected)
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.apply_chmod(window, cx);
                                        })),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }
}
