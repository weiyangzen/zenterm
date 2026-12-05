//! `zt` push requests → shell host requests.
//!
//! Both delivery paths end here with the same JSON: daemon events published by
//! `zenterm-sh` on `zt:<verb>` (subscribed on the broker as `zt:**`) and in-band
//! `OSC 16162;zt;{json}` surfaced by the term view's zt handler.

use crate::hub::Hub;
use gpui::{App, Window};
use serde_json::{Map, Value};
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
    let host = req.get("host")?.as_str()?;
    if !ssh_word(host) {
        return None;
    }
    let mut argv = vec!["ssh".to_owned()];
    if let Some(p) = req.get("port").and_then(Value::as_u64) {
        argv.extend(["-p".to_owned(), u16::try_from(p).ok()?.to_string()]);
    }
    match req.get("user").and_then(Value::as_str) {
        Some(u) if ssh_word(u) => argv.push(format!("{u}@{host}")),
        Some(_) => return None,
        None => argv.push(host.to_owned()),
    }
    Some(argv)
}

/// Argv for `zt run`: explicit `argv`, or `shell_cmd` run by `/bin/sh -c`.
pub fn run_argv(req: &Value) -> Option<Vec<String>> {
    if let Some(cmd) = req.get("shell_cmd").and_then(Value::as_str) {
        return Some(vec!["/bin/sh".into(), "-c".into(), cmd.to_owned()]);
    }
    let argv: Vec<String> = req
        .get("argv")?
        .as_array()?
        .iter()
        .map(|v| v.as_str().map(str::to_owned))
        .collect::<Option<_>>()?;
    (!argv.is_empty()).then_some(argv)
}

fn term_spec(req: &Value, argv: Option<Vec<String>>) -> BlockSpec {
    let mut spec = BlockSpec::new(BlockId::new(new_id(BlockId::PREFIX)), view_kind::TERM);
    spec.cwd = text(req, "cwd", 4096);
    if let Some(argv) = argv {
        spec.meta.insert(META_ARGV.into(), Value::from(argv));
    }
    if let Some(t) = text(req, "title", 80) {
        spec.meta.insert("title".into(), Value::String(t));
    }
    spec
}

