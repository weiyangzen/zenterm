//! Standalone terminal agent-list & Sugiyama DAG renderer (`TRM-016`,
//! `C-ZT-V180-ZENPI-SYNERGY-SPEC` §3.2).
//!
//! Reuses `zenterm-layout` (`discover_project_agent_graph`, `partition_agent_graph`)
//! directly — zero duplicated layout solver, zero tokio/GPUI deps.
//!
//! Commands wired into `cmd::COMMANDS`:
//! * `zt agents [--project <dir>] [--json]`
//! * `zt dag [--project <dir>] [--watch] [--once] [--json] [--ascii]`
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::io::IsTerminal;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::json;
use zenterm_layout::{
    AGENT_GRAPH_SCHEMA_VERSION, AgentEdgeDto, AgentEdgeKind, AgentGraphSnapshot, AgentKind, AgentNodeDto,
    AgentStatus, DagClusterLayout, PartitionedAgentGraph, discover_project_agent_graph,
    partition_agent_graph,
};
use zenterm_rpc::{ClientError, RpcError};

use crate::cli::{Flag, Matches, Spec};
use crate::cmd::Command;
use crate::cmd::push::existing_dir;
use crate::error::{CliError, Result};
use crate::output::{self, sanitize};
use crate::transport::{CALL_TIMEOUT, Ctx, ERR_HOST_NOT_ATTACHED};

const CARD_H: usize = 5;
const DEFAULT_CARD_W: usize = 30;
const MIN_CARD_W: usize = 22;
const CARD_GAP_X: usize = 2;
const RANK_GAP_Y: usize = 4;

const UP: u8 = 1;
const DOWN: u8 = 2;
const LEFT: u8 = 4;
const RIGHT: u8 = 8;

const ANSI_RESET: &str = "\x1b[0m";
const TINT_MUTED: &str = "\x1b[38;2;100;116;139m";
const TINT_RUNNING: &str = "\x1b[38;2;96;165;250m";
const TINT_IDLE: &str = "\x1b[38;2;148;163;184m";
const TINT_WAIT: &str = "\x1b[38;2;251;191;36m";
const TINT_GREEN: &str = "\x1b[38;2;74;222;128m";
const TINT_RED: &str = "\x1b[38;2;248;113;113m";
const TINT_DISCONN: &str = "\x1b[38;2;161;161;170m";
const TINT_SPAWN: &str = "\x1b[38;2;125;211;252m";
const TINT_DEPENDS: &str = "\x1b[38;2;192;132;252m";
const TINT_HANDOFF: &str = "\x1b[38;2;253;186;116m";
const TINT_WORKTREE: &str = "\x1b[38;2;94;234;212m";
const TINT_GOAL: &str = "\x1b[38;2;165;180;252m";

/// `zt agents [--project <dir>] [--json]`.
pub const AGENTS: Command = Command {
    name: "agents",
    summary: "list project agents from daemon synergy.agent_graph or local DAG files",
    help: "Usage: zt agents [--project <dir>] [--json]\n\n\
           Queries `synergy.agent_graph` over the local UDS daemon when reachable;\n\
           otherwise falls back cleanly to reading `<project>/.zenpi/dag.json` and\n\
           `<project>/blueprints/stack_ir.json` read-only.\n\n  \
           -p, --project <dir>  project root directory (default: current dir)\n      \
               --json           emit AgentGraphSnapshot v1 JSON verbatim\n",
    spec: Spec::new(&[Flag::value("project", Some('p'))]),
    run: run_agents,
    hidden: false,
};

/// `zt dag [--project <dir>] [--watch] [--once] [--json] [--ascii]`.
pub const DAG: Command = Command {
    name: "dag",
    summary: "render standalone Bento cards and layered Sugiyama agent DAGs in any terminal",
    help: "Usage: zt dag [--project <dir>] [--watch] [--once] [--json] [--ascii]\n\n\
           Queries `synergy.agent_graph` over the local UDS daemon when reachable;\n\
           otherwise falls back cleanly to reading `<project>/.zenpi/dag.json` and\n\
           `<project>/blueprints/stack_ir.json` read-only.\n\n  \
           -p, --project <dir>  project root directory (default: current dir)\n  \
           -w, --watch          refresh every 1s until Ctrl-C (or ZT_DAG_WATCH_TICKS)\n      \
               --once           exit after a single frame (useful with --watch)\n      \
               --ascii          use pure ASCII borders and connectors (implies no color)\n      \
               --json           emit AgentGraphSnapshot v1 JSON verbatim\n",
    spec: Spec::new(&[
        Flag::value("project", Some('p')),
        Flag::switch("watch", Some('w')),
        Flag::switch("once", None),
        Flag::switch("ascii", None),
    ]),
    run: run_dag,
    hidden: false,
};

/// Terminal rendering configuration for [`render_agent_graph`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderOpts {
    /// Emit pure ASCII box characters (`+`, `-`, `|`, `-->`) instead of Unicode.
    pub ascii: bool,
    /// Emit ANSI TrueColor status/edge tints (always disabled when `ascii` or `NO_COLOR`).
    pub color: bool,
    /// Target terminal column width used for multi-column Bento card wrapping.
    pub width: usize,
}

impl Default for RenderOpts {
    fn default() -> Self {
        Self {
            ascii: false,
            color: false,
            width: 100,
        }
    }
}

impl RenderOpts {
    /// Resolves options from `--ascii`, `NO_COLOR`, `TERM`, `COLUMNS`, and stdout TTY state.
    pub fn from_env(ascii: bool) -> Self {
        let no_color = std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty());
        let term_dumb = std::env::var("TERM").is_ok_and(|t| t == "dumb");
        let color = !ascii && !no_color && !term_dumb && std::io::stdout().is_terminal();
        let width = std::env::var("COLUMNS")
            .ok()
            .and_then(|s| s.parse::<usize>().ok())
            .map(|w| w.clamp(40, 240))
            .unwrap_or(100);
        Self { ascii, color, width }
    }
}

