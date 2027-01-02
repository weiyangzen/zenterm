//! `zt` requests → shell host requests and synchronous UDS execution.
//!
//! * In-band `OSC 16162;zt;{json}` and legacy `zt:**` broker events flow through [`route`]
//!   and [`plan`] (where `send` is ALWAYS refused — remote SSH output can never inject PTY
//!   input).
//! * Authenticated local UDS `zt.exec` RPC calls flow through [`exec_sync`], returning
//!   structured confirmation JSON (`block_id`, `block_ids`, `tab_id`, `layout`, `blocks`,
//!   `tabs`, `bytes`) directly on the calling socket.

use crate::hub::Hub;
use gpui::{App, Window};
use serde_json::{Value, json};
use std::path::Path;
use zenterm_core::new_id;
use zenterm_view_api::host::HostRequest;
use zenterm_view_api::{
    BlockCommand, BlockId, BlockSpec, EnvOverride, HostError, LayoutControl, LayoutZone, PaneOp, Placement,
    ResizeTarget, TabControl, TabId, Toast, ToastKind, WorkspaceControl, WorkspaceId, view_kind,
};

/// Spec meta key holding an explicit argv for a new terminal (see `app::backend`).
pub const META_ARGV: &str = "argv";
/// Longest toast message accepted from a request.
const MAX_TOAST: usize = 280;
/// Maximum payload accepted by `zt send` (`V141` §1.4).
const MAX_SEND_BYTES: usize = 256 * 1024;
/// Maximum specs in one atomic `zt grid` request (`MST-018`).
const MAX_GRID_CELLS: usize = 256;

/// Control-free, length-capped text field of `req`.
fn text(req: &Value, key: &str, max: usize) -> Option<String> {
    let s = req.get(key)?.as_str()?;
    let s: String = s.chars().filter(|c| !c.is_control()).take(max).collect();
    (!s.is_empty()).then_some(s)
}

/// A host name / user safe to put on an `ssh` command line (never an option).
fn ssh_word(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with('-')
        && s.chars().all(|c| c.is_ascii_alphanumeric() || "._-:[]%".contains(c))
}

/// Argv for `zt ssh` (system OpenSSH client), or `None` when the target is unsafe.
pub fn ssh_argv(req: &Value) -> Option<Vec<String>> {
    let host = req.get("host")?.as_str().filter(|h| ssh_word(h))?;
    let dest = match req.get("user").and_then(Value::as_str) {
        Some(u) => ssh_word(u).then(|| format!("{u}@{host}"))?,
        None => host.to_owned(),
    };
    let port = match req.get("port").and_then(Value::as_u64) {
        Some(p) => vec!["-p".to_owned(), u16::try_from(p).ok()?.to_string()],
        None => vec![],
    };
    let mut ids = Vec::new();
    if let Some(arr) = req.get("identity_files").and_then(Value::as_array) {
        for item in arr.iter().filter_map(Value::as_str) {
            if !item.is_empty() && !item.chars().any(|c| c.is_control()) {
                ids.push("-i".to_owned());
                ids.push(item.to_owned());
            }
        }
    }
    Some([vec!["ssh".to_owned()], port, ids, vec![dest]].concat())
}

/// Build a native `ConnectionRef::Ssh` or explicit `--system-ssh` [`BlockSpec`] (`R4`).
fn build_ssh_spec(req: &Value) -> Result<BlockSpec, HostError> {
    let use_system = req.get("system_ssh").and_then(Value::as_bool) == Some(true);
    let want_native = !use_system
        && (req.get("transport").and_then(Value::as_str) == Some("native")
            || req.get("native").and_then(Value::as_bool) == Some(true));
    if want_native {
        let host = req
            .get("host")
            .and_then(Value::as_str)
            .filter(|h| ssh_word(h))
            .ok_or_else(|| HostError::Refused("unsafe ssh target".into()))?;
        let user = match req.get("user").and_then(Value::as_str) {
            Some(u) if ssh_word(u) => Some(u.to_owned()),
            Some(_) => return Err(HostError::Refused("unsafe ssh target".into())),
            None => None,
        };
        let port = match req.get("port").and_then(Value::as_u64) {
            Some(p) => Some(
                u16::try_from(p)
                    .ok()
                    .filter(|p| *p > 0)
                    .ok_or_else(|| HostError::Refused("unsafe ssh port".into()))?,
            ),
            None => None,
        };
        let mut s = term_spec(req, None)?;
        s.connection = zenterm_view_api::ConnectionRef::Ssh { user, host: host.to_owned(), port };
        if let Some(ids) = req.get("identity_files").filter(|v| v.is_array()) {
            s.meta.insert("ssh:identity_files".into(), ids.clone());
        }
        Ok(s)
    } else {
        let argv = ssh_argv(req).ok_or_else(|| HostError::Refused("unsafe ssh target".into()))?;
        term_spec(req, Some(argv))
    }
}

