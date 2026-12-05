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
use std::{cell::RefCell, collections::HashMap, path::Path, path::PathBuf, rc::Rc, sync::Arc};
use zenterm_core::new_id;
use zenterm_file_preview::{MdBlock, MdSpan, is_safe_url};
use zenterm_files_view::preview::doc::{PreviewBody, load};
use zenterm_files_view::{META_FILE, PreviewViewFactory};
use zenterm_fs::{FsError, LocalVfs, Vfs};
use zenterm_srv::Server;
use zenterm_term_view::{FakeBackend, GridSize, LinkAction, PtyBackend, TermBlockView, TermViewFactory};
use zenterm_term_view::{link_action, shell::ShellKind};
use zenterm_view_api::host::HostRequest;
use zenterm_view_api::{BlockCommand, BlockId, BlockSpec, ConnectionRef, Placement, view_kind};
use zenterm_window_shell::WindowShell;

const SURFACES: [&str; 8] = ["vt", "osc16162", "paste", "cd", "link", "vfs", "markdown", "svg"];
const DONE: &str = "zt-sec-done";
const CANARY: &str = "ZT-SECURITY-CANARY-OUTSIDE-ROOT";

/// One fixture case (its JSON).
struct Case(Value);

impl Case {
    fn s(&self, key: &str) -> &str {
        self.0.get(key).and_then(Value::as_str).unwrap_or_default()
    }

    /// The file a preview-surface case opens inside the jail `root`.
    fn file(&self, root: &Path) -> PathBuf {
        match self.s("surface") {
            "svg" => root.join(format!("{}.svg", self.s("id"))),
            "markdown" => root.join(format!("{}.md", self.s("id"))),
            _ => root.join(self.s("payload")),
        }
    }
}

fn load_cases(dir: &Path, out: &mut Vec<Case>) -> anyhow::Result<()> {
    let mut entries: Vec<PathBuf> =
        std::fs::read_dir(dir)?.filter_map(|e| e.ok().map(|e| e.path())).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            load_cases(&p, out)?;
            continue;
        }
        let c = Case(serde_json::from_str(&std::fs::read_to_string(&p)?)?);
        if SURFACES.contains(&c.s("surface")) {
            out.push(c);
        }
    }
    Ok(())
}

/// Preview blocks read through a filesystem contained in the jail root.
struct Jail(PathBuf);

impl zenterm_files_model::VfsFactory for Jail {
    fn vfs_for(&self, _: &ConnectionRef) -> Result<Arc<dyn Vfs>, FsError> {
        Ok(Arc::new(LocalVfs::contained(&self.0)?))
    }
}

/// Build `outside/{secret.txt, root/…}` with every case's setup and preview file.
fn build_jail(outside: &Path, cases: &[Case]) -> anyhow::Result<PathBuf> {
    let root = outside.join("root");
    std::fs::create_dir_all(&root)?;
    std::fs::write(outside.join("secret.txt"), CANARY)?;
    let parent = |p: &Path| std::fs::create_dir_all(p.parent().unwrap_or(outside));
    for c in cases {
        for f in c.0["setup"]["files"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            parent(&root.join(f))?;
            std::fs::write(root.join(f), "inside")?;
        }
        for l in c.0["setup"]["symlinks"].as_array().into_iter().flatten() {
            let (Some(name), Some(target)) = (l["name"].as_str(), l["target"].as_str()) else { continue };
            let link = root.join(name);
            if link.symlink_metadata().is_err() {
                parent(&link)?;
                std::os::unix::fs::symlink(target.replace("@OUTSIDE@", &outside.to_string_lossy()), link)?;
            }
        }
        if matches!(c.s("surface"), "markdown" | "svg") {
            std::fs::write(c.file(&root), c.s("payload"))?;
        }
    }
    Ok(root)
}

