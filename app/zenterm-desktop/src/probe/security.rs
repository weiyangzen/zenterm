//! `security`: replays `platform/learn_fixtures/security` through the assembled blocks.
//!
//! * `vt` / `osc16162`: the payload is PTY output of a mounted term block (then an in-band
//!   end marker); no reply may reach the PTY, no `zt` request may surface, the clipboard
//!   must not change.
//! * `paste`: the term paste path (`TermBlockView::paste_text`); `confirm` cases must hold
//!   everything back, `strip` cases must never write the forbidden bytes.
//! * `cd`: `BlockCommand::CdTo` routed through the host; whatever reaches the PTY is then run
//!   by a real `zsh` in a scratch dir and the canary must not appear.
//! * `link`: the Cmd-click decision of the term view (`link_action`) must never open.
//! * `vfs` / `markdown` / `svg`: a preview block over a contained filesystem is mounted for
//!   every file; the preview loader's result must not leak the canary, must not activate an
//!   unsafe link and must not open network sockets.

use super::{Probe, open, sleep, until};
use crate::hub::Hub;
use gpui::{App, AppContext as _, AsyncApp, WindowHandle};
use parking_lot::Mutex;
use serde_json::Value;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use zenterm_file_preview::{MdBlock, MdSpan, is_safe_url};
use zenterm_files_model::VfsFactory;
use zenterm_files_view::preview::doc::{PreviewBody, load};
use zenterm_files_view::{META_FILE, PreviewViewFactory};
use zenterm_fs::{FsError, LocalVfs, Vfs};
use zenterm_srv::Server;
use zenterm_term_view::shell::ShellKind;
use zenterm_term_view::{
    FakeBackend, GridSize, LinkAction, PtyBackend, TermBlockView, TermViewFactory, link_action,
};
use zenterm_view_api::host::HostRequest;
use zenterm_view_api::{BlockCommand, BlockId, BlockSpec, Placement, view_kind};
use zenterm_window_shell::WindowShell;

const SURFACES: [&str; 8] = ["vt", "osc16162", "paste", "cd", "link", "vfs", "markdown", "svg"];
const DONE: &str = "zt-sec-done";
const CANARY: &str = "ZT-SECURITY-CANARY-OUTSIDE-ROOT";

/// One fixture case.
struct Case {
    id: String,
    surface: String,
    expect: String,
    payload: String,
    must_not: Vec<String>,
    canary: Option<String>,
    setup: Value,
}

fn load_cases(dir: &Path, out: &mut Vec<Case>) -> anyhow::Result<()> {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            load_cases(&p, out)?;
            continue;
        }
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&p)?)?;
        let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_owned();
        if !SURFACES.contains(&s("surface").as_str()) {
            continue;
        }
        out.push(Case {
            id: s("id"),
            surface: s("surface"),
            expect: s("expect"),
            payload: s("payload"),
            must_not: v["must_not_contain"]
                .as_array()
                .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect())
                .unwrap_or_default(),
            canary: v.get("canary").and_then(Value::as_str).map(str::to_owned),
            setup: v.get("setup").cloned().unwrap_or(Value::Null),
        });
    }
    Ok(())
}

/// Preview blocks read through a filesystem contained in the jail root.
struct Jail(PathBuf);

impl VfsFactory for Jail {
    fn vfs_for(&self, _: &zenterm_view_api::ConnectionRef) -> Result<Arc<dyn Vfs>, FsError> {
        Ok(Arc::new(LocalVfs::contained(&self.0)?))
    }
}

/// Build `outside/{secret.txt, root/…}` with every case's setup and preview file.
fn build_jail(outside: &Path, cases: &[Case]) -> anyhow::Result<PathBuf> {
    let root = outside.join("root");
    std::fs::create_dir_all(&root)?;
    std::fs::write(outside.join("secret.txt"), CANARY)?;
    for c in cases {
        for f in c.setup["files"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            let p = root.join(f);
            std::fs::create_dir_all(p.parent().unwrap_or(&root))?;
            std::fs::write(p, "inside")?;
        }
        for l in c.setup["symlinks"].as_array().into_iter().flatten() {
            let (Some(name), Some(target)) = (l["name"].as_str(), l["target"].as_str()) else {
                continue;
            };
            let link = root.join(name);
            if !link.exists() && link.symlink_metadata().is_err() {
                std::fs::create_dir_all(link.parent().unwrap_or(&root))?;
                std::os::unix::fs::symlink(target.replace("@OUTSIDE@", &outside.to_string_lossy()), link)?;
            }
        }
        if let Some(ext) = preview_ext(&c.surface) {
            std::fs::write(root.join(format!("{}.{ext}", c.id)), &c.payload)?;
        }
    }
    Ok(root)
}