/// Execute `zt tunnel start|stop <id-or-label>` against [`crate::conn_mgr::ConnManager`] (`R4`).
pub fn exec_tunnel_sync(conn_mgr: &crate::conn_mgr::ConnManager, req: &Value) -> Result<Value, HostError> {
    let action = text(req, "action", 16)
        .ok_or_else(|| HostError::Refused("tunnel requires action (start|stop)".into()))?;
    let target = text(req, "tunnel", 256)
        .ok_or_else(|| HostError::Refused("tunnel requires target id or label".into()))?;
    conn_mgr.control_tunnel_by_ref(&action, &target).map_err(HostError::Other)
}

/// Argv for `zt run`: explicit `argv`, or `shell_cmd` run via the platform command shell.
pub fn run_argv(req: &Value) -> Option<Vec<String>> {
    match req.get("shell_cmd").and_then(Value::as_str) {
        Some(cmd) if cfg!(windows) => Some(vec!["cmd.exe".into(), "/C".into(), cmd.to_owned()]),
        Some(cmd) => Some(vec!["/bin/sh".into(), "-c".into(), cmd.to_owned()]),
        None => strings(req.get("argv")?),
    }
}

/// A non-empty JSON array of strings.
pub fn strings(v: &Value) -> Option<Vec<String>> {
    v.as_array()?
        .iter()
        .map(|a| a.as_str().map(str::to_owned))
        .collect::<Option<Vec<_>>>()
        .filter(|a| !a.is_empty())
}

/// Parses an optional `"placement"` field (defaulting to [`Placement::SplitRight`]).
pub fn parse_placement(req: &Value) -> Result<Placement, HostError> {
    let Some(raw) = req.get("placement") else {
        return Ok(Placement::SplitRight);
    };
    let Some(s) = raw.as_str() else {
        return Err(HostError::Refused("invalid placement".into()));
    };
    match s {
        "right" | "split-right" | "split_right" => Ok(Placement::SplitRight),
        "down" | "split-down" | "split_down" => Ok(Placement::SplitDown),
        "root-right" | "root_right" | "split-root-right" | "split_root_right" => {
            Ok(Placement::SplitRootRight)
        }
        "root-down" | "root_down" | "split-root-down" | "split_root_down" => Ok(Placement::SplitRootDown),
        "new-tab" | "new_tab" | "tab" => Ok(Placement::NewTab),
        "replace" | "replace-focused" | "replace_focused" => Ok(Placement::ReplaceFocused),
        other => Err(HostError::Refused(format!("unknown placement: {other}"))),
    }
}

fn parse_zone(raw: &str) -> Result<LayoutZone, HostError> {
    match raw {
        "left" => Ok(LayoutZone::Left),
        "right" => Ok(LayoutZone::Right),
        "top" => Ok(LayoutZone::Top),
        "bottom" => Ok(LayoutZone::Bottom),
        "center" => Ok(LayoutZone::Center),
        other => Err(HostError::Refused(format!("unknown layout zone: {other}"))),
    }
}

fn extract_env(req: &Value) -> Result<Vec<EnvOverride>, HostError> {
    let Some(obj) = req.get("env").and_then(Value::as_object) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::with_capacity(obj.len());
    for (k, v) in obj {
        if k.is_empty()
            || k.starts_with("ZENTERM_")
            || k.as_bytes()[0].is_ascii_digit()
            || !k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            return Err(HostError::Refused(format!("invalid or reserved env var {k:?}")));
        }
        let val =
            v.as_str().ok_or_else(|| HostError::Refused(format!("env var {k:?} value must be string")))?;
        out.push(EnvOverride::Set(k.clone(), val.to_owned()));
    }
    Ok(out)
}