#[derive(Clone, Copy)]
struct Glyphs {
    tl: char,
    tr: char,
    bl: char,
    br: char,
    arrow_down: char,
    arrow_left: char,
    branch_mid: &'static str,
    branch_last: &'static str,
    arrow_str: &'static str,
    sep: &'static str,
}

impl Glyphs {
    const fn new(ascii: bool) -> Self {
        if ascii {
            Self {
                tl: '+',
                tr: '+',
                bl: '+',
                br: '+',
                arrow_down: 'v',
                arrow_left: '<',
                branch_mid: "|-",
                branch_last: "`-",
                arrow_str: "-->",
                sep: "|",
            }
        } else {
            Self {
                tl: '╭',
                tr: '╮',
                bl: '╰',
                br: '╯',
                arrow_down: '▼',
                arrow_left: '◀',
                branch_mid: "├─",
                branch_last: "└─",
                arrow_str: "──▶",
                sep: "·",
            }
        }
    }
}

fn status_glyph(status: AgentStatus, ascii: bool) -> char {
    match (status, ascii) {
        (AgentStatus::Running, false) => '●',
        (AgentStatus::Idle, false) => '○',
        (AgentStatus::WaitingApproval, false) => '▲',
        (AgentStatus::Green, false) => '✓',
        (AgentStatus::Red, false) => '✗',
        (AgentStatus::Disconnected, false) => '◌',
        (AgentStatus::Running, true) => '*',
        (AgentStatus::Idle, true) => 'o',
        (AgentStatus::WaitingApproval, true) => '!',
        (AgentStatus::Green, true) => '+',
        (AgentStatus::Red, true) => 'x',
        (AgentStatus::Disconnected, true) => '?',
    }
}

fn status_tint(status: AgentStatus) -> &'static str {
    match status {
        AgentStatus::Running => TINT_RUNNING,
        AgentStatus::Idle => TINT_IDLE,
        AgentStatus::WaitingApproval => TINT_WAIT,
        AgentStatus::Green => TINT_GREEN,
        AgentStatus::Red => TINT_RED,
        AgentStatus::Disconnected => TINT_DISCONN,
    }
}

fn edge_tint(kind: AgentEdgeKind) -> &'static str {
    match kind {
        AgentEdgeKind::Spawn => TINT_SPAWN,
        AgentEdgeKind::DependsOn => TINT_DEPENDS,
        AgentEdgeKind::Handoff => TINT_HANDOFF,
        AgentEdgeKind::WorktreeOf => TINT_WORKTREE,
        AgentEdgeKind::SharedGoal => TINT_GOAL,
    }
}