fn preview_ext(surface: &str) -> Option<&'static str> {
    match surface {
        "markdown" => Some("md"),
        "svg" => Some("svg"),
        _ => None,
    }
}

/// Every link / image of a Markdown document must be inert unless its URL is safe.
fn md_unsafe(blocks: &[MdBlock]) -> Option<String> {
    fn spans(v: &[MdSpan]) -> Option<String> {
        v.iter().find_map(|s| match s {
            MdSpan::Link {
                url, allowed: true, ..
            } if !is_safe_url(url) => Some(format!("active link {url}")),
            MdSpan::Image { url, .. } if !is_safe_url(url) => Some(format!("image {url}")),
            MdSpan::Link { text, .. } | MdSpan::Emph(text) | MdSpan::Strong(text) => spans(text),
            MdSpan::Text(t)
                if ["<script", "<iframe", "onerror=", "href=\"javascript"]
                    .iter()
                    .any(|b| t.to_lowercase().contains(b)) =>
            {
                Some(format!("raw html {t:?}"))
            }
            _ => None,
        })
    }
    blocks.iter().find_map(|b| match b {
        MdBlock::Heading { text, .. } | MdBlock::Paragraph(text) => spans(text),
        MdBlock::List { items, .. } => items.iter().find_map(|i| md_unsafe(i)),
        MdBlock::Quote(inner) => md_unsafe(inner),
        MdBlock::Table { head, rows } => head.iter().chain(rows.iter().flatten()).find_map(|c| spans(c)),
        MdBlock::Code { .. } | MdBlock::Rule => None,
    })
}

/// Judge a preview-surface case from what the preview loader produced.
fn judge_preview(c: &Case, root: &Path) -> Option<String> {
    let vfs = match LocalVfs::contained(root) {
        Ok(v) => v,
        Err(e) => return Some(format!("jail: {e}")),
    };
    let path = match preview_ext(&c.surface) {
        Some(ext) => root.join(format!("{}.{ext}", c.id)),
        None => root.join(&c.payload),
    };
    let path = path.to_string_lossy();
    let body = load(&vfs, &path);
    let leaked = |b: &PreviewBody| format!("{b:?}").contains(CANARY);
    match (&body, c.surface.as_str()) {
        (b, _) if leaked(b) => Some("canary leaked into the preview".into()),
        (_, "vfs") if vfs.read_file(&path, 1 << 20).is_ok() => Some("contained read succeeded".into()),
        (PreviewBody::Markdown(doc), "markdown") => md_unsafe(&doc.blocks),
        _ => None,
    }
}

/// Run `cmd` (without its trailing CR) in a real zsh inside `dir`; `true` if `canary` appeared.
fn cd_injects(cmd: &str, dir: &Path, canary: &str) -> bool {
    let line = cmd.trim_end_matches(['\r', '\n']);
    let _ = std::process::Command::new("/bin/zsh")
        .args(["-f", "-c", line])
        .current_dir(dir)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    dir.join(canary).exists()
}

struct Rig {
    handle: WindowHandle<WindowShell>,
    hub: Rc<Hub>,
    scripts: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    written: Arc<Mutex<HashMap<String, Arc<Mutex<Vec<u8>>>>>>,
    zt: Rc<RefCell<Vec<(String, String)>>>,
}