/// The host request a `zt` JSON request maps to (pure; badge / meta state is applied by
/// [`route`]).
pub fn plan(hub: &Hub, req: &Value) -> Result<HostRequest, HostError> {
    let source = text(req, "block", 128).map(BlockId::new);
    let target = || {
        text(req, "target", 128)
            .filter(|t| t != "self")
            .map(BlockId::new)
            .or_else(|| source.clone())
            .ok_or_else(|| HostError::Other("no target block".into()))
    };
    let open = |spec| {
        Ok(HostRequest::OpenBlock {
            spec,
            placement: Placement::SplitRight,
        })
    };
    match req.get("verb").and_then(Value::as_str).unwrap_or_default() {
        verb @ ("view" | "edit") => {
            let path = text(req, "path", 4096).ok_or(HostError::Unsupported)?;
            let mut spec = BlockSpec::new(BlockId::new(new_id(BlockId::PREFIX)), view_kind::PREVIEW);
            if let Some(src) = source.as_ref().and_then(|b| hub.spec(b)) {
                spec.connection = src.connection;
            }
            spec.meta
                .insert(zenterm_files_view::META_FILE.into(), Value::String(path.clone()));
            spec.meta.insert("edit".into(), Value::Bool(verb == "edit"));
            spec.cwd = Some(path);
            open(spec)
        }
        "notify" => {
            let body = text(req, "body", MAX_TOAST).unwrap_or_default();
            let message = match text(req, "title", 80) {
                Some(t) if !body.is_empty() => format!("{t} — {body}"),
                Some(t) => t,
                None => body,
            };
            if message.is_empty() {
                return Err(HostError::Other("empty notification".into()));
            }
            Ok(HostRequest::Notify(Toast {
                kind: ToastKind::Info,
                message,
            }))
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

/// Handle one `zt` request through the shell host.
pub fn route(hub: &Hub, req: &Value, window: &mut Window, cx: &mut App) -> Result<(), HostError> {
    let plan = plan(hub, req)?;
    if let HostRequest::HeaderChanged { block_id } = &plan {
        if !hub.contains(block_id) {
            return Err(HostError::NoSuchBlock(block_id.clone()));
        }
        match req.get("verb").and_then(Value::as_str) {
            Some("badge") => {
                let clear = req.get("clear").and_then(Value::as_bool) == Some(true);
                hub.set_badge(block_id, if clear { None } else { text(req, "icon", 24) });
            }
            _ => {
                let empty = Map::new();
                let meta = req.get("meta").and_then(Value::as_object).unwrap_or(&empty);
                hub.merge_meta(block_id, meta);
            }
        }
    }
    hub.request(plan, window, cx)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn view_opens_a_preview_of_the_path() {
        let hub = Hub::default();
        let r = plan(&hub, &json!({"verb": "view", "path": "/tmp/a.md", "block": "blk-1"}));
        let Ok(HostRequest::OpenBlock { spec, placement }) = r else {
            panic!("expected OpenBlock, got {r:?}");
        };
        assert_eq!(spec.view, view_kind::PREVIEW);
        assert_eq!(spec.meta["file"], json!("/tmp/a.md"));
        assert_eq!(placement, Placement::SplitRight);
    }

    #[test]
    fn notify_becomes_a_clean_toast() {
        let hub = Hub::default();
        let r = plan(&hub, &json!({"verb": "notify", "title": "build", "body": "ok\u{1b}[2J"}));
        assert_eq!(
            r,
            Ok(HostRequest::Notify(Toast {
                kind: ToastKind::Info,
                message: "build — ok[2J".into()
            }))
        );
        assert!(plan(&hub, &json!({"verb": "notify"})).is_err());
    }

    #[test]
    fn focus_badge_and_meta_target_blocks() {
        let hub = Hub::default();
        let focus = plan(&hub, &json!({"verb": "focus", "target": "blk-9", "block": "blk-1"}));
        assert_eq!(
            focus,
            Ok(HostRequest::FocusBlock {
                block_id: BlockId::new("blk-9")
            })
        );
        let badge = plan(&hub, &json!({"verb": "badge", "icon": "claude", "block": "blk-1"}));
        assert_eq!(
            badge,
            Ok(HostRequest::HeaderChanged {
                block_id: BlockId::new("blk-1")
            })
        );
        assert!(plan(&hub, &json!({"verb": "focus"})).is_err());
    }

    #[test]
    fn term_run_ssh_open_terminals() {
        let hub = Hub::default();
        let Ok(HostRequest::OpenBlock { spec, .. }) =
            plan(&hub, &json!({"verb": "run", "argv": ["cargo", "test"], "cwd": "/tmp"}))
        else {
            panic!("run must open a terminal");
        };
        assert_eq!(spec.view, view_kind::TERM);
        assert_eq!(spec.meta[META_ARGV], json!(["cargo", "test"]));
        assert_eq!(spec.cwd.as_deref(), Some("/tmp"));
        let Ok(HostRequest::OpenBlock { spec, .. }) =
            plan(&hub, &json!({"verb": "ssh", "host": "prod-1", "user": "deploy", "port": 2222}))
        else {
            panic!("ssh must open a terminal");
        };
        assert_eq!(spec.meta[META_ARGV], json!(["ssh", "-p", "2222", "deploy@prod-1"]));
        assert!(matches!(
            plan(&hub, &json!({"verb": "term"})),
            Ok(HostRequest::OpenBlock { .. })
        ));
    }

    #[test]
    fn hostile_requests_are_refused() {
        let hub = Hub::default();
        for req in [
            json!({"verb": "ssh", "host": "-oProxyCommand=sh"}),
            json!({"verb": "ssh", "host": "ok", "user": "a b"}),
            json!({"verb": "run"}),
            json!({"verb": "getvar", "name": "AWS_SECRET_ACCESS_KEY"}),
            json!({"verb": "view"}),
        ] {
            assert!(plan(&hub, &req).is_err(), "{req}");
        }
    }
}