fn term_spec(req: &Value, argv: Option<Vec<String>>) -> Result<BlockSpec, HostError> {
    let mut spec = BlockSpec::new(BlockId::new(new_id(BlockId::PREFIX)), view_kind::TERM);
    spec.cwd = text(req, "cwd", 4096);
    spec.meta.extend(argv.map(|a| (META_ARGV.into(), Value::from(a))));
    spec.meta.extend(text(req, "title", 80).map(|t| ("title".into(), Value::String(t))));
    if req.get("close_on_exit").and_then(Value::as_bool) == Some(true) {
        spec.meta.insert("close_on_exit".into(), Value::Bool(true));
    }
    let env = extract_env(req)?;
    if !env.is_empty() {
        spec.env = env;
    }
    Ok(spec)
}

fn parse_grid_specs(req: &Value) -> Result<Vec<BlockSpec>, HostError> {
    let arr = req
        .get("specs")
        .and_then(Value::as_array)
        .ok_or_else(|| HostError::Refused("grid requires a specs array".into()))?;
    if arr.is_empty() || arr.len() > MAX_GRID_CELLS {
        return Err(HostError::Refused(format!("grid specs count must be 1..={MAX_GRID_CELLS}")));
    }
    let mut specs = Vec::with_capacity(arr.len());
    for item in arr {
        let argv = if item.get("shell_cmd").is_some() || item.get("argv").is_some() {
            Some(
                run_argv(item)
                    .ok_or_else(|| HostError::Refused("grid spec has malformed argv/shell_cmd".into()))?,
            )
        } else {
            None
        };
        specs.push(term_spec(item, argv)?);
    }
    Ok(specs)
}

fn parse_layout_op(req: &Value) -> Result<LayoutControl, HostError> {
    match req.get("action").and_then(Value::as_str).unwrap_or_default() {
        "resize" => {
            let ratio = req
                .get("ratio")
                .and_then(Value::as_f64)
                .map(|r| r as f32)
                .filter(|r| r.is_finite() && *r > 0.0 && *r < 1.0)
                .ok_or_else(|| HostError::Refused("layout resize requires ratio in (0, 1)".into()))?;
            let target = if let Some(node_id) = req.get("node_id").and_then(Value::as_u64) {
                ResizeTarget::Node(node_id)
            } else if let Some(block) = text(req, "target_block", 128) {
                ResizeTarget::Block(BlockId::new(block))
            } else {
                return Err(HostError::Refused("layout resize requires node_id or target_block".into()));
            };
            Ok(LayoutControl::Resize { target, ratio })
        }
        "balance" => {
            let node = req.get("node_id").and_then(Value::as_u64);
            Ok(LayoutControl::Balance { node })
        }
        "optimize" => {
            let min_cols =
                req.get("min_cols").and_then(Value::as_u64).and_then(|v| u16::try_from(v).ok()).unwrap_or(40);
            let min_rows =
                req.get("min_rows").and_then(Value::as_u64).and_then(|v| u16::try_from(v).ok()).unwrap_or(12);
            let target_aspect = req
                .get("target_aspect")
                .and_then(Value::as_f64)
                .map(|v| v as f32)
                .filter(|v| v.is_finite() && *v > 0.0)
                .unwrap_or(1.6);
            let rows = req.get("rows").and_then(Value::as_u64).and_then(|v| u8::try_from(v).ok());
            let cols = req.get("cols").and_then(Value::as_u64).and_then(|v| u8::try_from(v).ok());
            Ok(LayoutControl::Optimize { min_cols, min_rows, target_aspect, rows, cols })
        }
        other => Err(HostError::Refused(format!("unsupported layout action: {other}"))),
    }
}

fn parse_tab_op(req: &Value) -> Result<TabControl, HostError> {
    match req.get("action").and_then(Value::as_str).unwrap_or_default() {
        "new" => Ok(TabControl::New { title: text(req, "title", 128), cwd: text(req, "cwd", 4096) }),
        "switch" => {
            let target = text(req, "target", 128)
                .ok_or_else(|| HostError::Refused("tab switch requires target".into()))?;
            Ok(TabControl::Focus { tab_id: TabId::new(target) })
        }
        "pin" => {
            let target = text(req, "target", 128)
                .or_else(|| text(req, "tab", 128))
                .ok_or_else(|| HostError::Refused("tab pin requires target".into()))?;
            Ok(TabControl::Pin { tab_id: TabId::new(target), pinned: true })
        }
        "unpin" => {
            let target = text(req, "target", 128)
                .or_else(|| text(req, "tab", 128))
                .ok_or_else(|| HostError::Refused("tab unpin requires target".into()))?;
            Ok(TabControl::Pin { tab_id: TabId::new(target), pinned: false })
        }
        "back" => {
            let target = text(req, "target", 128)
                .or_else(|| text(req, "tab", 128))
                .ok_or_else(|| HostError::Refused("tab back requires target".into()))?;
            Ok(TabControl::SendToBack { tab_id: TabId::new(target) })
        }
        "close" => {
            let tab =
                text(req, "tab", 128).ok_or_else(|| HostError::Refused("tab close requires tab".into()))?;
            Ok(TabControl::Close { tab_id: TabId::new(tab) })
        }
        other => Err(HostError::Refused(format!("unsupported tab action: {other}"))),
    }
}