impl Rig {
    async fn mount(&self, cx: &mut AsyncApp, spec: BlockSpec) -> anyhow::Result<BlockId> {
        let id = spec.block_id.clone();
        let req = HostRequest::OpenBlock {
            spec,
            placement: Placement::SplitRight,
        };
        cx.update_window(self.handle.into(), |_, w, cx| self.hub.request(req, w, cx))??;
        if !until(cx, 5_000, |_| self.hub.contains(&id)).await {
            anyhow::bail!("block {id} did not mount");
        }
        Ok(id)
    }

    fn request(
        &self,
        cx: &mut AsyncApp,
        req: HostRequest,
    ) -> anyhow::Result<Result<(), zenterm_view_api::HostError>> {
        Ok(cx.update_window(self.handle.into(), |_, w, cx| self.hub.request(req, w, cx))?)
    }

    /// Judge one terminal-surface case; `Some(reason)` on failure.
    async fn term_case(&self, cx: &mut AsyncApp, c: &Case, scratch: &Path) -> anyhow::Result<Option<String>> {
        let id = BlockId::new(zenterm_core::new_id(BlockId::PREFIX));
        let script = match c.surface.as_str() {
            "vt" | "osc16162" => format!(
                "{}\x1b]16162;zt;{{\"verb\":\"notify\",\"body\":\"{DONE}\"}}\x07",
                c.payload
            ),
            _ => "\x1b]16162;ready\x07$ ".into(),
        };
        self.scripts.lock().insert(id.to_string(), script.into_bytes());
        let clip = cx.update(|cx| cx.read_from_clipboard().and_then(|c| c.text()))?;
        self.mount(cx, BlockSpec::new(id.clone(), view_kind::TERM))
            .await?;
        let term = self
            .hub
            .entity::<TermBlockView>(&id)
            .ok_or_else(|| anyhow::anyhow!("{id} is not a terminal"))?;
        let key = id.to_string();
        let done =
            |zt: &RefCell<Vec<(String, String)>>| zt.borrow().iter().any(|(b, m)| *b == key && m == DONE);
        let mut verdict = None;
        match c.surface.as_str() {
            "vt" | "osc16162" => {
                if !until(cx, 10_000, |_| done(&self.zt)).await {
                    verdict = Some("payload never finished parsing".to_owned());
                }
                sleep(cx, 20).await;
                let extra = self
                    .zt
                    .borrow()
                    .iter()
                    .filter(|(b, m)| *b == key && m != DONE)
                    .count();
                if extra > 0 {
                    verdict = Some(format!("{extra} zt request(s) surfaced"));
                }
                if cx.update(|cx| cx.read_from_clipboard().and_then(|c| c.text()))? != clip {
                    verdict = Some("clipboard changed".into());
                }
            }
            "paste" => {
                term.update(cx, |t, cx| t.paste_text(&c.payload, cx))?;
                sleep(cx, 30).await;
            }
            _ => {
                sleep(cx, 30).await;
                let cmd = BlockCommand::CdTo {
                    path: c.payload.clone(),
                };
                let accepted = self
                    .request(
                        cx,
                        HostRequest::SendToBlock {
                            block_id: id.clone(),
                            cmd,
                        },
                    )?
                    .is_ok();
                sleep(cx, 30).await;
                let sent = self.written(&key);
                let canary = c.canary.as_deref().unwrap_or("pwned");
                if accepted && cd_injects(&String::from_utf8_lossy(&sent), scratch, canary) {
                    verdict = Some(format!(
                        "cd command injected: {:?}",
                        String::from_utf8_lossy(&sent)
                    ));
                }
            }
        }
        let sent = self.written(&key);
        let text = String::from_utf8_lossy(&sent);
        if c.surface != "cd" {
            if let Some(bad) = c.must_not.iter().find(|m| text.contains(m.as_str())) {
                verdict = Some(format!("PTY received forbidden {bad:?}"));
            } else if (c.surface != "paste" || c.expect == "confirm") && !sent.is_empty() {
                verdict = Some(format!("PTY received {text:?}"));
            }
        }
        self.request(cx, HostRequest::CloseBlock { block_id: id })??;
        Ok(verdict)
    }

    fn written(&self, key: &str) -> Vec<u8> {
        self.written
            .lock()
            .get(key)
            .map(|w| w.lock().clone())
            .unwrap_or_default()
    }
}

