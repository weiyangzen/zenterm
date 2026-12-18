//! Interactive GPUI Sugiyama layered DAG canvas (`CHR-023`, `C-ZT-V180-ZENPI-SYNERGY-SPEC` §3.2).
//!
//! Draws connected agent clusters (`|V| >= 2`) using deterministic coordinates from
//! `zenterm_layout::DagClusterLayout` with token-styled rounded cards, orthogonal edge
//! routing colored by [`AgentEdgeKind`], back-edge cycle indicators, and click-to-inspect.

use super::WindowShell;
use super::colors::Colors;
use gpui::{
    AnyElement, Context, FontWeight, Hsla, IntoElement, MouseButton, ParentElement, SharedString, Styled,
    div, prelude::*, px,
};
use zenterm_layout::{DagClusterLayout, DagEdgeLayout, DagNodeLayout};
use zenterm_view_api::{AgentEdgeKind, AgentStatus};

/// Map [`AgentStatus`] to a `DesignTokens` color.
pub(super) fn status_color(status: AgentStatus, c: &Colors) -> Hsla {
    match status {
        AgentStatus::Running => c.ring,
        AgentStatus::Idle => c.text_muted,
        AgentStatus::WaitingApproval => c.warn,
        AgentStatus::Green => c.success,
        AgentStatus::Red | AgentStatus::Disconnected => c.error,
    }
}

/// Map [`AgentEdgeKind`] to a `DesignTokens` color.
pub(super) fn edge_color(kind: AgentEdgeKind, is_back_edge: bool, c: &Colors) -> Hsla {
    if is_back_edge {
        return c.error;
    }
    match kind {
        AgentEdgeKind::Spawn => c.ring,
        AgentEdgeKind::DependsOn => c.warn,
        AgentEdgeKind::Handoff => c.success,
        AgentEdgeKind::WorktreeOf => c.text_secondary,
        AgentEdgeKind::SharedGoal => c.text_muted,
    }
}

impl WindowShell {
    /// Render one connected Sugiyama DAG cluster at zoom factor `zoom`.
    pub(super) fn render_dag_cluster(
        &self,
        cluster: &DagClusterLayout,
        cluster_idx: usize,
        selected_id: Option<&str>,
        zoom: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = &self.tokens;
        let c = &self.colors;
        let z = zoom.clamp(0.5, 1.8);
        let cw = cluster.width * z;
        let ch = cluster.height * z;

        let mut elements: Vec<AnyElement> = Vec::with_capacity(cluster.edges.len() * 4 + cluster.nodes.len());

        // Draw orthogonal edge segments behind cards.
        for edge in &cluster.edges {
            elements.extend(render_edge_segments(edge, z, c, t.typography.ui_size_small));
        }

        // Draw positioned node cards.
        for node in &cluster.nodes {
            elements.push(self.render_dag_node(node, selected_id == Some(node.agent.id.as_str()), z, cx));
        }

        div()
            .id(("dag-cluster", cluster_idx))
            .debug_selector(move || format!("dag-cluster-{cluster_idx}"))
            .relative()
            .w(px(cw))
            .h(px(ch))
            .rounded(px(t.geometry.tab_radius + 2.0))
            .bg(c.canvas.opacity(0.65))
            .border_1()
            .border_color(if cluster.has_cycle {
                c.error.opacity(0.5)
            } else {
                c.hairline
            })
            .children(elements)
            .into_any_element()
    }