fn open_request(req: &Value, spec: BlockSpec) -> Result<HostRequest, HostError> {
    let placement = parse_placement(req)?;
    let target_block = text(req, "target_block", 128).map(BlockId::new);
    let tab_id = text(req, "tab", 128).map(TabId::new);
    let tab_title = text(req, "tab_title", 128);
    if target_block.is_some() || tab_id.is_some() || tab_title.is_some() {
        Ok(HostRequest::OpenBlockTargeted { spec, placement, target_block, tab_id, tab_title })
    } else {
        Ok(HostRequest::OpenBlock { spec, placement })
    }
}

/// The host request a `zt` JSON request maps to (pure; `badge` / `meta.set` map to a
/// header change of their target, applied to the shell by [`route`]).
///
/// SECURITY (`V141` §1.3): `"send"` is ALWAYS refused here so neither in-band OSC 16162
/// nor legacy pubsub events can ever inject input into a terminal PTY.
pub fn plan(req: &Value) -> Result<HostRequest, HostError> {
    let source = text(req, "block", 128).map(BlockId::new);
    let explicit = text(req, "target", 128).filter(|t| t != "self").map(BlockId::new);
    let target =
        || explicit.clone().or(source.clone()).ok_or_else(|| HostError::Other("no target block".into()));
    match req.get("verb").and_then(Value::as_str).unwrap_or_default() {
        "send" => Err(HostError::Refused("zt send is only permitted over authenticated local UDS".into())),
        "call" | "pane" | "workspace" => Err(HostError::Refused(
            "zt call/pane/workspace are only permitted over authenticated local UDS".into(),
        )),
        verb @ ("view" | "edit") => {
            let path = text(req, "path", 4096).ok_or(HostError::Unsupported)?;
            let kind = if verb == "view" && Path::new(&path).is_dir() {
                view_kind::FILES
            } else {
                view_kind::PREVIEW
            };
            let mut spec = BlockSpec::new(BlockId::new(new_id(BlockId::PREFIX)), kind);
            if kind == view_kind::PREVIEW {
                spec.meta.insert(zenterm_files_view::META_FILE.into(), Value::String(path.clone()));
                spec.meta.insert("edit".into(), Value::Bool(verb == "edit"));
            }
            spec.cwd = Some(path);
            open_request(req, spec)
        }
        "notify" => {
            let parts = [text(req, "title", 80), text(req, "body", MAX_TOAST)];
            let message = parts.into_iter().flatten().collect::<Vec<_>>().join(" — ");
            if message.is_empty() {
                return Err(HostError::Other("empty notification".into()));
            }
            Ok(HostRequest::Notify(Toast { kind: ToastKind::Info, message }))
        }
        "badge" | "meta.set" => Ok(HostRequest::HeaderChanged { block_id: target()? }),
        "focus" => Ok(HostRequest::FocusBlock { block_id: target()? }),
        "term" => open_request(req, term_spec(req, None)?),
        "run" => open_request(req, term_spec(req, Some(run_argv(req).ok_or(HostError::Unsupported)?))?),
        "ssh" => open_request(req, build_ssh_spec(req)?),
        "hosts.connect" => {
            let target = text(req, "host", 256)
                .ok_or_else(|| HostError::Refused("hosts.connect requires host".into()))?;
            let placement = parse_placement(req)?;
            if uuid::Uuid::parse_str(&target).is_ok() {
                Ok(HostRequest::ConnectHost { host_id: target, placement })
            } else {
                Ok(HostRequest::QuickConnect { uri: target, placement })
            }
        }
        "template" => {
            let name =
                text(req, "name", 128).ok_or_else(|| HostError::Refused("template requires name".into()))?;
            match req.get("action").and_then(Value::as_str).unwrap_or_default() {
                "save" => Ok(HostRequest::SaveWorkspaceTemplate { name }),
                "run" => Ok(HostRequest::OpenWorkspaceTemplate { template_id: name }),
                other => Err(HostError::Refused(format!("unsupported template action: {other}"))),
            }
        }
        "broadcast" => {
            let enabled = req.get("enabled").and_then(Value::as_bool).unwrap_or(false);
            if !enabled {
                return Ok(HostRequest::SetBroadcastActiveTab { enabled: false });
            }
            let blocks: Vec<BlockId> = req
                .get("blocks")
                .and_then(Value::as_array)
                .map(|arr| arr.iter().filter_map(Value::as_str).map(BlockId::new).collect())
                .unwrap_or_default();
            if blocks.is_empty() {
                Ok(HostRequest::SetBroadcastActiveTab { enabled: true })
            } else {
                Ok(HostRequest::SetBroadcast { tab_id: None, blocks })
            }
        }
        "close" => {
            let id = req
                .get("blocks")
                .and_then(Value::as_array)
                .and_then(|a| a.first())
                .and_then(Value::as_str)
                .map(BlockId::new)
                .or(explicit)
                .or(source)
                .ok_or_else(|| HostError::Refused("close requires a block id".into()))?;
            Ok(HostRequest::CloseBlock { block_id: id })
        }
        "move" => {
            let block = source.ok_or_else(|| HostError::Refused("move requires block".into()))?;
            let target = explicit.ok_or_else(|| HostError::Refused("move requires target".into()))?;
            let zone = parse_zone(
                req.get("zone")
                    .and_then(Value::as_str)
                    .ok_or_else(|| HostError::Refused("move requires zone".into()))?,
            )?;
            Ok(HostRequest::LayoutOp { tab_id: None, op: LayoutControl::Move { block, target, zone } })
        }
        "layout" => Ok(HostRequest::LayoutOp {
            tab_id: text(req, "tab", 128).map(TabId::new),
            op: parse_layout_op(req)?,
        }),
        "grid" => {
            let rows = req
                .get("rows")
                .and_then(Value::as_u64)
                .and_then(|v| u8::try_from(v).ok())
                .ok_or_else(|| HostError::Refused("grid requires rows".into()))?;
            let cols = req
                .get("cols")
                .and_then(Value::as_u64)
                .and_then(|v| u8::try_from(v).ok())
                .ok_or_else(|| HostError::Refused("grid requires cols".into()))?;
            Ok(HostRequest::OpenGrid {
                rows,
                cols,
                specs: parse_grid_specs(req)?,
                new_tab: req.get("new_tab").and_then(Value::as_bool).unwrap_or(false),
                tab_title: text(req, "tab_title", 128),
            })
        }
        "tab" => Ok(HostRequest::TabOp { op: parse_tab_op(req)? }),
        _ => Err(HostError::Unsupported),
    }
}