fn kind_name(kind: AgentKind) -> &'static str {
    match kind {
        AgentKind::ZenpiHeadless => "zenpi_headless",
        AgentKind::ZentermJob => "zenterm_job",
        AgentKind::Claude => "claude",
        AgentKind::Codex => "codex",
        AgentKind::Shell => "shell",
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn resolve_project_dir(project: Option<&str>) -> Result<PathBuf> {
    match project {
        Some(p) => Ok(PathBuf::from(existing_dir(p)?)),
        None => std::env::current_dir().map_err(|e| CliError::io("current dir", e)),
    }
}

/// Fetches `AgentGraphSnapshot` v1 over UDS `synergy.agent_graph`, falling back cleanly
/// to local read-only discovery (`<project>/.zenpi/dag.json` & `blueprints/stack_ir.json`).
pub fn fetch_agent_graph(ctx: &Ctx, project: Option<&str>) -> Result<AgentGraphSnapshot> {
    let project_path = resolve_project_dir(project)?;
    let project_str = project_path.to_string_lossy().into_owned();

    if let Some(mut client) = ctx.connect()? {
        match client.call_timeout(
            "synergy.agent_graph",
            json!({ "project_root": project_str }),
            CALL_TIMEOUT,
        ) {
            Ok(val) => {
                if let Ok(snap) = serde_json::from_value::<AgentGraphSnapshot>(val)
                    && snap.schema_version == AGENT_GRAPH_SCHEMA_VERSION
                {
                    return Ok(snap);
                }
            }
            Err(ClientError::Rpc(e))
                if e.code == RpcError::METHOD_NOT_FOUND || e.code == ERR_HOST_NOT_ATTACHED => {}
            Err(ClientError::Io(_)) => {}
            Err(e) => return Err(e.into()),
        }
    }

    Ok(discover_project_agent_graph(
        &project_path,
        now_ms(),
        Vec::new(),
        Vec::new(),
    ))
}

fn run_agents(ctx: &Ctx, m: &Matches) -> Result<()> {
    m.max_positionals(0, "agents")?;
    let snap = fetch_agent_graph(ctx, m.value("project"))?;
    if ctx.json {
        let val = serde_json::to_value(&snap)
            .map_err(|e| CliError::Invalid(format!("agents: serialize snapshot: {e}")))?;
        return output::json(&val);
    }
    if snap.agents.is_empty() {
        return output::out("No agents discovered.\n");
    }
    let opts = RenderOpts::from_env(false);
    let mut out = String::new();
    for a in &snap.agents {
        let glyph = status_glyph(a.status, false);
        let badge = if a.attention > 0 {
            format!("!{}", a.attention)
        } else {
            String::new()
        };
        let summary = if a.summary.is_empty() {
            a.status.as_str().to_owned()
        } else {
            sanitize(&a.summary)
        };
        let label = sanitize(&a.label);
        let host = sanitize(&a.host);
        let id = sanitize(&a.id);
        let glyph_s = paint(opts.color, status_tint(a.status), &glyph.to_string());
        let badge_s = if badge.is_empty() {
            String::new()
        } else {
            format!(" {}", paint(opts.color, TINT_WAIT, &badge))
        };
        out.push_str(&format!(
            "{glyph_s} {:<18} {:<18} {:<14} {:<10} {}{}\n",
            truncate_width(&id, 18),
            truncate_width(&label, 18),
            kind_name(a.kind),
            truncate_width(&host, 10),
            summary,
            badge_s
        ));
    }
    output::out(&out)
}

fn run_dag(ctx: &Ctx, m: &Matches) -> Result<()> {
    m.max_positionals(0, "dag")?;
    let watch = m.flag("watch");
    let once = m.flag("once");
    let opts = RenderOpts::from_env(m.flag("ascii"));
    let project = m.value("project");

    let max_ticks = if once {
        Some(1usize)
    } else if watch {
        std::env::var("ZT_DAG_WATCH_TICKS")
            .ok()
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|&n| n > 0)
    } else {
        Some(1usize)
    };

    let mut tick = 0usize;
    loop {
        let snap = fetch_agent_graph(ctx, project)?;
        if ctx.json {
            let val = serde_json::to_value(&snap)
                .map_err(|e| CliError::Invalid(format!("dag: serialize snapshot: {e}")))?;
            output::json(&val)?;
        } else {
            let partitioned = partition_agent_graph(&snap);
            let mut frame = String::new();
            if watch && tick > 0 && opts.color {
                frame.push_str("\x1b[2J\x1b[H");
            }
            frame.push_str(&render_agent_graph(&partitioned, opts));
            output::out(&frame)?;
        }
        tick += 1;
        if max_ticks.is_some_and(|limit| tick >= limit) {
            break;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    Ok(())
}

/// Renders a [`PartitionedAgentGraph`] into standalone multi-column Bento cards
/// (isolated nodes) and layered Sugiyama DAGs (connected components).
pub fn render_agent_graph(partition: &PartitionedAgentGraph, opts: RenderOpts) -> String {
    let g = Glyphs::new(opts.ascii);
    let mut out = String::new();

    let independent_count = partition.independent_cards.len();
    let dag_nodes: usize = partition.dag_clusters.iter().map(|c| c.nodes.len()).sum();
    let total_agents = independent_count + dag_nodes;
    let total_attention: u32 = partition
        .independent_cards
        .iter()
        .map(|a| a.attention)
        .sum::<u32>()
        + partition
            .dag_clusters
            .iter()
            .flat_map(|c| c.nodes.iter())
            .map(|n| n.agent.attention)
            .sum::<u32>();

    let root_suffix = if partition.project_root.is_empty() {
        String::new()
    } else {
        format!("  [{}]", sanitize(&partition.project_root))
    };
    let attn_part = if total_attention > 0 {
        format!(
            " {} {}",
            g.sep,
            paint(opts.color, TINT_WAIT, &format!("!{total_attention} attention"))
        )
    } else {
        String::new()
    };
    out.push_str(&format!(
        "Zenterm Agent Graph  {}  {} agents ({} standalone, {} in {} DAGs){attn_part}{root_suffix}\n",
        g.sep,
        total_agents,
        independent_count,
        dag_nodes,
        partition.dag_clusters.len()
    ));

    if total_agents == 0 {
        out.push_str("No agents discovered.\n");
        return out;
    }

    if !partition.independent_cards.is_empty() {
        out.push_str(&format!("\nIndependent Agents ({independent_count})\n"));
        render_card_grid(&partition.independent_cards, opts, &mut out);
    }

    if !partition.dag_clusters.is_empty() {
        out.push_str(&format!("\nRelation DAGs ({})\n", partition.dag_clusters.len()));
        for cluster in &partition.dag_clusters {
            render_dag_cluster(cluster, opts, &mut out);
        }
    }

    out
}

fn render_card_grid(cards: &[AgentNodeDto], opts: RenderOpts, out: &mut String) {
    let card_w = opts.width.clamp(MIN_CARD_W, DEFAULT_CARD_W);
    let cols = ((opts.width + CARD_GAP_X) / (card_w + CARD_GAP_X)).clamp(1, 4);
    for chunk in cards.chunks(cols) {
        let total_w = chunk.len() * card_w + chunk.len().saturating_sub(1) * CARD_GAP_X;
        let mut grid = CellGrid::new(total_w, CARD_H, opts.ascii);
        for (i, agent) in chunk.iter().enumerate() {
            let x = i * (card_w + CARD_GAP_X);
            grid.draw_card(x, 0, card_w, agent, opts.ascii);
        }
        grid.render(opts.color, out);
    }
}

fn render_dag_cluster(cluster: &DagClusterLayout, opts: RenderOpts, out: &mut String) {
    let g = Glyphs::new(opts.ascii);
    let cycle_tag = if cluster.has_cycle { "  [CYCLE]" } else { "" };
    let cycle_disp = if cluster.has_cycle {
        paint(opts.color, TINT_WAIT, cycle_tag)
    } else {
        String::new()
    };
    out.push_str(&format!(
        "\nCluster {}  ({} nodes {} {} edges {} {} ranks){cycle_disp}\n",
        sanitize(&cluster.cluster_id),
        cluster.nodes.len(),
        g.sep,
        cluster.edges.len(),
        g.sep,
        cluster.ranks
    ));

    // Group cluster nodes by the Sugiyama ranks computed by `zenterm-layout`.
    let mut by_rank: Vec<Vec<&zenterm_layout::DagNodeLayout>> = vec![Vec::new(); cluster.ranks.max(1)];
    for node in &cluster.nodes {
        if node.rank < by_rank.len() {
            by_rank[node.rank].push(node);
        }
    }
    for row in &mut by_rank {
        row.sort_by_key(|n| n.order);
    }

    let max_cols = by_rank.iter().map(Vec::len).max().unwrap_or(1);
    let fit_w = if max_cols > 1 {
        opts.width
            .saturating_sub((max_cols - 1) * CARD_GAP_X)
            .checked_div(max_cols)
            .unwrap_or(MIN_CARD_W)
    } else {
        DEFAULT_CARD_W
    };
    let card_w = fit_w.clamp(MIN_CARD_W, DEFAULT_CARD_W);

    let content_w = max_cols * card_w + max_cols.saturating_sub(1) * CARD_GAP_X;
    let back_edges_count = cluster.edges.iter().filter(|e| e.is_back_edge).count();
    let skip_edges_count = cluster
        .edges
        .iter()
        .filter(|e| !e.is_back_edge)
        .filter(|e| {
            let sr = cluster
                .nodes
                .iter()
                .find(|n| n.agent.id == e.edge.from)
                .map(|n| n.rank)
                .unwrap_or(0);
            let tr = cluster
                .nodes
                .iter()
                .find(|n| n.agent.id == e.edge.to)
                .map(|n| n.rank)
                .unwrap_or(0);
            tr > sr + 1 || tr == sr
        })
        .count();

    let extra_lanes = back_edges_count + skip_edges_count;
    let extra_label_w = if back_edges_count > 0 { 22 } else { 0 };
    let canvas_w = content_w
        + if extra_lanes > 0 {
            3 + extra_lanes * 3 + extra_label_w
        } else {
            0
        };
    let canvas_h = by_rank.len() * CARD_H + by_rank.len().saturating_sub(1) * RANK_GAP_Y;

    let mut grid = CellGrid::new(canvas_w, canvas_h, opts.ascii);
    let mut pos_by_id: BTreeMap<&str, (usize, usize, usize)> = BTreeMap::new(); // (x, y, rank)

    for (r, row) in by_rank.iter().enumerate() {
        let row_w = row.len() * card_w + row.len().saturating_sub(1) * CARD_GAP_X;
        let x0 = (content_w.saturating_sub(row_w)) / 2;
        let y = r * (CARD_H + RANK_GAP_Y);
        for (idx, node) in row.iter().enumerate() {
            let x = x0 + idx * (card_w + CARD_GAP_X);
            grid.draw_card(x, y, card_w, &node.agent, opts.ascii);
            pos_by_id.insert(node.agent.id.as_str(), (x, y, r));
        }
    }

    let mut lane_idx = 0usize;
    let mut back_label_rows: BTreeMap<usize, bool> = BTreeMap::new();

    for edge in &cluster.edges {
        let Some(&(sx, sy, sr)) = pos_by_id.get(edge.edge.from.as_str()) else {
            continue;
        };
        let Some(&(tx, ty, tr)) = pos_by_id.get(edge.edge.to.as_str()) else {
            continue;
        };
        let tint = Some(edge_tint(edge.edge.kind));
        let src_cx = sx + card_w / 2;
        let tgt_cx = tx + card_w / 2;

        if edge.is_back_edge || sr == tr {
            let gx = content_w + 3 + lane_idx * 3;
            lane_idx += 1;
            let src_mid_y = sy + 2;
            let tgt_mid_y = ty + 2;
            grid.route_right_gutter(sx + card_w - 1, src_mid_y, tx + card_w - 1, tgt_mid_y, gx, tint);
            if edge.is_back_edge {
                let tag = format!("[back: {}]", edge.edge.kind.as_str());
                let mut ly = src_mid_y.midpoint(tgt_mid_y);
                while back_label_rows.contains_key(&ly) && ly + 1 < canvas_h {
                    ly += 1;
                }
                back_label_rows.insert(ly, true);
                grid.write_text(gx + 2, ly, &tag, Some(TINT_WAIT));
            }
        } else if tr == sr + 1 {
            let y_exit = sy + CARD_H - 1;
            let y_mid = sy + CARD_H + 1;
            let y_arrow = ty - 1;
            grid.add_line(src_cx, y_exit, DOWN, tint);
            grid.draw_vertical(src_cx, y_exit + 1, y_mid, tint);
            grid.draw_horizontal(src_cx, tgt_cx, y_mid, tint);
            if src_cx != tgt_cx {
                grid.add_line(src_cx, y_mid, UP, tint);
                grid.add_line(tgt_cx, y_mid, DOWN, tint);
            }
            if y_mid + 1 < y_arrow {
                grid.draw_vertical(tgt_cx, y_mid + 1, y_arrow - 1, tint);
            }
            grid.set_arrow(tgt_cx, y_arrow, g.arrow_down, tint);
            // Put compact inline edge label right next to the stem when unobstructed.
            if let Some(tag) = short_edge_tag(&edge.edge) {
                let lx = tgt_cx + 2;
                if lx + display_width(&tag) < content_w
                    && grid.is_blank_span(lx, y_arrow, display_width(&tag))
                {
                    grid.write_text(lx, y_arrow, &tag, tint);
                }
            }
        } else {
            // Skip edge spanning >= 2 ranks: route cleanly down the right gutter.
            let gx = content_w + 3 + lane_idx * 3;
            lane_idx += 1;
            let y_exit = sy + CARD_H - 1;
            let y_top_bus = sy + CARD_H + 1;
            let y_bot_bus = ty - 2;
            let y_arrow = ty - 1;
            grid.add_line(src_cx, y_exit, DOWN, tint);
            grid.draw_vertical(src_cx, y_exit + 1, y_top_bus, tint);
            grid.draw_horizontal(src_cx, gx, y_top_bus, tint);
            grid.add_line(src_cx, y_top_bus, UP, tint);
            grid.draw_vertical(gx, y_top_bus, y_bot_bus, tint);
            grid.draw_horizontal(tgt_cx, gx, y_bot_bus, tint);
            grid.add_line(tgt_cx, y_bot_bus, DOWN, tint);
            grid.set_arrow(tgt_cx, y_arrow, g.arrow_down, tint);
        }
    }

    grid.render(opts.color, out);

    // Emit crisp zero-occlusion edge legend with exact kinds, messages, and back-edge tags.
    if !cluster.edges.is_empty() {
        out.push_str("Edges:\n");
        let last = cluster.edges.len() - 1;
        for (idx, e) in cluster.edges.iter().enumerate() {
            let branch = if idx == last { g.branch_last } else { g.branch_mid };
            let from = sanitize(&e.edge.from);
            let to = sanitize(&e.edge.to);
            let arrow = paint(opts.color, edge_tint(e.edge.kind), g.arrow_str);
            let mut tags = vec![e.edge.kind.as_str().to_owned()];
            if e.edge.pending_messages > 0 {
                tags.push(format!("{} msg", e.edge.pending_messages));
            } else if !e.edge.label.is_empty() {
                tags.push(sanitize(&e.edge.label));
            }
            if e.is_back_edge {
                tags.push("back-edge".to_owned());
            }
            let meta = tags.join(&format!(" {} ", g.sep));
            let meta_disp = if e.is_back_edge {
                paint(opts.color, TINT_WAIT, &format!("[{meta}]"))
            } else {
                paint(opts.color, edge_tint(e.edge.kind), &format!("[{meta}]"))
            };
            out.push_str(&format!("  {branch} {from} {arrow} {to}  {meta_disp}\n"));
        }
    }
}

fn short_edge_tag(e: &AgentEdgeDto) -> Option<String> {
    if e.pending_messages > 0 {
        Some(format!("{}({})", e.kind.as_str(), e.pending_messages))
    } else if !e.label.is_empty() {
        Some(format!("{}:{}", e.kind.as_str(), sanitize(&e.label)))
    } else {
        Some(e.kind.as_str().to_owned())
    }
}

#[derive(Clone, Copy)]
struct Cell {
    ch: char,
    mask: u8,
    tint: Option<&'static str>,
    arrow: bool,
    corner: bool,
}

impl Default for Cell {
    fn default() -> Self {
        Self {
            ch: ' ',
            mask: 0,
            tint: None,
            arrow: false,
            corner: false,
        }
    }
}

struct CellGrid {
    w: usize,
    h: usize,
    ascii: bool,
    cells: Vec<Cell>,
}

impl CellGrid {
    fn new(w: usize, h: usize, ascii: bool) -> Self {
        let w = w.max(1);
        let h = h.max(1);
        Self {
            w,
            h,
            ascii,
            cells: vec![Cell::default(); w * h],
        }
    }

    fn idx(&self, x: usize, y: usize) -> Option<usize> {
        (x < self.w && y < self.h).then_some(y * self.w + x)
    }

    fn is_blank_span(&self, x: usize, y: usize, len: usize) -> bool {
        (x..x + len).all(|cx| {
            self.idx(cx, y)
                .is_some_and(|i| self.cells[i].ch == ' ' && self.cells[i].mask == 0)
        })
    }

    fn set_corner(&mut self, x: usize, y: usize, ch: char, tint: Option<&'static str>) {
        if let Some(i) = self.idx(x, y) {
            self.cells[i] = Cell {
                ch,
                mask: 0,
                tint,
                arrow: false,
                corner: true,
            };
        }
    }

    fn set_arrow(&mut self, x: usize, y: usize, ch: char, tint: Option<&'static str>) {
        if let Some(i) = self.idx(x, y) {
            self.cells[i] = Cell {
                ch,
                mask: 0,
                tint,
                arrow: true,
                corner: false,
            };
        }
    }

    fn add_line(&mut self, x: usize, y: usize, dir: u8, tint: Option<&'static str>) {
        let Some(i) = self.idx(x, y) else { return };
        if self.cells[i].arrow || self.cells[i].corner {
            return;
        }
        let mask = self.cells[i].mask | dir;
        self.cells[i].mask = mask;
        self.cells[i].ch = box_char(mask, self.ascii);
        if tint.is_some() {
            self.cells[i].tint = tint;
        }
    }

    fn draw_horizontal(&mut self, x1: usize, x2: usize, y: usize, tint: Option<&'static str>) {
        let (lo, hi) = if x1 <= x2 { (x1, x2) } else { (x2, x1) };
        if lo == hi {
            return;
        }
        for x in lo..=hi {
            let mut dir = 0;
            if x > lo {
                dir |= LEFT;
            }
            if x < hi {
                dir |= RIGHT;
            }
            self.add_line(x, y, dir, tint);
        }
    }

    fn draw_vertical(&mut self, x: usize, y1: usize, y2: usize, tint: Option<&'static str>) {
        let (lo, hi) = if y1 <= y2 { (y1, y2) } else { (y2, y1) };
        if lo == hi {
            self.add_line(x, lo, UP | DOWN, tint);
            return;
        }
        for y in lo..=hi {
            let mut dir = 0;
            if y > lo {
                dir |= UP;
            }
            if y < hi {
                dir |= DOWN;
            }
            self.add_line(x, y, dir, tint);
        }
    }

    fn route_right_gutter(
        &mut self,
        src_right: usize,
        src_y: usize,
        tgt_right: usize,
        tgt_y: usize,
        gutter_x: usize,
        tint: Option<&'static str>,
    ) {
        let g = Glyphs::new(self.ascii);
        self.add_line(src_right, src_y, RIGHT, tint);
        self.draw_horizontal(src_right, gutter_x, src_y, tint);
        self.draw_vertical(gutter_x, src_y, tgt_y, tint);
        self.draw_horizontal(tgt_right + 1, gutter_x, tgt_y, tint);
        self.set_arrow(tgt_right + 1, tgt_y, g.arrow_left, tint);
    }

    fn write_text(&mut self, mut x: usize, y: usize, text: &str, tint: Option<&'static str>) {
        for c in text.chars() {
            let w = char_width(c);
            if w == 0 {
                continue;
            }
            let Some(i) = self.idx(x, y) else { break };
            if w == 2 && x + 1 >= self.w {
                break;
            }
            self.cells[i] = Cell {
                ch: c,
                mask: 0,
                tint,
                arrow: false,
                corner: false,
            };
            if w == 2
                && let Some(cont) = self.idx(x + 1, y)
            {
                self.cells[cont] = Cell {
                    ch: '\0',
                    mask: 0,
                    tint,
                    arrow: false,
                    corner: false,
                };
            }
            x += w;
        }
    }

    fn draw_card(&mut self, x: usize, y: usize, w: usize, agent: &AgentNodeDto, ascii: bool) {
        let g = Glyphs::new(ascii);
        let inner = w.saturating_sub(2);
        let border_tint = if agent.attention > 0 {
            Some(TINT_WAIT)
        } else {
            Some(TINT_MUTED)
        };

        // Top and bottom borders.
        self.set_corner(x, y, g.tl, border_tint);
        self.set_corner(x + w - 1, y, g.tr, border_tint);
        self.set_corner(x, y + CARD_H - 1, g.bl, border_tint);
        self.set_corner(x + w - 1, y + CARD_H - 1, g.br, border_tint);
        for dx in 1..w - 1 {
            self.add_line(x + dx, y, LEFT | RIGHT, border_tint);
            self.add_line(x + dx, y + CARD_H - 1, LEFT | RIGHT, border_tint);
        }
        // Side borders.
        for dy in 1..CARD_H - 1 {
            self.add_line(x, y + dy, UP | DOWN, border_tint);
            self.add_line(x + w - 1, y + dy, UP | DOWN, border_tint);
        }

        // Line 1: status glyph + label + optional right-aligned `!N` badge.
        let inner_text = inner.saturating_sub(2);
        let glyph = status_glyph(agent.status, ascii);
        let badge = if agent.attention > 0 {
            format!("!{}", agent.attention)
        } else {
            String::new()
        };
        let badge_w = display_width(&badge);
        let label_budget = if badge_w > 0 {
            inner_text.saturating_sub(2 + badge_w + 1)
        } else {
            inner_text.saturating_sub(2)
        };
        let label = truncate_width(&sanitize(&agent.label), label_budget);
        self.write_text(x + 2, y + 1, &glyph.to_string(), Some(status_tint(agent.status)));
        self.write_text(x + 4, y + 1, &label, None);
        if badge_w > 0 {
            let bx = x + w - 2 - badge_w;
            self.write_text(bx, y + 1, &badge, Some(TINT_WAIT));
        }

        // Line 2: kind · host.
        let meta = format!("{} {} {}", kind_name(agent.kind), g.sep, sanitize(&agent.host));
        self.write_text(x + 2, y + 2, &truncate_width(&meta, inner_text), Some(TINT_MUTED));

        // Line 3: summary (or status name when empty).
        let raw_sum = if agent.summary.trim().is_empty() {
            agent.status.as_str().to_owned()
        } else {
            sanitize(&agent.summary)
        };
        self.write_text(x + 2, y + 3, &truncate_width(&raw_sum, inner_text), None);
    }

    fn render(&self, color: bool, out: &mut String) {
        for y in 0..self.h {
            let row = &self.cells[y * self.w..(y + 1) * self.w];
            let end = row
                .iter()
                .rposition(|c| c.ch != ' ' && c.ch != '\0')
                .map_or(0, |i| i + 1);
            let mut active_tint: Option<&'static str> = None;
            for cell in &row[..end] {
                if cell.ch == '\0' {
                    continue;
                }
                if color && cell.tint != active_tint {
                    if active_tint.is_some() {
                        out.push_str(ANSI_RESET);
                    }
                    if let Some(t) = cell.tint {
                        out.push_str(t);
                    }
                    active_tint = cell.tint;
                }
                out.push(cell.ch);
            }
            if color && active_tint.is_some() {
                out.push_str(ANSI_RESET);
            }
            out.push('\n');
        }
    }
}

fn box_char(mask: u8, ascii: bool) -> char {
    if ascii {
        let v = (mask & (UP | DOWN)) != 0;
        let h = (mask & (LEFT | RIGHT)) != 0;
        return match (v, h) {
            (true, true) => '+',
            (true, false) => '|',
            (false, true) => '-',
            (false, false) => ' ',
        };
    }
    const H: u8 = LEFT | RIGHT;
    const V: u8 = UP | DOWN;
    const DR: u8 = DOWN | RIGHT;
    const DL: u8 = DOWN | LEFT;
    const UR: u8 = UP | RIGHT;
    const UL: u8 = UP | LEFT;
    const UDR: u8 = UP | DOWN | RIGHT;
    const UDL: u8 = UP | DOWN | LEFT;
    const DLR: u8 = DOWN | LEFT | RIGHT;
    const ULR: u8 = UP | LEFT | RIGHT;
    match mask {
        0 => ' ',
        H | LEFT | RIGHT => '─',
        V | UP | DOWN => '│',
        DR => '┌',
        DL => '┐',
        UR => '└',
        UL => '┘',
        UDR => '├',
        UDL => '┤',
        DLR => '┬',
        ULR => '┴',
        _ => '┼',
    }
}

fn paint(color: bool, tint: &str, text: &str) -> String {
    if color {
        format!("{tint}{text}{ANSI_RESET}")
    } else {
        text.to_owned()
    }
}

fn char_width(c: char) -> usize {
    if c.is_control() {
        return 0;
    }
    let u = c as u32;
    if matches!(
        u,
        0x0300..=0x036F | 0x200B..=0x200D | 0xFE00..=0xFE0F
    ) {
        return 0;
    }
    if matches!(
        u,
        0x1100..=0x115F
            | 0x2E80..=0x303E
            | 0x3041..=0x33FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE10..=0xFE19
            | 0xFE30..=0xFE6F
            | 0xFF00..=0xFF60
            | 0xFFE0..=0xFFE6
            | 0x20000..=0x2FFFD
            | 0x30000..=0x3FFFD
    ) {
        2
    } else {
        1
    }
}

fn display_width(s: &str) -> usize {
    s.chars().map(char_width).sum()
}

fn truncate_width(s: &str, max_w: usize) -> String {
    if max_w == 0 {
        return String::new();
    }
    if display_width(s) <= max_w {
        return s.to_owned();
    }
    let mut out = String::new();
    let mut w = 0usize;
    let target = max_w.saturating_sub(1);
    for c in s.chars() {
        let cw = char_width(c);
        if w + cw > target {
            break;
        }
        out.push(c);
        w += cw;
    }
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::parse;
    use crate::transport::tests::fake_daemon;
    use serde_json::Value;
    use zenterm_layout::AgentRuntimeMode;
    use zenterm_rpc::{CallCtx, Router};

    fn node(id: &str, status: AgentStatus, attention: u32, summary: &str) -> AgentNodeDto {
        AgentNodeDto {
            id: id.into(),
            label: id.into(),
            kind: AgentKind::ZenpiHeadless,
            runtime_mode: AgentRuntimeMode::Headless,
            host: "local".into(),
            cwd: "/repo".into(),
            worktree: "main".into(),
            status,
            summary: summary.into(),
            attention,
            heartbeat_ms: 1000,
            session_ref: None,
            block_id: None,
        }
    }

    #[test]
    fn renders_isolated_only_as_multi_column_unicode_bento_cards() {
        let snap = AgentGraphSnapshot {
            schema_version: AGENT_GRAPH_SCHEMA_VERSION,
            project_root: "/repo".into(),
            generated_ms: 10,
            agents: vec![
                node("solo-a", AgentStatus::Running, 0, "working"),
                node("solo-b", AgentStatus::WaitingApproval, 2, "approve rm"),
            ],
            edges: vec![],
        };
        let p = partition_agent_graph(&snap);
        let out = render_agent_graph(
            &p,
            RenderOpts {
                ascii: false,
                color: false,
                width: 80,
            },
        );
        assert!(out.contains("Independent Agents (2)"), "{out}");
        assert!(!out.contains("Relation DAGs"), "{out}");
        assert!(
            out.contains('╭') && out.contains('╯') && out.contains('│'),
            "{out}"
        );
        assert!(out.contains("!2"), "{out}");
        assert!(out.contains("zenpi_headless"), "{out}");
        assert!(
            !out.contains("\x1b["),
            "NO_COLOR output must not contain ANSI: {out}"
        );
    }

    #[test]
    fn renders_dag_only_with_unicode_box_drawing_and_edge_labels() {
        let snap = AgentGraphSnapshot {
            schema_version: AGENT_GRAPH_SCHEMA_VERSION,
            project_root: "/repo".into(),
            generated_ms: 10,
            agents: vec![
                node("root", AgentStatus::Running, 0, "coordinator"),
                node("child-1", AgentStatus::Green, 0, "done"),
                node("child-2", AgentStatus::Running, 0, "coding"),
            ],
            edges: vec![
                AgentEdgeDto {
                    from: "root".into(),
                    to: "child-1".into(),
                    kind: AgentEdgeKind::Spawn,
                    label: String::new(),
                    pending_messages: 0,
                },
                AgentEdgeDto {
                    from: "root".into(),
                    to: "child-2".into(),
                    kind: AgentEdgeKind::Handoff,
                    label: String::new(),
                    pending_messages: 3,
                },
            ],
        };
        let p = partition_agent_graph(&snap);
        let out = render_agent_graph(
            &p,
            RenderOpts {
                ascii: false,
                color: false,
                width: 100,
            },
        );
        assert!(!out.contains("Independent Agents"), "{out}");
        assert!(out.contains("Relation DAGs (1)"), "{out}");
        for glyph in ['╭', '╮', '╰', '╯', '┬', '▼', '├', '└'] {
            assert!(out.contains(glyph), "missing glyph {glyph:?} in:\n{out}");
        }
        assert!(out.contains("──▶"), "{out}");
        assert!(out.contains("spawn"), "{out}");
        assert!(out.contains("handoff"), "{out}");
        assert!(out.contains("3 msg"), "{out}");
    }

    #[test]
    fn renders_mixed_isolated_and_dag_clusters() {
        let snap = AgentGraphSnapshot {
            schema_version: AGENT_GRAPH_SCHEMA_VERSION,
            project_root: "/repo".into(),
            generated_ms: 10,
            agents: vec![
                node("solo", AgentStatus::Idle, 0, "standby"),
                node("m", AgentStatus::Running, 0, "lead"),
                node("w", AgentStatus::WaitingApproval, 1, "needs ok"),
            ],
            edges: vec![AgentEdgeDto {
                from: "m".into(),
                to: "w".into(),
                kind: AgentEdgeKind::DependsOn,
                label: "TRM-016".into(),
                pending_messages: 0,
            }],
        };
        let p = partition_agent_graph(&snap);
        let out = render_agent_graph(
            &p,
            RenderOpts {
                ascii: false,
                color: false,
                width: 100,
            },
        );
        assert!(out.contains("Independent Agents (1)"), "{out}");
        assert!(out.contains("Relation DAGs (1)"), "{out}");
        assert!(out.contains("depends_on"), "{out}");
        assert!(out.contains("!1"), "{out}");
    }

    #[test]
    fn renders_cycle_back_edge_with_tag() {
        let snap = AgentGraphSnapshot {
            schema_version: AGENT_GRAPH_SCHEMA_VERSION,
            project_root: "/repo".into(),
            generated_ms: 10,
            agents: vec![
                node("a", AgentStatus::Running, 0, "ping"),
                node("b", AgentStatus::Running, 0, "pong"),
            ],
            edges: vec![
                AgentEdgeDto {
                    from: "a".into(),
                    to: "b".into(),
                    kind: AgentEdgeKind::Handoff,
                    label: String::new(),
                    pending_messages: 0,
                },
                AgentEdgeDto {
                    from: "b".into(),
                    to: "a".into(),
                    kind: AgentEdgeKind::SharedGoal,
                    label: String::new(),
                    pending_messages: 0,
                },
            ],
        };
        let p = partition_agent_graph(&snap);
        let out = render_agent_graph(
            &p,
            RenderOpts {
                ascii: false,
                color: false,
                width: 100,
            },
        );
        assert!(out.contains("[CYCLE]"), "{out}");
        assert!(out.contains("[back:"), "{out}");
        assert!(out.contains("back-edge"), "{out}");
        assert!(out.contains("shared_goal"), "{out}");
    }

    #[test]
    fn ascii_and_color_modes_behave_cleanly() {
        let snap = AgentGraphSnapshot {
            schema_version: AGENT_GRAPH_SCHEMA_VERSION,
            project_root: "/repo".into(),
            generated_ms: 10,
            agents: vec![
                node("solo", AgentStatus::Green, 0, "ok"),
                node("a", AgentStatus::Running, 0, "p"),
                node("b", AgentStatus::Red, 1, "err"),
            ],
            edges: vec![AgentEdgeDto {
                from: "a".into(),
                to: "b".into(),
                kind: AgentEdgeKind::WorktreeOf,
                label: "wt-1".into(),
                pending_messages: 0,
            }],
        };
        let p = partition_agent_graph(&snap);
        let ascii = render_agent_graph(
            &p,
            RenderOpts {
                ascii: true,
                color: false,
                width: 100,
            },
        );
        assert!(
            ascii.contains("+--") && ascii.contains('|') && ascii.contains("-->"),
            "{ascii}"
        );
        assert!(!ascii.contains('╭') && !ascii.contains("\x1b["), "{ascii}");

        let color = render_agent_graph(
            &p,
            RenderOpts {
                ascii: false,
                color: true,
                width: 100,
            },
        );
        assert!(color.contains("\x1b[38;2;"), "expected TrueColor tint:\n{color}");
        assert!(color.contains(ANSI_RESET), "{color}");
    }

    #[test]
    fn fetch_prefers_uds_and_falls_back_to_local_dag_json() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(tmp.path().join(".zenpi")).unwrap();
        std::fs::write(
            tmp.path().join(".zenpi/dag.json"),
            r#"{"nodes":{"m":{"id":"m","status":"open","worker":"master","children":["w"]},"w":{"id":"w","parent":"m","status":"waiting_approval","summary":"ok?"}},"messages":[{"from":"m","to":"w"}]}"#,
        )
        .unwrap();

        // Fallback when daemon socket is absent.
        let ctx_no_daemon = Ctx {
            json: true,
            block: None,
            socket: "/nonexistent/zt-dag.sock".into(),
            push_skips_socket: false,
        };
        let local = fetch_agent_graph(&ctx_no_daemon, tmp.path().to_str()).expect("local fallback");
        assert_eq!(local.schema_version, AGENT_GRAPH_SCHEMA_VERSION);
        assert_eq!(local.agents.len(), 2);
        assert!(local.edges.iter().any(|e| e.kind == AgentEdgeKind::Spawn));
        assert!(
            local
                .edges
                .iter()
                .any(|e| e.kind == AgentEdgeKind::Handoff && e.pending_messages == 1)
        );

        // UDS takes precedence when reachable.
        let router = Router::new();
        router.register("synergy.agent_graph", |_: &str, _: Value, _: &CallCtx| {
            Ok(json!({
                "schema_version": 1,
                "project_root": "/from-daemon",
                "generated_ms": 99,
                "agents": [{ "id": "d-1", "label": "daemon-agent", "status": "running" }],
                "edges": []
            }))
        });
        let daemon = fake_daemon(router);
        let remote = fetch_agent_graph(&daemon.ctx, tmp.path().to_str()).expect("uds query");
        assert_eq!(remote.project_root, "/from-daemon");
        assert_eq!(remote.agents[0].id, "d-1");

        // Watch with --once completes cleanly.
        let m = parse(
            &DAG.spec,
            "dag",
            &[
                "--project".into(),
                tmp.path().to_string_lossy().into_owned(),
                "--watch".into(),
                "--once".into(),
                "--ascii".into(),
            ],
        )
        .unwrap();
        assert!(run_dag(&ctx_no_daemon, &m).is_ok());
    }
}
