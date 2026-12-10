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
use std::{cell::RefCell, path::Path, path::PathBuf, rc::Rc, sync::Arc};
use zenterm_core::new_id;
use zenterm_file_preview::{MdBlock, MdSpan, is_safe_url};
use zenterm_files_view::preview::doc::{PreviewBody, load};
use zenterm_files_view::{META_FILE, PreviewViewFactory};
use zenterm_fs::{LocalVfs, Vfs};
use zenterm_srv::Server;
use zenterm_term_view::{FakeBackend, GridSize, LinkAction, PtyBackend, TermBlockView, TermViewFactory};
use zenterm_term_view::{link_action, shell::ShellKind};
use zenterm_view_api::host::HostRequest;
use zenterm_view_api::{BlockCommand, BlockId, BlockSpec, Placement, view_kind};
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
                let dest = target.replace("@OUTSIDE@", &outside.to_string_lossy());
                create_test_symlink(&dest, &link)?;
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

/// Cases run one at a time: the next terminal replays `script`; `written` is what its PTY
/// received; `zt` the bodies of the `zt` requests it surfaced.
struct Rig {
    handle: WindowHandle<WindowShell>,
    hub: Rc<Hub>,
    script: Arc<Mutex<Vec<u8>>>,
    written: Arc<Mutex<Arc<Mutex<Vec<u8>>>>>,
    zt: Rc<RefCell<Vec<String>>>,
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