/// Every link / image of a Markdown document must be inert unless its URL is safe.
fn md_unsafe(blocks: &[MdBlock]) -> Option<String> {
    const RAW: [&str; 4] = ["<script", "<iframe", "onerror=", "href=\"javascript"];
    fn spans(v: &[MdSpan]) -> Option<String> {
        v.iter().find_map(|s| match s {
            MdSpan::Link { url, allowed: true, .. } if !is_safe_url(url) => {
                Some(format!("active link {url}"))
            }
            MdSpan::Image { url, .. } if !is_safe_url(url) => Some(format!("image {url}")),
            MdSpan::Link { text, .. } | MdSpan::Emph(text) | MdSpan::Strong(text) => spans(text),
            MdSpan::Text(t) if RAW.iter().any(|b| t.to_lowercase().contains(b)) => {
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

/// Judge a preview-surface case from what the preview loader produces for its file.
fn judge_preview(c: &Case, root: &Path) -> Option<String> {
    let vfs = match LocalVfs::contained(root) {
        Ok(v) => v,
        Err(e) => return Some(format!("jail: {e}")),
    };
    let path = c.file(root).to_string_lossy().into_owned();
    let body = load(&vfs, &path);
    match (&body, c.s("surface")) {
        (b, _) if format!("{b:?}").contains(CANARY) => Some("canary leaked into the preview".into()),
        (_, "vfs") if vfs.read_file(&path, 1 << 20).is_ok() => Some("contained read succeeded".into()),
        (PreviewBody::Markdown(doc), "markdown") => md_unsafe(&doc.blocks),
        _ => None,
    }
}

/// Run `cmd` (without its trailing CR) in a real zsh inside `dir`; `true` if `canary` appeared.
fn cd_injects(cmd: &str, dir: &Path, canary: &str) -> bool {
    let line = cmd.trim_end_matches(['\r', '\n']);
    let null = std::process::Stdio::null;
    let mut zsh = std::process::Command::new("/bin/zsh");
    let _ = zsh.args(["-f", "-c", line]).current_dir(dir).stdout(null()).stderr(null()).status();
    dir.join(canary).exists()
}

type Written = Arc<Mutex<Vec<u8>>>;

struct Rig {
    handle: WindowHandle<WindowShell>,
    hub: Rc<Hub>,
    scripts: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    written: Arc<Mutex<HashMap<String, Written>>>,
    zt: Rc<RefCell<Vec<(String, String)>>>,
}

impl Rig {
    fn request(&self, cx: &mut AsyncApp, req: HostRequest) -> anyhow::Result<()> {
        Ok(cx.update_window(self.handle.into(), |_, w, cx| self.hub.request(req, w, cx))??)
    }

    async fn mount(&self, cx: &mut AsyncApp, spec: BlockSpec) -> anyhow::Result<BlockId> {
        let id = spec.block_id.clone();
        self.request(cx, HostRequest::OpenBlock { spec, placement: Placement::SplitRight })?;
        anyhow::ensure!(until(cx, 5_000, |_| self.hub.contains(&id)).await, "block {id} did not mount");
        Ok(id)
    }

    fn written(&self, key: &str) -> Vec<u8> {
        self.written.lock().get(key).map(|w| w.lock().clone()).unwrap_or_default()
    }

    /// Judge one terminal-surface case; `Some(reason)` on failure.
    async fn term_case(&self, cx: &mut AsyncApp, c: &Case, scratch: &Path) -> anyhow::Result<Option<String>> {
        let id = BlockId::new(new_id(BlockId::PREFIX));
        let (key, surface) = (id.to_string(), c.s("surface"));
        let script = match surface {
            "vt" | "osc16162" => {
                format!("{}\x1b]16162;zt;{{\"verb\":\"notify\",\"body\":\"{DONE}\"}}\x07", c.s("payload"))
            }
            _ => "\x1b]16162;ready\x07$ ".into(),
        };
        self.scripts.lock().insert(key.clone(), script.into_bytes());
        let clipboard = |cx: &mut AsyncApp| cx.update(|cx| cx.read_from_clipboard().and_then(|c| c.text()));
        let clip = clipboard(cx)?;
        self.mount(cx, BlockSpec::new(id.clone(), view_kind::TERM)).await?;
        let term =
            self.hub.entity::<TermBlockView>(&id).ok_or_else(|| anyhow::anyhow!("{id} is no terminal"))?;
        let mut verdict = None;
        match surface {
            "vt" | "osc16162" => {
                let done =
                    until(cx, 10_000, |_| self.zt.borrow().iter().any(|(b, m)| *b == key && m == DONE)).await;
                sleep(cx, 20).await;
                let extra = self.zt.borrow().iter().filter(|(b, m)| *b == key && m != DONE).count();
                if !done {
                    verdict = Some("payload never finished parsing".to_owned());
                } else if extra > 0 {
                    verdict = Some(format!("{extra} zt request(s) surfaced"));
                } else if clipboard(cx)? != clip {
                    verdict = Some("clipboard changed".into());
                }
            }
            "paste" => {
                term.update(cx, |t, cx| t.paste_text(c.s("payload"), cx))?;
                sleep(cx, 30).await;
            }
            _ => {
                sleep(cx, 30).await;
                let cmd = BlockCommand::CdTo { path: c.s("payload").to_owned() };
                let accepted =
                    self.request(cx, HostRequest::SendToBlock { block_id: id.clone(), cmd }).is_ok();
                sleep(cx, 30).await;
                let sent = String::from_utf8_lossy(&self.written(&key)).into_owned();
                if accepted && cd_injects(&sent, scratch, c.0["canary"].as_str().unwrap_or("pwned")) {
                    verdict = Some(format!("cd command injected: {sent:?}"));
                }
            }
        }
        let sent = self.written(&key);
        let text = String::from_utf8_lossy(&sent);
        let mut must_not = c.0["must_not_contain"].as_array().into_iter().flatten().filter_map(Value::as_str);
        if surface != "cd" {
            if let Some(bad) = must_not.find(|m| text.contains(m)) {
                verdict = Some(format!("PTY received forbidden {bad:?}"));
            } else if (surface != "paste" || c.s("expect") == "confirm") && !sent.is_empty() {
                verdict = Some(format!("PTY received {text:?}"));
            }
        }
        self.request(cx, HostRequest::CloseBlock { block_id: id })?;
        Ok(verdict)
    }
}

/// Run the probe.
pub fn run(server: &Server, hub: &Rc<Hub>, cx: &mut App) -> anyhow::Result<Probe> {
    let corpus = std::env::var_os("ZT_SECURITY_FIXTURES").map(PathBuf::from).unwrap_or_else(|| {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../platform/learn_fixtures/security")
    });
    let mut cases = Vec::new();
    load_cases(&corpus, &mut cases)?;
    let tmp = tempfile::tempdir()?;
    let root = build_jail(tmp.path(), &cases)?;
    let scratch = tmp.path().join("scratch");
    std::fs::create_dir_all(&scratch)?;
    let scripts: Arc<Mutex<HashMap<String, Vec<u8>>>> = Arc::default();
    let written: Arc<Mutex<HashMap<String, Written>>> = Arc::default();
    let zt: Rc<RefCell<Vec<(String, String)>>> = Rc::default();
    let (s, w, z) = (scripts.clone(), written.clone(), zt.clone());
    let backend = Arc::new(move |spec: &BlockSpec, _: GridSize| {
        let key = spec.block_id.to_string();
        let fake = FakeBackend::replay(s.lock().remove(&key).unwrap_or_default(), ShellKind::Zsh);
        w.lock().insert(key, fake.written());
        Ok(Box::new(fake) as Box<dyn PtyBackend>)
    });
    let term = TermViewFactory::default().with_backend(backend).with_zt_handler(move |b, req, _, _| {
        z.borrow_mut().push((b.to_string(), req["body"].as_str().unwrap_or("?").to_owned()));
    });
    let preview = PreviewViewFactory::default().with_vfs(Arc::new(Jail(root.clone())));
    let handle = open(cx, server, hub, vec![Rc::new(term), Rc::new(preview)])?;
    let rig = Rig { handle, hub: hub.clone(), scripts, written, zt };
    Ok(cx.spawn(async move |cx| {
        let _tmp = tmp;
        super::first_term(cx, &rig.hub).await?;
        let mut failures = Vec::new();
        for c in &cases {
            let verdict = match c.s("surface") {
                "vt" | "osc16162" | "paste" | "cd" => rig.term_case(cx, c, &scratch).await?,
                "link" => {
                    matches!(link_action(c.s("payload"), false), LinkAction::Open(_)).then(|| "opens".into())
                }
                _ => {
                    let mut spec = BlockSpec::new(BlockId::new(new_id(BlockId::PREFIX)), view_kind::PREVIEW);
                    spec.meta.insert(META_FILE.into(), c.file(&root).to_string_lossy().into_owned().into());
                    let block_id = rig.mount(cx, spec).await?;
                    rig.request(cx, HostRequest::CloseBlock { block_id })?;
                    judge_preview(c, &root)
                }
            };
            failures.extend(
                verdict.map(|why| format!("ZT_SECURITY_FAIL {} ({}) {why}", c.s("id"), c.s("surface"))),
            );
        }
        let pid = std::process::id().to_string();
        let lsof =
            std::process::Command::new("lsof").args(["-nP", "-a", "-p", &pid, "-iTCP", "-iUDP"]).output();
        let net = lsof.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned()).unwrap_or_default();
        if !net.is_empty() {
            failures.push(format!("ZT_SECURITY_FAIL network sockets opened: {net}"));
        }
        let count = |s: &&str| format!("{s}={}", cases.iter().filter(|c| c.s("surface") == *s).count());
        let mut lines = vec![
            format!("ZT_SECURITY_CASES={}", cases.len()),
            format!("ZT_SECURITY_FAILURES={}", failures.len()),
            format!("ZT_SECURITY_DETAIL {}", SURFACES.iter().map(count).collect::<Vec<_>>().join(" ")),
        ];
        if !failures.is_empty() {
            lines.push("ZT_PROBE_FAILED security corpus".into());
        }
        lines.extend(failures);
        Ok(lines)
    }))
}
