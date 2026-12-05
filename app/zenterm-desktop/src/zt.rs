//! `zt` push requests → shell host requests.
//!
//! Both delivery paths end here with the same JSON: daemon events published by
//! `zenterm-sh` on `zt:<verb>` (subscribed on the broker as `zt:**`) and in-band
//! `OSC 16162;zt;{json}` surfaced by the term view's zt handler.

use crate::hub::Hub;
use gpui::{App, Window};
use serde_json::Value;
use zenterm_core::new_id;
use zenterm_view_api::host::HostRequest;
use zenterm_view_api::{BlockId, BlockSpec, HostError, Placement, Toast, ToastKind, view_kind};

/// Spec meta key holding an explicit argv for a new terminal (see `app::backend`).
pub const META_ARGV: &str = "argv";
/// Longest toast message accepted from a request.
const MAX_TOAST: usize = 280;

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
    Some([vec!["ssh".to_owned()], port, vec![dest]].concat())
}

/// Argv for `zt run`: explicit `argv`, or `shell_cmd` run by `/bin/sh -c`.
pub fn run_argv(req: &Value) -> Option<Vec<String>> {
    match req.get("shell_cmd").and_then(Value::as_str) {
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

fn term_spec(req: &Value, argv: Option<Vec<String>>) -> BlockSpec {
    let mut spec = BlockSpec::new(BlockId::new(new_id(BlockId::PREFIX)), view_kind::TERM);
    spec.cwd = text(req, "cwd", 4096);
    spec.meta.extend(argv.map(|a| (META_ARGV.into(), Value::from(a))));
    spec.meta.extend(text(req, "title", 80).map(|t| ("title".into(), Value::String(t))));
    spec
}

/// The host request a `zt` JSON request maps to (pure; `badge` / `meta.set` map to a
/// header change of their target, applied to the shell by [`route`]).
pub fn plan(req: &Value) -> Result<HostRequest, HostError> {
    let source = text(req, "block", 128).map(BlockId::new);
    let explicit = text(req, "target", 128).filter(|t| t != "self").map(BlockId::new);
    let target =
        || explicit.clone().or(source.clone()).ok_or_else(|| HostError::Other("no target block".into()));
    let open = |spec| Ok(HostRequest::OpenBlock { spec, placement: Placement::SplitRight });
    match req.get("verb").and_then(Value::as_str).unwrap_or_default() {
        verb @ ("view" | "edit") => {
            let path = text(req, "path", 4096).ok_or(HostError::Unsupported)?;
            let mut spec = BlockSpec::new(BlockId::new(new_id(BlockId::PREFIX)), view_kind::PREVIEW);
            spec.meta.insert(zenterm_files_view::META_FILE.into(), Value::String(path.clone()));
            spec.meta.insert("edit".into(), Value::Bool(verb == "edit"));
            spec.cwd = Some(path);
            open(spec)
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
        "term" => open(term_spec(req, None)),
        "run" => open(term_spec(req, Some(run_argv(req).ok_or(HostError::Unsupported)?))),
        "ssh" => {
            let argv = ssh_argv(req).ok_or_else(|| HostError::Refused("unsafe ssh target".into()))?;
            open(term_spec(req, Some(argv)))
        }
        _ => Err(HostError::Unsupported),
    }
}

/// Handle one `zt` request through the shell (in-band requests arrive while their
/// terminal is being updated, so shell-side state changes are deferred).
pub fn route(hub: &Hub, req: &Value, window: &mut Window, cx: &mut App) -> Result<(), HostError> {
    let mut plan = plan(req)?;
    match &mut plan {
        // A preview opened from a block shows that block's connection.
        HostRequest::OpenBlock { spec, .. } if spec.view == view_kind::PREVIEW => {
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