    fn render_dag_node(
        &self,
        node: &DagNodeLayout,
        selected: bool,
        z: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = &self.tokens;
        let c = &self.colors;
        let dot = status_color(node.agent.status, c);
        let id = node.agent.id.clone();
        let hover = !self.style.ignore_hover;

        div()
            .id(SharedString::from(format!("dag-node-{}", node.agent.id)))
            .debug_selector({
                let nid = node.agent.id.clone();
                move || format!("dag-node-{nid}")
            })
            .absolute()
            .left(px(node.x * z))
            .top(px(node.y * z))
            .w(px(node.w * z))
            .h(px(node.h * z))
            .px(px(10.0 * z))
            .py(px(8.0 * z))
            .rounded(px(t.geometry.tab_radius))
            .bg(if selected { c.selected } else { c.elevated })
            .border_1()
            .border_color(if selected { c.ring } else { c.hairline_strong })
            .cursor_pointer()
            .when(hover && !selected, |d| {
                d.hover(|d| d.border_color(c.ring.opacity(0.6)))
            })
            .flex()
            .flex_col()
            .justify_between()
            .overflow_hidden()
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
                            .child(div().flex_shrink_0().size(px(7.0)).rounded_full().bg(dot))
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px((t.typography.ui_size_small * z).clamp(9.0, 15.0)))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(c.text)
                                    .child(SharedString::from(node.agent.label.clone())),
                            ),
                    )
                    .when(node.agent.attention > 0, |d| {
                        d.child(
                            div()
                                .flex_shrink_0()
                                .px(px(5.0))
                                .rounded_full()
                                .bg(c.warn.opacity(0.2))
                                .text_size(px(10.0))
                                .text_color(c.warn)
                                .child(format!("!{}", node.agent.attention)),
                        )
                    }),
            )
            .child(
                div()
                    .truncate()
                    .text_size(px((10.0 * z).clamp(8.5, 13.0)))
                    .text_color(c.text_muted)
                    .child(SharedString::from(if node.agent.summary.is_empty() {
                        format!("{} · {}", node.agent.status.as_str(), node.agent.host)
                    } else {
                        node.agent.summary.clone()
                    })),
            )
            .into_any_element()
    }
}

/// Emit crisp orthogonal segment divs + arrowhead + compact kind label for one [`DagEdgeLayout`].
fn render_edge_segments(edge: &DagEdgeLayout, z: f32, c: &Colors, small_font: f32) -> Vec<AnyElement> {
    let color = edge_color(edge.edge.kind, edge.is_back_edge, c);
    let thickness = if edge.is_back_edge { 2.0 } else { 1.5 };
    let mut out = Vec::new();
    for pair in edge.points.windows(2) {
        let (x0, y0) = (pair[0].0 * z, pair[0].1 * z);
        let (x1, y1) = (pair[1].0 * z, pair[1].1 * z);
        let min_x = x0.min(x1);
        let min_y = y0.min(y1);
        let w = (x1 - x0).abs().max(thickness);
        let h = (y1 - y0).abs().max(thickness);
        out.push(
            div()
                .absolute()
                .left(px(min_x - thickness * 0.5))
                .top(px(min_y - thickness * 0.5))
                .w(px(w))
                .h(px(h))
                .bg(color.opacity(if edge.is_back_edge { 0.85 } else { 0.72 }))
                .into_any_element(),
        );
    }
    if let Some(&(tx, ty)) = edge.points.last() {
        let arrow = if edge.is_back_edge { "◀" } else { "▼" };
        out.push(
            div()
                .absolute()
                .left(px(tx * z - 5.0))
                .top(px(ty * z - 10.0))
                .text_size(px(9.0))
                .text_color(color)
                .child(arrow)
                .into_any_element(),
        );
    }
    if edge.points.len() >= 3 {
        let mx = (edge.points[1].0 + edge.points[2].0) * 0.5 * z;
        let my = edge.points[1].1 * z;
        let tag = if edge.edge.label.is_empty() {
            edge.edge.kind.as_str().to_owned()
        } else {
            format!("{} · {}", edge.edge.kind.as_str(), edge.edge.label)
        };
        out.push(
            div()
                .absolute()
                .left(px((mx - 36.0).max(2.0)))
                .top(px((my - 9.0).max(2.0)))
                .px(px(4.0))
                .rounded(px(4.0))
                .bg(c.elevated.opacity(0.95))
                .border_1()
                .border_color(c.hairline)
                .text_size(px((small_font - 2.0).max(8.5)))
                .text_color(color)
                .child(SharedString::from(tag))
                .into_any_element(),
        );
    }
    out
}