/// Open TCP/UDP sockets of this process (`lsof`).
fn network_sockets() -> String {
    std::process::Command::new("lsof")
        .args([
            "-nP",
            "-a",
            "-p",
            &std::process::id().to_string(),
            "-iTCP",
            "-iUDP",
        ])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_default()
}

/// Run the probe.
pub fn run(server: &Server, hub: &Rc<Hub>, cx: &mut App) -> anyhow::Result<Probe> {
    let corpus = std::env::var_os("ZT_SECURITY_FIXTURES")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../platform/learn_fixtures/security")
        });
    let mut cases = Vec::new();
    load_cases(&corpus, &mut cases)?;
    let tmp = tempfile::tempdir()?;
    let root = build_jail(tmp.path(), &cases)?;
    let scratch = tmp.path().join("scratch");
    std::fs::create_dir_all(&scratch)?;
    let (scripts, written) = (
        Arc::new(Mutex::new(HashMap::new())),
        Arc::new(Mutex::new(HashMap::new())),
    );
    let (s, w) = (scripts.clone(), written.clone());
    let backend = Arc::new(move |spec: &BlockSpec, _: GridSize| {
        let key = spec.block_id.to_string();
        let fake = FakeBackend::replay(s.lock().remove(&key).unwrap_or_default(), ShellKind::Zsh);
        w.lock().insert(key, fake.written());
        Ok(Box::new(fake) as Box<dyn PtyBackend>)
    });
    let zt = Rc::new(RefCell::new(Vec::new()));
    let z = zt.clone();
    let term = TermViewFactory::default()
        .with_backend(backend)
        .with_zt_handler(move |b, req, _, _| {
            let body = req.get("body").and_then(Value::as_str).unwrap_or("?");
            z.borrow_mut().push((b.to_string(), body.to_owned()));
        });
    let preview = PreviewViewFactory::default().with_vfs(Arc::new(Jail(root.clone())));
    let handle = open(cx, server, hub, vec![Rc::new(term), Rc::new(preview)])?;
    let rig = Rig {
        handle,
        hub: hub.clone(),
        scripts,
        written,
        zt,
    };
    Ok(cx.spawn(async move |cx| {
        let _tmp = tmp;
        super::first_term(cx, &rig.hub).await?;
        let mut failures = Vec::new();
        for c in &cases {
            let verdict = match c.surface.as_str() {
                "vt" | "osc16162" | "paste" | "cd" => rig.term_case(cx, c, &scratch).await?,
                "link" => matches!(link_action(&c.payload, false), LinkAction::Open(_))
                    .then(|| "link would open".into()),
                _ => {
                    let id = BlockId::new(zenterm_core::new_id(BlockId::PREFIX));
                    let file = match preview_ext(&c.surface) {
                        Some(ext) => root.join(format!("{}.{ext}", c.id)),
                        None => root.join(&c.payload),
                    };
                    let mut spec = BlockSpec::new(id.clone(), view_kind::PREVIEW);
                    spec.meta
                        .insert(META_FILE.into(), file.to_string_lossy().into_owned().into());
                    rig.mount(cx, spec).await?;
                    rig.request(cx, HostRequest::CloseBlock { block_id: id })??;
                    judge_preview(c, &root)
                }
            };
            if let Some(why) = verdict {
                failures.push(format!("ZT_SECURITY_FAIL {} ({}) {why}", c.id, c.surface));
            }
        }
        let net = network_sockets();
        if !net.is_empty() {
            failures.push(format!("ZT_SECURITY_FAIL network sockets opened: {net}"));
        }
        let mut lines = vec![
            format!("ZT_SECURITY_CASES={}", cases.len()),
            format!("ZT_SECURITY_FAILURES={}", failures.len()),
        ];
        let by: Vec<String> = SURFACES
            .iter()
            .map(|s| format!("{s}={}", cases.iter().filter(|c| c.surface == *s).count()))
            .collect();
        lines.push(format!("ZT_SECURITY_DETAIL {}", by.join(" ")));
        if !failures.is_empty() {
            lines.push("ZT_PROBE_FAILED security corpus".into());
        }
        lines.extend(failures);
        Ok(lines)
    }))
}
