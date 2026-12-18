//! Headless Agent Dashboard & Project Relation overview (`CHR-023`, `C-ZT-V180-ZENPI-SYNERGY-SPEC` §3.2).
//!
//! When a page enters `PageViewMode::Dashboard` ("不看 agent 渲染，只看大盘"):
//! * Terminal VT painting is suspended via [`BlockView::set_visible(false)`] so monitoring
//!   dozens of background agents stays lightweight.
//! * Unrelated agents (`deg == 0`) appear in the **Independent Bento Cards** grid.
//! * Related agents (`|V| >= 2`) appear as interactive Sugiyama layered DAGs via `dag_canvas`.
//! * Selecting any card or node opens the ephemeral **Peek / Action Drawer**.

use super::WindowShell;
use super::dag_canvas::{edge_color, status_color};
use gpui::{
    AnyElement, Context, FontWeight, IntoElement, MouseButton, ParentElement, SharedString, Styled, Window,
    div, prelude::*, px,
};
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use zenterm_layout::{AgentGraphSnapshot, discover_project_agent_graph, partition_agent_graph};
use zenterm_view_api::{
    AgentActionKind, AgentEdgeKind, AgentNodeDto, AgentStatus, DashboardFilter, PageModeOp,
};

/// Callback fired when the operator invokes an action in the Dashboard Peek Drawer.
pub type AgentActionHook = Arc<dyn Fn(&str, AgentActionKind) + Send + Sync>;

/// In-memory UI state for the Headless Agent Dashboard.
pub(crate) struct DashboardUiState {
    pub snapshot: AgentGraphSnapshot,
    pub selected_agent: Option<String>,
    pub zoom: f32,
    pub on_action: Option<AgentActionHook>,
    pub last_action: Option<(String, AgentActionKind)>,
}