    /// Judge one terminal-surface case; `Some(reason)` on failure.
    async fn term_case(&self, cx: &mut AsyncApp, c: &Case, scratch: &Path) -> anyhow::Result<Option<String>> {
        let id = BlockId::new(new_id(BlockId::PREFIX));
        let surface = c.s("surface");
        let script = match surface {
            "vt" | "osc16162" => {
                format!("{}\x1b]16162;zt;{{\"verb\":\"notify\",\"body\":\"{DONE}\"}}\x07", c.s("payload"))
            }
            _ => "\x1b]16162;ready\x07$ ".into(),
        };
        (*self.script.lock(), *self.written.lock()) = (script.into_bytes(), Arc::default());
        self.zt.borrow_mut().clear();
        let clipboard = |cx: &mut AsyncApp| cx.update(|cx| cx.read_from_clipboard().and_then(|c| c.text()));
        let clip = clipboard(cx)?;
        self.mount(cx, BlockSpec::new(id.clone(), view_kind::TERM)).await?;
        let term =
            self.hub.entity::<TermBlockView>(&id).ok_or_else(|| anyhow::anyhow!("{id} is no terminal"))?;
        let mut verdict = None;
        match surface {
            "vt" | "osc16162" => {
                let done = until(cx, 10_000, |_| self.zt.borrow().iter().any(|m| m == DONE)).await;
                sleep(cx, 20).await;
                let extra = self.zt.borrow().iter().filter(|m| *m != DONE).count();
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
                let sent = String::from_utf8_lossy(&self.written.lock().lock().clone()).into_owned();
                let line = sent.trim_end_matches(['\r', '\n']);
                if let Err(why) = run_cd_check_shell(line, scratch) {
                    verdict = Some(why);
                } else if accepted && scratch.join(c.0["canary"].as_str().unwrap_or("pwned")).exists() {
                    verdict = Some(format!("cd command injected: {sent:?}"));
                }
            }
        }
        let sent = self.written.lock().lock().clone();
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
    let (script, written, zt) = (Arc::<Mutex<Vec<u8>>>::default(), Arc::default(), Rc::default());
    let (s, w, z): (_, Arc<Mutex<_>>, Rc<RefCell<Vec<_>>>) =
        (script.clone(), Arc::clone(&written), Rc::clone(&zt));
    let backend = Arc::new(move |_: &BlockSpec, _: GridSize| {
        let fake = FakeBackend::replay(std::mem::take(&mut *s.lock()), ShellKind::Zsh);
        *w.lock() = fake.written();
        Ok(Box::new(fake) as Box<dyn PtyBackend>)
    });
    let term = TermViewFactory::default().with_backend(backend).with_zt_handler(move |_, req, _, _| {
        z.borrow_mut().push(req["body"].as_str().unwrap_or("?").to_owned());
    });
    let preview = PreviewViewFactory::default().with_vfs(Arc::new(super::LocalFs(Some(root.clone()))));
    let handle = open(cx, server, hub, vec![Rc::new(term), Rc::new(preview)])?;
    let rig = Rig { handle, hub: hub.clone(), script, written, zt };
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
        match inspect_open_network_sockets(std::process::id()) {
            Ok(net) if !net.is_empty() => {
                failures.push(format!("ZT_SECURITY_FAIL network sockets opened: {net}"));
            }
            Ok(_) => {}
            Err(why) => {
                failures.push(format!("ZT_SECURITY_FAIL network socket probe unavailable: {why}"));
            }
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

fn create_test_symlink(dest: &str, link: &Path) -> anyhow::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(dest, link)?;
        Ok(())
    }
    #[cfg(windows)]
    {
        let target_path = if Path::new(dest).is_absolute() {
            PathBuf::from(dest)
        } else {
            link.parent().unwrap_or_else(|| Path::new(".")).join(dest)
        };
        let res = if target_path.is_dir() {
            std::os::windows::fs::symlink_dir(dest, link)
        } else {
            std::os::windows::fs::symlink_file(dest, link)
        };
        if let Err(e) = res {
            if e.raw_os_error() == Some(1314) {
                anyhow::bail!("creating symlink requires Windows Developer Mode or elevation: {e}");
            }
            return Err(e.into());
        }
        Ok(())
    }
}

fn run_cd_check_shell(line: &str, scratch: &Path) -> Result<(), String> {
    if line.is_empty() {
        return Ok(());
    }
    let null = std::process::Stdio::null;
    #[cfg(unix)]
    {
        let candidates: [(&str, &[&str]); 4] = [
            ("/bin/zsh", &["-f", "-c"]),
            ("zsh", &["-f", "-c"]),
            ("/bin/bash", &["--noprofile", "--norc", "-c"]),
            ("bash", &["--noprofile", "--norc", "-c"]),
        ];
        for (bin, args) in candidates {
            match std::process::Command::new(bin)
                .args(args)
                .arg(line)
                .current_dir(scratch)
                .stdout(null())
                .stderr(null())
                .status()
            {
                Ok(_) => return Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(format!("failed running {bin} for cd check: {e}")),
            }
        }
        Err("neither zsh nor bash is available to verify cd payload".into())
    }
    #[cfg(windows)]
    {
        std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", line])
            .current_dir(scratch)
            .stdout(null())
            .stderr(null())
            .status()
            .map(|_| ())
            .map_err(|e| format!("failed running powershell.exe for cd check: {e}"))
    }
}

/// Fail-closed check listing any TCP/UDP sockets currently owned by `pid`.
fn inspect_open_network_sockets(pid: u32) -> Result<String, String> {
    #[cfg(target_os = "linux")]
    {
        let mut inodes = std::collections::HashSet::new();
        let fd_dir = std::fs::read_dir(format!("/proc/{pid}/fd"))
            .map_err(|e| format!("read /proc/{pid}/fd: {e}"))?;
        for entry in fd_dir.flatten() {
            if let Ok(target) = std::fs::read_link(entry.path()) {
                let s = target.to_string_lossy();
                if let Some(ino) = s.strip_prefix("socket:[").and_then(|r| r.strip_suffix(']')) {
                    inodes.insert(ino.to_owned());
                }
            }
        }
        let mut hits = Vec::new();
        for table in ["tcp", "tcp6", "udp", "udp6"] {
            let path = format!("/proc/net/{table}");
            let Ok(txt) = std::fs::read_to_string(&path) else {
                continue;
            };
            for line in txt.lines().skip(1) {
                let cols: Vec<&str> = line.split_whitespace().collect();
                if cols.len() >= 10 && inodes.contains(cols[9]) {
                    hits.push(format!("{table} local={} remote={} state={}", cols[1], cols[2], cols[3]));
                }
            }
        }
        return Ok(hits.join("; "));
    }
    #[cfg(all(unix, not(target_os = "linux")))]
    {
        let out = std::process::Command::new("lsof")
            .args(["-nP", "-a", "-p", &pid.to_string(), "-iTCP", "-iUDP"])
            .output()
            .map_err(|e| format!("lsof spawn failed: {e}"))?;
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
    }
    #[cfg(windows)]
    {
        let pid_str = pid.to_string();
        let out = std::process::Command::new("netstat.exe")
            .args(["-ano"])
            .output()
            .map_err(|e| format!("netstat.exe spawn failed: {e}"))?;
        if !out.status.success() {
            return Err(format!("netstat.exe exited with {}", out.status));
        }
        let hits: Vec<String> = String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter(|l| {
                let t = l.trim_start();
                (t.starts_with("TCP ") || t.starts_with("UDP "))
                    && t.split_whitespace().last() == Some(pid_str.as_str())
            })
            .map(|l| l.trim().to_owned())
            .collect();
        Ok(hits.join("; "))
    }
}