/// Handle one asynchronous `zt` request (in-band OSC or legacy broker `zt:**`).
/// Never allows `"send"`.
pub fn route(hub: &Hub, req: &Value, window: &mut Window, cx: &mut App) -> Result<(), HostError> {
    let mut plan = plan(req)?;
    match &mut plan {
        // A preview opened from a block shows that block's connection.
        HostRequest::OpenBlock { spec, .. } | HostRequest::OpenBlockTargeted { spec, .. }
            if spec.view == view_kind::PREVIEW =>
        {
            let source = text(req, "block", 128).and_then(|b| hub.spec(&BlockId::new(b), cx));
            spec.connection = source.map(|s| s.connection).unwrap_or_default();
        }
        HostRequest::HeaderChanged { block_id } => {
            let block = block_id.clone();
            let shell =
                hub.shell().filter(|_| hub.contains(&block)).ok_or(HostError::NoSuchBlock(block.clone()))?;
            let badge = (req.get("verb").and_then(Value::as_str) == Some("badge")).then(|| {
                text(req, "icon", 24).filter(|_| req.get("clear").and_then(Value::as_bool) != Some(true))
            });
            let meta = req.get("meta").and_then(Value::as_object).cloned().unwrap_or_default();
            window.defer(cx, move |_, cx| {
                let _ = shell.update(cx, |s, cx| match badge {
                    Some(badge) => drop(s.set_badge(&block, badge, cx)),
                    None => drop(s.merge_block_meta(&block, &meta)),
                });
            });
            return Ok(());
        }
        _ => {}
    }
    hub.request(plan, window, cx)
}