impl Default for DashboardUiState {
    fn default() -> Self {
        Self {
            snapshot: AgentGraphSnapshot::default(),
            selected_agent: None,
            zoom: 1.0,
            on_action: None,
            last_action: None,
        }
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn filter_snapshot(snapshot: &AgentGraphSnapshot, filter: DashboardFilter) -> AgentGraphSnapshot {
    if filter == DashboardFilter::All {
        return snapshot.clone();
    }
    let mut linked_ids: BTreeSet<&str> = BTreeSet::new();
    for e in &snapshot.edges {
        if e.from != e.to {
            linked_ids.insert(e.from.as_str());
            linked_ids.insert(e.to.as_str());
        }
    }
    let agents: Vec<AgentNodeDto> = snapshot
        .agents
        .iter()
        .filter(|a| match filter {
            DashboardFilter::All => true,
            DashboardFilter::Running => a.status == AgentStatus::Running,
            DashboardFilter::Attention => {
                a.attention > 0
                    || matches!(
                        a.status,
                        AgentStatus::WaitingApproval | AgentStatus::Red | AgentStatus::Disconnected
                    )
            }
            DashboardFilter::Linked => linked_ids.contains(a.id.as_str()),
            DashboardFilter::Standalone => !linked_ids.contains(a.id.as_str()),
        })
        .cloned()
        .collect();
    let keep: BTreeSet<&str> = agents.iter().map(|a| a.id.as_str()).collect();
    let edges = snapshot
        .edges
        .iter()
        .filter(|e| keep.contains(e.from.as_str()) && keep.contains(e.to.as_str()))
        .cloned()
        .collect();
    AgentGraphSnapshot {
        schema_version: snapshot.schema_version,
        project_root: snapshot.project_root.clone(),
        generated_ms: snapshot.generated_ms,
        agents,
        edges,
    }
}

impl WindowShell {
    /// Replace the displayed [`AgentGraphSnapshot`] for the Dashboard & DAG canvas.
    pub fn set_agent_graph(&mut self, snapshot: AgentGraphSnapshot, cx: &mut Context<Self>) {
        self.dashboard.snapshot = snapshot;
        if let Some(sel) = &self.dashboard.selected_agent
            && !self.dashboard.snapshot.agents.iter().any(|a| a.id == *sel)
        {
            self.dashboard.selected_agent = None;
        }
        cx.notify();
    }

    /// Current snapshot rendered by the Dashboard.
    pub fn agent_graph(&self) -> &AgentGraphSnapshot {
        &self.dashboard.snapshot
    }

    /// Snapshot after applying the active tab's [`DashboardFilter`].
    pub fn filtered_agent_graph(&self) -> AgentGraphSnapshot {
        filter_snapshot(
            &self.dashboard.snapshot,
            self.core.active_synergy().dashboard_filter,
        )
    }

    /// Register an action hook for Peek Drawer controls (`Attach`, `Approve`, `Steer`, etc.).
    pub fn set_agent_action_hook(&mut self, hook: AgentActionHook) {
        self.dashboard.on_action = Some(hook);
    }

    /// Last action dispatched from the Peek Drawer (useful for desktop wiring & tests).
    pub fn last_dashboard_action(&self) -> Option<(String, AgentActionKind)> {
        self.dashboard.last_action.clone()
    }

    /// Select or deselect an agent node in the Dashboard.
    pub fn select_dashboard_agent(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        self.dashboard.selected_agent = id;
        cx.notify();
    }

    /// Dispatch a Peek Drawer action for `agent_id`.
    pub fn trigger_dashboard_action(
        &mut self,
        agent_id: &str,
        action: AgentActionKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dashboard.last_action = Some((agent_id.to_owned(), action));
        if let Some(hook) = &self.dashboard.on_action {
            hook(agent_id, action);
        }
        if action == AgentActionKind::Attach
            && let Some(node) = self.dashboard.snapshot.agents.iter().find(|a| a.id == agent_id)
            && let Some(bid) = node.block_id.as_deref()
        {
            let block_id = zenterm_view_api::BlockId::new(bid);
            let _ = self.apply_mode_op(PageModeOp::SetFreeform, window, cx);
            self.focus_block(&block_id, window, cx);
            return;
        }
        cx.notify();
    }

    /// Refresh the snapshot read-only from the hot CWD's `.zenpi/dag.json` & `blueprints/stack_ir.json`.
    pub fn refresh_agent_graph_from_cwd(&mut self, cx: &mut Context<Self>) {
        let cwd = self.core.bus().resolve().cwd;
        if cwd.is_empty() {
            return;
        }
        let existing_runtime = self
            .dashboard
            .snapshot
            .agents
            .iter()
            .filter(|a| a.block_id.is_some())
            .cloned()
            .collect();
        let snap = discover_project_agent_graph(Path::new(&cwd), now_ms(), existing_runtime, Vec::new());
        self.set_agent_graph(snap, cx);
    }

    /// Render the Headless Agent Dashboard & Relation DAG canvas.
    pub(super) fn render_agent_dashboard(
        &mut self,
        _w: f32,
        _h: f32,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.tokens.clone();
        let c = self.colors.clone();
        let syn = self.core.active_synergy();
        let filtered = filter_snapshot(&self.dashboard.snapshot, syn.dashboard_filter);
        let partitioned = partition_agent_graph(&filtered);
        let selected_id = self.dashboard.selected_agent.clone();
        let zoom = self.dashboard.zoom;

        let total = self.dashboard.snapshot.agents.len();
        let running = self
            .dashboard
            .snapshot
            .agents
            .iter()
            .filter(|a| a.status == AgentStatus::Running)
            .count();
        let waiting = self
            .dashboard
            .snapshot
            .agents
            .iter()
            .filter(|a| a.status == AgentStatus::WaitingApproval || a.attention > 0)
            .count();

        let filter_pill = |id: &'static str, label: &'static str, target: DashboardFilter| {
            let active = syn.dashboard_filter == target;
            div()
                .id(id)
                .px(px(8.0))
                .h(px(22.0))
                .flex()
                .items_center()
                .rounded_full()
                .cursor_pointer()
                .bg(if active { c.ring.opacity(0.2) } else { c.elevated })
                .border_1()
                .border_color(if active { c.ring } else { c.hairline })
                .text_size(px(t.typography.ui_size_small))
                .text_color(if active { c.text } else { c.text_secondary })
                .child(label)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, window, cx| {
                    let _ = this.apply_mode_op(
                        PageModeOp::SetDashboard {
                            filter: target,
                            headless_suspend_vt: syn.suspend_vt,
                        },
                        window,
                        cx,
                    );
                }))
        };

        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .pr(px(270.0)) // keep clear of top-right mode switcher pill
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        div()
                            .text_size(px(t.typography.ui_size + 1.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c.text)
                            .child("Agent Dashboard"),
                    )
                    .child(
                        div()
                            .text_size(px(t.typography.ui_size_small))
                            .text_color(c.text_muted)
                            .child(format!(
                                "{total} total · {running} running · {waiting} attention · {} cards · {} DAGs",
                                partitioned.independent_cards.len(),
                                partitioned.dag_clusters.len()
                            )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(filter_pill("dash-filter-all", "All", DashboardFilter::All))
                    .child(filter_pill("dash-filter-running", "Running", DashboardFilter::Running))
                    .child(filter_pill(
                        "dash-filter-attention",
                        "Attention",
                        DashboardFilter::Attention,
                    ))
                    .child(filter_pill("dash-filter-linked", "DAGs", DashboardFilter::Linked))
                    .child(filter_pill(
                        "dash-filter-standalone",
                        "Cards",
                        DashboardFilter::Standalone,
                    ))
                    .child(
                        div()
                            .id("dash-zoom-out")
                            .px(px(6.0))
                            .h(px(22.0))
                            .flex()
                            .items_center()
                            .rounded(px(4.0))
                            .bg(c.elevated)
                            .border_1()
                            .border_color(c.hairline)
                            .cursor_pointer()
                            .text_color(c.text_secondary)
                            .child("−")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.dashboard.zoom = (this.dashboard.zoom - 0.15).max(0.5);
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .id("dash-zoom-in")
                            .px(px(6.0))
                            .h(px(22.0))
                            .flex()
                            .items_center()
                            .rounded(px(4.0))
                            .bg(c.elevated)
                            .border_1()
                            .border_color(c.hairline)
                            .cursor_pointer()
                            .text_color(c.text_secondary)
                            .child("+")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.dashboard.zoom = (this.dashboard.zoom + 0.15).min(1.8);
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .id("dash-refresh")
                            .px(px(8.0))
                            .h(px(22.0))
                            .flex()
                            .items_center()
                            .rounded(px(4.0))
                            .bg(c.elevated)
                            .border_1()
                            .border_color(c.hairline)
                            .cursor_pointer()
                            .text_size(px(t.typography.ui_size_small))
                            .text_color(c.text_secondary)
                            .child("Refresh")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.refresh_agent_graph_from_cwd(cx);
                            })),
                    ),
            );

        // Section 1: Independent Agents Grid ("独立方块").
        let cards_section = (!partitioned.independent_cards.is_empty()).then(|| {
            let cards: Vec<AnyElement> = partitioned
                .independent_cards
                .iter()
                .map(|agent| {
                    let is_sel = selected_id.as_deref() == Some(agent.id.as_str());
                    let dot = status_color(agent.status, &c);
                    let id = agent.id.clone();
                    div()
                        .id(SharedString::from(format!("agent-card-{}", agent.id)))
                        .w(px(240.0))
                        .min_h(px(86.0))
                        .p(px(12.0))
                        .rounded(px(t.geometry.tab_radius + 2.0))
                        .bg(if is_sel { c.selected } else { c.elevated })
                        .border_1()
                        .border_color(if is_sel { c.ring } else { c.hairline_strong })
                        .cursor_pointer()
                        .flex()
                        .flex_col()
                        .justify_between()
                        .gap(px(6.0))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.select_dashboard_agent(Some(id.clone()), cx);
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .min_w_0()
                                        .child(div().flex_shrink_0().size(px(8.0)).rounded_full().bg(dot))
                                        .child(
                                            div()
                                                .truncate()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_size(px(t.typography.ui_size))
                                                .text_color(c.text)
                                                .child(SharedString::from(agent.label.clone())),
                                        ),
                                )
                                .when(agent.attention > 0, |d| {
                                    d.child(
                                        div()
                                            .px(px(6.0))
                                            .rounded_full()
                                            .bg(c.warn.opacity(0.2))
                                            .text_size(px(t.typography.ui_size_small))
                                            .text_color(c.warn)
                                            .child(format!("!{}", agent.attention)),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(px(t.typography.ui_size_small))
                                .text_color(c.text_secondary)
                                .child(SharedString::from(if agent.summary.is_empty() {
                                    agent.status.as_str().to_owned()
                                } else {
                                    agent.summary.clone()
                                })),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .text_size(px(10.0))
                                .text_color(c.text_muted)
                                .child(SharedString::from(format!("{} · {}", agent.host, agent.worktree)))
                                .child(SharedString::from(agent.status.as_str())),
                        )
                        .into_any_element()
                })
                .collect();
            div()
                .id("independent-cards-grid")
                .debug_selector(|| "independent-cards-grid".into())
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(t.typography.ui_size_small))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c.text_muted)
                        .child(format!(
                            "INDEPENDENT AGENTS ({})",
                            partitioned.independent_cards.len()
                        )),
                )
                .child(div().flex().flex_wrap().gap(px(10.0)).children(cards))
        });

        // Section 2: Related Agent DAGs ("关联 DAG").
        let dags_section = (!partitioned.dag_clusters.is_empty()).then(|| {
            let legend = [
                AgentEdgeKind::Spawn,
                AgentEdgeKind::DependsOn,
                AgentEdgeKind::Handoff,
                AgentEdgeKind::WorktreeOf,
                AgentEdgeKind::SharedGoal,
            ]
            .into_iter()
            .map(|k| {
                let col = edge_color(k, false, &c);
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .text_size(px(10.0))
                    .text_color(c.text_muted)
                    .child(div().w(px(10.0)).h(px(2.0)).bg(col))
                    .child(k.as_str())
            });
            let clusters: Vec<AnyElement> = partitioned
                .dag_clusters
                .iter()
                .enumerate()
                .map(|(idx, cl)| self.render_dag_cluster(cl, idx, selected_id.as_deref(), zoom, cx))
                .collect();
            div()
                .id("agent-dag-section")
                .debug_selector(|| "agent-dag-section".into())
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.0))
                        .child(
                            div()
                                .text_size(px(t.typography.ui_size_small))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c.text_muted)
                                .child(format!(
                                    "AGENT RELATION DAGS ({})",
                                    partitioned.dag_clusters.len()
                                )),
                        )
                        .children(legend),
                )
                .child(div().flex().flex_wrap().gap(px(16.0)).children(clusters))
        });

        let empty_dash = (partitioned.independent_cards.is_empty() && partitioned.dag_clusters.is_empty())
            .then(|| {
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(6.0))
                    .py(px(48.0))
                    .child(
                        div()
                            .text_size(px(t.typography.ui_size))
                            .text_color(c.text_secondary)
                            .child("No headless agents match the current filter"),
                    )
                    .child(
                        div()
                            .text_size(px(t.typography.ui_size_small))
                            .text_color(c.text_muted)
                            .child("Spawn via `zt agents` / `zenpi --mode headless` or click Refresh to scan `.zenpi/dag.json`"),
                    )
            });

        let drawer = selected_id.as_deref().and_then(|sid| {
            self.dashboard
                .snapshot
                .agents
                .iter()
                .find(|a| a.id == sid)
                .cloned()
                .map(|agent| self.render_peek_drawer(agent, cx))
        });

        let toasts = self.render_toasts(cx);
        div()
            .id("agent-dashboard-canvas")
            .debug_selector(|| "agent-dashboard-canvas".into())
            .relative()
            .flex_1()
            .h_full()
            .min_w_0()
            .overflow_hidden()
            .bg(c.window_bg)
            .child(
                div()
                    .size_full()
                    .p(px(16.0))
                    .flex()
                    .flex_col()
                    .gap(px(16.0))
                    .child(header)
                    .children(cards_section)
                    .children(dags_section)
                    .children(empty_dash),
            )
            .children(drawer)
            .child(self.render_mode_switcher(cx))
            .child(toasts)
            .into_any_element()
    }

    fn render_peek_drawer(&self, agent: AgentNodeDto, cx: &mut Context<Self>) -> AnyElement {
        let t = &self.tokens;
        let c = &self.colors;
        let dot = status_color(agent.status, c);
        let action_btn = |id: &'static str, label: &'static str, kind: AgentActionKind| {
            let aid = agent.id.clone();
            div()
                .id(id)
                .px(px(10.0))
                .h(px(26.0))
                .flex()
                .items_center()
                .rounded(px(t.geometry.tab_radius))
                .bg(
                    if kind == AgentActionKind::Approve || kind == AgentActionKind::Attach {
                        c.ring.opacity(0.22)
                    } else {
                        c.canvas
                    },
                )
                .border_1()
                .border_color(
                    if kind == AgentActionKind::Deny || kind == AgentActionKind::Cancel {
                        c.error.opacity(0.5)
                    } else {
                        c.hairline_strong
                    },
                )
                .cursor_pointer()
                .text_size(px(t.typography.ui_size_small))
                .text_color(c.text)
                .child(label)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.trigger_dashboard_action(&aid, kind, window, cx);
                }))
        };
        div()
            .id("agent-peek-drawer")
            .debug_selector(|| "agent-peek-drawer".into())
            .absolute()
            .top(px(44.0))
            .right(px(12.0))
            .bottom(px(12.0))
            .w(px(320.0))
            .p(px(14.0))
            .rounded(px(t.geometry.tab_radius + 4.0))
            .bg(c.elevated)
            .border_1()
            .border_color(c.hairline_strong)
            .occlude()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(div().size(px(8.0)).rounded_full().bg(dot))
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(c.text)
                                    .child(SharedString::from(agent.label.clone())),
                            ),
                    )
                    .child(
                        div()
                            .id("peek-drawer-close")
                            .px(px(6.0))
                            .cursor_pointer()
                            .text_color(c.text_muted)
                            .child("×")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.select_dashboard_agent(None, cx);
                            })),
                    ),
            )
            .child(
                div()
                    .text_size(px(t.typography.ui_size_small))
                    .text_color(c.text_secondary)
                    .child(SharedString::from(format!(
                        "ID: {}\nStatus: {}\nHost: {}\nWorktree: {}\nCWD: {}",
                        agent.id,
                        agent.status.as_str(),
                        agent.host,
                        agent.worktree,
                        agent.cwd
                    ))),
            )
            .child(
                div()
                    .flex_1()
                    .p(px(10.0))
                    .rounded(px(t.geometry.tab_radius))
                    .bg(c.canvas)
                    .border_1()
                    .border_color(c.hairline)
                    .text_size(px(t.typography.ui_size_small))
                    .text_color(c.text)
                    .child(SharedString::from(if agent.summary.is_empty() {
                        "Running headless — VT rendering suspended".to_owned()
                    } else {
                        agent.summary.clone()
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(6.0))
                    .child(action_btn("dash-act-attach", "Attach", AgentActionKind::Attach))
                    .child(action_btn(
                        "dash-act-approve",
                        "Approve",
                        AgentActionKind::Approve,
                    ))
                    .child(action_btn("dash-act-deny", "Deny", AgentActionKind::Deny))
                    .child(action_btn("dash-act-steer", "Steer", AgentActionKind::Steer))
                    .child(action_btn("dash-act-pause", "Pause", AgentActionKind::Pause))
                    .child(action_btn("dash-act-cancel", "Cancel", AgentActionKind::Cancel))
                    .child(action_btn("dash-act-retry", "Retry", AgentActionKind::Retry)),
            )
            .into_any_element()
    }
}