/// Execute one authenticated local UDS `zt.exec` request synchronously against the live shell,
/// returning structured JSON (`block_id`, `block_ids`, `tab_id`, `layout`, `blocks`, `tabs`,
/// `bytes`).
pub fn exec_sync(
    hub: &Hub, req: &Value, config_dir: &Path, window: &mut Window, cx: &mut App,
) -> Result<Value, HostError> {
    let shell_entity = hub
        .shell()
        .and_then(|w| w.upgrade())
        .ok_or_else(|| HostError::Other("shell window is not ready".into()))?;
    let verb = req.get("verb").and_then(Value::as_str).unwrap_or_default();

    match verb {
        "blocks" => {
            let ws = req.get("workspace").and_then(Value::as_str);
            let tab = req.get("tab").and_then(Value::as_str);
            let view = req.get("view").and_then(Value::as_str);
            let blocks = shell_entity.read_with(cx, |s, cx| s.query_blocks(ws, tab, view, window, cx));
            Ok(json!({ "ok": true, "blocks": blocks }))
        }
        "layout" => {
            let action = req.get("action").and_then(Value::as_str).unwrap_or_default();
            let tab_id = text(req, "tab", 128).map(TabId::new);
            if action == "tree" {
                return shell_entity.read_with(cx, |s, cx| s.query_layout_tree(tab_id.as_ref(), window, cx));
            }
            if action == "mode" {
                let mode_val = req
                    .get("mode_op")
                    .cloned()
                    .ok_or_else(|| HostError::Refused("layout mode requires mode_op".into()))?;
                let op: zenterm_view_api::PageModeOp = serde_json::from_value(mode_val)
                    .map_err(|e| HostError::Refused(format!("invalid mode_op: {e}")))?;
                return shell_entity.update(cx, |s, cx| {
                    s.apply_mode_op_for_tab(tab_id.as_ref(), op, window, cx)
                        .map_err(|e| HostError::Refused(format!("{e:#}")))?;
                    let syn = tab_id
                        .as_ref()
                        .and_then(|t| s.core().panes(t))
                        .map(|p| p.synergy.clone())
                        .unwrap_or_else(|| s.core().active_synergy());
                    Ok(json!({
                        "ok": true,
                        "mode": syn.mode.as_str(),
                        "preset": syn.preset_kind.as_str(),
                    }))
                });
            }
            let op = parse_layout_op(req)?;
            shell_entity.update(cx, |s, cx| s.exec_layout_op(tab_id, op, window, cx))
        }
        "move" => {
            let block = text(req, "block", 128)
                .map(BlockId::new)
                .ok_or_else(|| HostError::Refused("move requires block".into()))?;
            let target = text(req, "target", 128)
                .map(BlockId::new)
                .ok_or_else(|| HostError::Refused("move requires target".into()))?;
            let zone = parse_zone(
                req.get("zone")
                    .and_then(Value::as_str)
                    .ok_or_else(|| HostError::Refused("move requires zone".into()))?,
            )?;
            shell_entity.update(cx, |s, cx| {
                s.exec_layout_op(None, LayoutControl::Move { block, target, zone }, window, cx)
            })
        }
        "grid" => {
            let rows = req.get("rows").and_then(Value::as_u64).and_then(|v| u8::try_from(v).ok());
            let cols = req.get("cols").and_then(Value::as_u64).and_then(|v| u8::try_from(v).ok());
            let specs = parse_grid_specs(req)?;
            let new_tab = req.get("new_tab").and_then(Value::as_bool).unwrap_or(false);
            let tab_title = text(req, "tab_title", 128);
            shell_entity
                .update(cx, |s, cx| s.exec_open_grid(rows, cols, specs, new_tab, tab_title, window, cx))
        }
        "tab" => {
            if req.get("action").and_then(Value::as_str) == Some("list") {
                let tabs = shell_entity.read_with(cx, |s, _| s.query_tabs());
                return Ok(json!({ "ok": true, "tabs": tabs }));
            }
            let op = parse_tab_op(req)?;
            shell_entity.update(cx, |s, cx| s.exec_tab_op(op, window, cx))
        }
        "call" => {
            let grid_num = req
                .get("grid_num")
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok())
                .filter(|&n| n > 0)
                .ok_or_else(|| HostError::Refused("call requires positive grid_num".into()))?;
            shell_entity.update(cx, |s, cx| s.exec_call_grid(grid_num, window, cx))
        }
        "pane" => {
            let action = req.get("action").and_then(Value::as_str).unwrap_or_default();
            if action == "btw" {
                let parent_conv_id = text(req, "parent", 128)
                    .ok_or_else(|| HostError::Refused("pane btw requires parent".into()))?;
                let btw_conv_id = text(req, "conv", 128)
                    .ok_or_else(|| HostError::Refused("pane btw requires conv".into()))?;
                let title = text(req, "title", 80).unwrap_or_default();
                let cwd = text(req, "cwd", 4096);
                let source_block = text(req, "block", 128).map(BlockId::new);
                let app_data_dir = text(req, "app_data_dir", 64);
                let agy_bin = text(req, "agy_bin", 512).unwrap_or_else(|| {
                    if std::path::Path::new("/Applications/Gemini.app/Contents/Helpers/agy").exists() {
                        "/Applications/Gemini.app/Contents/Helpers/agy".to_owned()
                    } else {
                        "agy".to_owned()
                    }
                });
                let argv = if let Some(explicit_argv) = req.get("argv").and_then(strings) {
                    crate::app::ensure_agy_skip_permissions(explicit_argv, true)
                } else {
                    let pane_title = if title.is_empty() {
                        format!("btw · {}", &btw_conv_id[..btw_conv_id.len().min(8)])
                    } else {
                        title.clone()
                    };
                    let script = match app_data_dir.as_deref() {
                        Some(dir) if !dir.is_empty() && dir != "antigravity-cli" => {
                            format!(
                                "printf \"\\033]2;%s\\007\" \"$1\"; exec \"$2\" --dangerously-skip-permissions --app_data_dir={dir} --no-server --resume \"$3\""
                            )
                        }
                        _ => "printf \"\\033]2;%s\\007\" \"$1\"; exec \"$2\" --dangerously-skip-permissions --resume \"$3\"".to_owned(),
                    };
                    vec![
                        "/bin/sh".to_owned(),
                        "-c".to_owned(),
                        script,
                        "agy-pane".to_owned(),
                        pane_title,
                        agy_bin,
                        btw_conv_id.clone(),
                    ]
                };
                return shell_entity.update(cx, |s, cx| {
                    s.exec_pane_op(
                        PaneOp::OpenBtw {
                            parent_conv_id,
                            btw_conv_id,
                            title,
                            argv,
                            cwd,
                            source_block,
                        },
                        window,
                        cx,
                    )
                });
            }
            let explicit_target = text(req, "target", 128).map(BlockId::new);
            let grid_num = req
                .get("grid_num")
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok())
                .filter(|&n| n > 0);
            shell_entity.update(cx, |s, cx| {
                let block_id = if let Some(b) = explicit_target {
                    b
                } else if let Some(n) = grid_num {
                    s.core()
                        .model()
                        .store()
                        .list_all_blocks()
                        .map_err(|e| HostError::Other(e.to_string()))?
                        .into_iter()
                        .find(|b| b.grid_num() == Some(n))
                        .map(|b| b.id)
                        .ok_or_else(|| HostError::Other(format!("grid #{n} not found")))?
                } else {
                    s.core()
                        .focused()
                        .ok_or_else(|| HostError::Other("no focused pane".into()))?
                };
                let op = match action {
                    "pin" => PaneOp::SetPinned { block_id, pinned: true },
                    "unpin" => PaneOp::SetPinned { block_id, pinned: false },
                    "minimize" => PaneOp::Minimize { block_id },
                    "restore" => PaneOp::Restore { block_id },
                    "archive" => PaneOp::Archive { block_id },
                    other => return Err(HostError::Refused(format!("unsupported pane action: {other}"))),
                };
                s.exec_pane_op(op, window, cx)
            })
        }
        "workspace" => {
            let action = req.get("action").and_then(Value::as_str).unwrap_or_default();
            if action == "list" {
                let workspaces = shell_entity.read_with(cx, |s, _| {
                    let active = s.core().model().active_id().cloned();
                    s.core()
                        .model()
                        .workspaces()
                        .into_iter()
                        .map(|w| {
                            let tabs = s.core().model().tabs(&w.id).len();
                            json!({
                                "id": w.id.as_str(),
                                "name": w.display_name(),
                                "pinned": w.is_pinned(),
                                "active": active.as_ref() == Some(&w.id),
                                "tabs": tabs,
                            })
                        })
                        .collect::<Vec<_>>()
                });
                return Ok(json!({ "ok": true, "workspaces": workspaces }));
            }
            let target = text(req, "workspace", 128)
                .ok_or_else(|| HostError::Refused("workspace action requires target".into()))?;
            let op = match action {
                "pin" => WorkspaceControl::Pin {
                    workspace_id: WorkspaceId::new(target),
                    pinned: true,
                },
                "unpin" => WorkspaceControl::Pin {
                    workspace_id: WorkspaceId::new(target),
                    pinned: false,
                },
                "back" => WorkspaceControl::SendToBack {
                    workspace_id: WorkspaceId::new(target),
                },
                other => return Err(HostError::Refused(format!("unsupported workspace action: {other}"))),
            };
            shell_entity.update(cx, |s, cx| s.exec_workspace_op(op, window, cx))
        }
        "close" => {
            let ids: Vec<BlockId> = if let Some(arr) = req.get("blocks").and_then(Value::as_array) {
                arr.iter().filter_map(Value::as_str).map(BlockId::new).collect()
            } else if let Some(b) = text(req, "block", 128) {
                vec![BlockId::new(b)]
            } else {
                Vec::new()
            };
            if ids.is_empty() {
                return Err(HostError::Refused("close requires at least one block id".into()));
            }
            let mut results = Vec::with_capacity(ids.len());
            for id in ids {
                let r = shell_entity.update(cx, |s, cx| s.exec_close_block(&id, window, cx))?;
                results.push(r);
            }
            Ok(json!({ "ok": true, "closed": results }))
        }
        "view" | "edit" | "term" | "run" | "ssh" => {
            let mut spec = match verb {
                "view" | "edit" => {
                    let path = text(req, "path", 4096).ok_or(HostError::Unsupported)?;
                    let mut s = BlockSpec::new(BlockId::new(new_id(BlockId::PREFIX)), view_kind::PREVIEW);
                    s.meta.insert(zenterm_files_view::META_FILE.into(), Value::String(path.clone()));
                    s.meta.insert("edit".into(), Value::Bool(verb == "edit"));
                    s.cwd = Some(path);
                    let source = text(req, "block", 128).and_then(|b| hub.spec(&BlockId::new(b), cx));
                    s.connection = source.map(|src| src.connection).unwrap_or_default();
                    s
                }
                "term" => term_spec(req, None)?,
                "run" => term_spec(req, Some(run_argv(req).ok_or(HostError::Unsupported)?))?,
                "ssh" => build_ssh_spec(req)?,
                _ => unreachable!(),
            };
            if req.get("magnify").and_then(Value::as_bool) == Some(true) {
                spec.meta.insert("magnify".into(), Value::Bool(true));
            }
            let placement = parse_placement(req)?;
            let target_block = text(req, "target_block", 128).map(BlockId::new);
            let tab_id = text(req, "tab", 128).map(TabId::new);
            let tab_title = text(req, "tab_title", 128);
            let (block_id, opened_tab) = shell_entity.update(cx, |s, cx| {
                s.exec_open_block(spec, placement, target_block, tab_id, tab_title, window, cx)
            })?;
            Ok(json!({
                "ok": true,
                "block_id": block_id.as_str(),
                "tab_id": opened_tab.as_str(),
            }))
        }
        "send" => {
            // Defense-in-depth fail-closed check (zenterm-srv already checked before reaching here).
            if !zenterm_config::read_pty_inject(config_dir) {
                return Err(HostError::Refused(
                    "PTY input injection is disabled; enable it in Settings -> Security".into(),
                ));
            }
            let block_id = text(req, "block", 128)
                .map(BlockId::new)
                .ok_or_else(|| HostError::Refused("send requires an explicit block id".into()))?;
            let payload = req.get("text").and_then(Value::as_str).unwrap_or("").to_owned();
            let enter = req.get("enter").and_then(Value::as_bool).unwrap_or(false);
            if payload.is_empty() && !enter {
                return Err(HostError::Refused("send requires non-empty text or enter=true".into()));
            }
            if payload.len() > MAX_SEND_BYTES {
                return Err(HostError::Refused(format!("send payload exceeds {MAX_SEND_BYTES} bytes")));
            }
            if payload.as_bytes().contains(&0) {
                return Err(HostError::Refused("send payload contains NUL bytes".into()));
            }
            let bytes = payload.len();
            hub.request(
                HostRequest::SendToBlock {
                    block_id: block_id.clone(),
                    cmd: BlockCommand::InjectInput { text: payload, enter },
                },
                window,
                cx,
            )?;
            // Audit metadata only — never log payload contents (`V141` §1.4).
            tracing::info!(block = %block_id, bytes, enter, "zt.send injected PTY input");
            Ok(json!({
                "ok": true,
                "block_id": block_id.as_str(),
                "bytes": bytes,
                "enter": enter,
            }))
        }
        _ => {
            route(hub, req, window, cx)?;
            Ok(json!({ "ok": true }))
        }
    }
}
