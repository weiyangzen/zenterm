#!/usr/bin/env bash
# TRM-008 oracle (headless): durable local panes + agent-session restore
# (blueprints/V12_FIXES_SPEC.md §4.1–§4.3). An in-process JobServer on a temp socket holds the
# jobs; shells run on PTYs with a temp HOME; a fake `claude` on PATH records its argv. No
# window opens and the operator's real agent stores are never read.
. "$(dirname "$0")/../lib/env.sh"; . verify/lib/blackbox.sh
CR="zenterm-term-view zenterm-durable-job zenterm-shell-integration zenterm-vt"
zt_crate_checks $CR
zt_step "unsafe audit" python3 verify/lib/unsafe_audit.py zenterm-term-view zenterm-durable-job zenterm-shell-integration
T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
cat > "$T/deps.toml" <<'EOF'
zenterm-term-view = { path = "@ROOT@/targets/term/crates/zenterm-term-view" }
zenterm-durable-job = { path = "@ROOT@/targets/term/crates/zenterm-durable-job" }
zenterm-view-api = { path = "@ROOT@/platform/crates/zenterm-view-api" }
zenterm-vt = { path = "@ROOT@/targets/term/crates/zenterm-vt" }
zenterm-pty = { path = "@ROOT@/targets/term/crates/zenterm-pty", default-features = false }
serde_json = "1"
tempfile = "3"
base64 = "0.22"
EOF
cat > "$T/t.rs" <<'EOF'
use base64::Engine as _;
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant, SystemTime};
use zenterm_durable_job::{JobServer, JobServerConfig, RunningJobServer};
use zenterm_term_view::agent_session::{AgentKind, resolve_claude, resolve_codex, claude_slug};
use zenterm_term_view::restore::{self, EnvDelta, Outcome, PaneRestore, RestoreConfig, META_AGENT, META_JOB};
use zenterm_term_view::{DurableJobs, Effect, GridSize, PtyBackend, TermSession};
use zenterm_view_api::{BlockId, BlockSpec, ConnectionRef, EnvOverride, ShellState};
use zenterm_vt::{SanitizerPolicy, TermSignal, Terminal};

const SIZE: GridSize = GridSize { rows: 24, cols: 120, pixel_width: 0, pixel_height: 0 };
const T: Duration = Duration::from_secs(20);

fn shell() -> String {
    if Path::new("/bin/zsh").exists() { "/bin/zsh".into() } else { "/bin/bash".into() }
}
fn canon(p: &Path) -> PathBuf { p.canonicalize().unwrap() }

/// A temp HOME whose rc files put `bin` first on PATH (after any system path_helper).
fn home_with_bin(bin: Option<&Path>) -> tempfile::TempDir {
    let h = tempfile::tempdir().unwrap();
    if let Some(b) = bin {
        let line = format!("PATH=\"{}:$PATH\"\n", b.display());
        for f in [".zshrc", ".bashrc", ".bash_profile"] { std::fs::write(h.path().join(f), &line).unwrap(); }
    }
    h
}

struct Holder { _dir: tempfile::TempDir, sock: PathBuf, server: Option<RunningJobServer>, jobs: Arc<DurableJobs> }
impl Holder {
    fn start() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let sock = dir.path().join("run/jobs.sock");
        let server = JobServer::bind(JobServerConfig::new(&sock)).unwrap().start().unwrap();
        let jobs = DurableJobs::new(&sock);
        Holder { _dir: dir, sock, server: Some(server), jobs }
    }
    /// The holder dies: every job it held dies with it.
    fn kill(&mut self) { self.server.take().unwrap().shutdown().unwrap(); }
    fn restart(&mut self) {
        self.server = Some(JobServer::bind(JobServerConfig::new(&self.sock)).unwrap().start().unwrap());
    }
}

/// Headless pane: the same session / effect loop the GPUI view runs.
struct Pane {
    spec: BlockSpec,
    session: TermSession,
    term: Terminal,
    rx: mpsc::Receiver<Vec<u8>>,
    writer: Box<dyn Write + Send>,
    _backend: Box<dyn PtyBackend>,
    out: Vec<u8>,
    replay: Vec<u8>,
    outcome: Outcome,
    readies: usize,
    toasts: Vec<String>,
    agent_seen: Vec<Value>,
}
impl Pane {
    fn open(cfg: &RestoreConfig, mut spec: BlockSpec) -> Pane {
        let opened = restore::open(cfg, &spec, SIZE, None).expect("open");
        let mut term = Terminal::new(SIZE.rows, SIZE.cols, 2000, SanitizerPolicy::default());
        let sigs = opened.replay_into(&mut term);
        let mut session = TermSession::new(spec.block_id.clone(), ConnectionRef::Local, opened.backend.shell(), spec.cwd.clone(), None);
        session.set_restore(opened.pane_restore(&spec));
        let meta = opened.initial_meta(&spec);
        restore::merge_meta(&mut spec, &meta);
        let (outcome, replay) = (opened.outcome, opened.replay.clone());
        let mut backend = opened.backend;
        let mut reader = backend.take_reader().unwrap();
        let writer = backend.take_writer().unwrap();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || { let mut b = [0u8; 65536]; loop { match reader.read(&mut b) { Ok(0) | Err(_) => break, Ok(n) => if tx.send(b[..n].to_vec()).is_err() { break } } } });
        let mut p = Pane { spec, session, term, rx, writer, _backend: backend, out: Vec::new(), replay, outcome, readies: 0, toasts: vec![], agent_seen: vec![] };
        p.signals(sigs);
        p
    }
    fn signals(&mut self, sigs: Vec<TermSignal>) {
        self.readies += sigs.iter().filter(|s| matches!(s, TermSignal::Shell(ShellState::Ready))).count();
        let fx = self.session.on_signals(sigs);
        self.apply(fx);
    }
    fn apply(&mut self, fx: Vec<Effect>) {
        for e in fx {
            match e {
                Effect::Write(b) => { self.writer.write_all(&b).unwrap(); }
                Effect::Meta(m) => {
                    if let Some(a) = m.get(META_AGENT).filter(|v| !v.is_null()) { self.agent_seen.push(a.clone()); }
                    restore::merge_meta(&mut self.spec, &m);
                }
                Effect::Toast(t) => self.toasts.push(t.message),
                _ => {}
            }
        }
    }
    fn pump_until(&mut self, what: &str, pred: impl Fn(&Pane) -> bool) {
        let deadline = Instant::now() + T;
        while !pred(self) {
            assert!(Instant::now() < deadline, "timed out waiting for {what}; output:\n{}", self.text());
            if let Ok(b) = self.rx.recv_timeout(Duration::from_millis(50)) {
                self.out.extend_from_slice(&b);
                let sigs = self.term.advance(&b);
                let replies = self.term.take_pty_replies();
                if !replies.is_empty() { self.writer.write_all(&replies).unwrap(); }
                self.signals(sigs);
            }
            let fx = self.session.tick(Instant::now());
            self.apply(fx);
        }
    }
    fn wait_ready(&mut self, n: usize) { self.pump_until(&format!("prompt #{n}"), |p| p.readies >= n); }
    fn run(&mut self, line: &str) {
        let n = self.readies + 1;
        self.writer.write_all(line.as_bytes()).unwrap();
        self.writer.write_all(b"\r").unwrap();
        self.wait_ready(n);
    }
    fn text(&self) -> String { String::from_utf8_lossy(&self.out).into_owned() }
    fn env(&self) -> Option<EnvDelta> { restore::env_of(&self.spec) }
}

fn spec(id: &str, cwd: &Path, home: &Path, extra: Vec<EnvOverride>) -> BlockSpec {
    let mut env = vec![EnvOverride::Set("HOME".into(), home.to_string_lossy().into())];
    env.extend(extra);
    BlockSpec::new(BlockId::new(id), "term").with_cwd(cwd.to_string_lossy()).with_env(env)
}

fn durable_cfg(jobs: &Arc<DurableJobs>) -> RestoreConfig {
    RestoreConfig { durable: Some(Arc::clone(jobs)), shell: Some(shell()), argv_of: None, resume_agents: true }
}

#[test]
fn durable_round_trip_drop_keeps_job_and_reattach_replays() {
    let h = Holder::start();
    let (work, home) = (tempfile::tempdir().unwrap(), home_with_bin(None));
    let cfg = durable_cfg(&h.jobs);
    let mut p = Pane::open(&cfg, spec("blk-dur-1", &canon(work.path()), home.path(), vec![]));
    assert_eq!(p.outcome, Outcome::Spawned);
    let job = p.spec.meta.get(META_JOB).and_then(Value::as_str).expect("term:job persisted").to_owned();
    p.wait_ready(1);
    p.run("echo MARK-$((6*7))");
    assert!(p.text().contains("MARK-42"), "round trip: {}", p.text());
    // GUI-side drop without a deliberate close (a crash runs no code at all): the job lives.
    let saved = p.spec.clone();
    drop(p);
    std::thread::sleep(Duration::from_millis(300));
    let block = BlockId::new("blk-dur-1");
    assert!(h.jobs.live_job(&job, &block).is_some(), "dropped pane must leave its job alive");
    let mut p = Pane::open(&cfg, saved);
    assert_eq!(p.outcome, Outcome::Reattached);
    assert_eq!(p.spec.meta.get(META_JOB).and_then(Value::as_str), Some(job.as_str()));
    assert!(String::from_utf8_lossy(&p.replay).contains("MARK-42"), "reattach replays the marker");
    p.run("echo again-$((1+1))");
    assert!(p.text().contains("again-2"));
    // Deliberate close: kill + remove.
    assert!(h.jobs.close_block(&block));
    let c = h.jobs.client().unwrap();
    let deadline = Instant::now() + T;
    while c.job(&job).is_ok() { assert!(Instant::now() < deadline, "closed job must be removed"); std::thread::sleep(Duration::from_millis(20)); }
}

#[test]
fn holder_killed_respawns_in_recorded_cwd_with_env_delta() {
    let mut h = Holder::start();
    let (work, home) = (tempfile::tempdir().unwrap(), home_with_bin(None));
    let work = canon(work.path());
    std::fs::create_dir(work.join("sub dir")).unwrap();
    let cfg = durable_cfg(&h.jobs);
    let mut p = Pane::open(&cfg, spec("blk-dur-2", &work, home.path(), vec![]));
    p.wait_ready(1);
    p.run("cd 'sub dir' && export ZT_RESTORE='hello world' GITHUB_TOKEN=s3cret-zt OPENAI_API_KEY=k-zt DYLD_X=1");
    p.pump_until("term:env", |p| p.env().is_some_and(|e| e.set.contains_key("ZT_RESTORE")));
    let want_cwd = work.join("sub dir");
    assert_eq!(p.session.cwd(), Some(want_cwd.to_str().unwrap()));
    let env = p.env().unwrap();
    assert_eq!(env.set["ZT_RESTORE"], "hello world");
    assert_eq!(env.skipped, 2, "secret-like names counted: {env:?}");
    let stored = serde_json::to_string(&p.spec.meta).unwrap();
    for leak in ["s3cret-zt", "GITHUB_TOKEN", "k-zt", "OPENAI_API_KEY", "DYLD_X", "ZENTERM_REPORT_TOKEN"] {
        assert!(!stored.contains(leak), "{leak} reached the persisted meta: {stored}");
    }
    let mut saved = p.spec.clone();
    saved.cwd = p.session.cwd().map(str::to_owned); // what TermBlockView::spec() persists
    drop(p);
    h.kill();
    h.restart();
    let mut p = Pane::open(&cfg, saved);
    assert_eq!(p.outcome, Outcome::Respawned, "no live job: respawn");
    p.wait_ready(1);
    assert!(p.toasts.iter().any(|t| t.contains("2 secret-like variables not restored")), "toasts: {:?}", p.toasts);
    p.run("printf 'cwd=%s v=%s t=%s\\n' \"$PWD\" \"$ZT_RESTORE\" \"${GITHUB_TOKEN-none}\"");
    let line = format!("cwd={} v=hello world t=none", want_cwd.display());
    assert!(p.text().contains(&line), "want {line:?} in:\n{}", p.text());
    // The respawned shell reports relative to its own spawn env; the pane keeps the delta.
    p.run("export ZT_SECOND=2");
    p.pump_until("composed delta", |p| p.env().is_some_and(|e| e.set.contains_key("ZT_SECOND")));
    assert_eq!(p.env().unwrap().set.get("ZT_RESTORE").map(String::as_str), Some("hello world"));
    assert_ne!(p.spec.meta.get(META_JOB), None, "new job id persisted");
}

#[test]
fn token_less_and_forged_env_reports_are_rejected() {
    // In-process PTY restore (term.durable = false) shares the same report path.
    let (work, home) = (tempfile::tempdir().unwrap(), home_with_bin(None));
    let cfg = RestoreConfig { durable: None, shell: Some(shell()), argv_of: None, resume_agents: true };
    let mut p = Pane::open(&cfg, spec("blk-tok", &canon(work.path()), home.path(), vec![]));
    p.wait_ready(1);
    let forged = base64::engine::general_purpose::STANDARD.encode(r#"{"set":{"FORGED":"1"},"unset":[],"skipped":0}"#);
    p.run(&format!("printf '\\033]16162;E;;%s\\007\\033]16162;E;%s\\007\\033]16162;E;deadbeefdeadbeef;%s\\007' {forged} {forged} {forged}"));
    p.run("export ZT_REAL=1");
    p.pump_until("real report", |p| p.env().is_some_and(|e| e.set.contains_key("ZT_REAL")));
    assert!(!p.env().unwrap().set.contains_key("FORGED"), "a report without the spawn token must be dropped");
    // Unit level: the same with the session state directly.
    let mut r = PaneRestore::default();
    r.set_token(Some("abc123".into()));
    let rep = |t: &str| json!({"token": t, "data": forged});
    assert!(r.on_env_report(&rep("")).is_empty());
    assert!(r.on_env_report(&rep("abc124")).is_empty());
    assert_eq!(r.on_env_report(&rep("abc123")).len(), 1);
}

#[test]
fn secret_like_names_are_skipped_and_counted() {
    let v = json!({"set": {"KEEP": "1", "AWS_SECRET_ACCESS_KEY": "a", "db_password": "b", "MY_PASSWD": "c",
        "GCP_CREDENTIALS": "d", "OPENAI_API_KEY": "e", "SSH_PRIVATE_FILE": "f", "GH_TOKEN": "g",
        "TERM_X": "h", "LD_PRELOAD": "i", "DYLD_LIBRARY_PATH": "j", "PWD": "k", "OLDPWD": "l", "SHLVL": "2",
        "_": "m", "COLUMNS": "80", "LINES": "24", "ZENTERM_REPORT_TOKEN": "n"}, "unset": [], "skipped": 0});
    let d = EnvDelta::from_json(&v).unwrap();
    assert_eq!(d.set.keys().collect::<Vec<_>>(), ["KEEP"]);
    assert_eq!(d.skipped, 7);
    assert!(!d.to_json().to_string().contains("\"a\""));
}

fn touch(p: &Path, body: &str, mtime: SystemTime) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, body).unwrap();
    std::fs::File::options().write(true).open(p).unwrap().set_modified(mtime).unwrap();
}

#[test]
fn claude_and_codex_sessions_resolve_from_fixture_stores() {
    let home = tempfile::tempdir().unwrap();
    let now = SystemTime::now();
    let (old, s1, s2) = (now - Duration::from_secs(3600), now + Duration::from_secs(60), now + Duration::from_secs(120));
    let cwd = "/work/zt proj.x";
    // claude: $CLAUDE_CONFIG_DIR/projects/<slug>/<uuid>.jsonl
    let cdir = home.path().join("claude-cfg");
    let proj = cdir.join("projects").join(claude_slug(cwd));
    assert_eq!(claude_slug(cwd), "-work-zt-proj-x");
    let (c_old, c1, c2) = ("0b7c2a3e-0000-4000-8000-000000000001", "0b7c2a3e-0000-4000-8000-000000000002", "0b7c2a3e-0000-4000-8000-000000000003");
    touch(&proj.join(format!("{c_old}.jsonl")), "{}\n", old);
    touch(&proj.join(format!("{c1}.jsonl")), "{}\n", s1);
    touch(&proj.join(format!("{c2}.jsonl")), "{}\n", s2);
    touch(&proj.join("not-a-session!.jsonl"), "{}\n", s2 + Duration::from_secs(5));
    assert_eq!(resolve_claude(&cdir, cwd, now, &|_| false).as_deref(), Some(c2));
    assert_eq!(resolve_claude(&cdir, cwd, now, &|id| id == c2).as_deref(), Some(c1));
    assert_eq!(resolve_claude(&cdir, cwd, s2 + Duration::from_secs(30), &|_| false), None, "only files touched after the start");
    // codex: $CODEX_HOME/sessions/YYYY/MM/DD/rollout-*.jsonl, first line session_meta.
    let xdir = home.path().join("codex-home");
    let meta = |id: &str, cwd: &str| format!("{}\n{{\"type\":\"event\"}}\n", json!({"type": "session_meta", "payload": {"id": id, "cwd": cwd, "originator": "codex_cli_rs"}}));
    let (x1, x2, xo) = ("5f1e0c3a-1111-4111-8111-000000000001", "5f1e0c3a-1111-4111-8111-000000000002", "5f1e0c3a-1111-4111-8111-000000000009");
    let day = xdir.join("sessions/2999/12/31");
    touch(&day.join("rollout-a.jsonl"), &meta(x1, cwd), s1);
    touch(&day.join("rollout-b.jsonl"), &meta(x2, cwd), s2);
    touch(&day.join("rollout-c.jsonl"), &meta(xo, "/elsewhere"), s2 + Duration::from_secs(9));
    touch(&xdir.join("sessions/2000/01/01/rollout-old.jsonl"), &meta("5f1e0c3a-1111-4111-8111-00000000000f", cwd), s2 + Duration::from_secs(9));
    assert_eq!(resolve_codex(&xdir, cwd, now, &|_| false).as_deref(), Some(x2));
    assert_eq!(resolve_codex(&xdir, cwd, now, &|id| id == x2).as_deref(), Some(x1));
    // Through panes: CLAUDE_CONFIG_DIR / CODEX_HOME from the pane env, claims are per pane.
    let pane = |id: &str| {
        let s = BlockSpec::new(BlockId::new(id), "term").with_env(vec![
            EnvOverride::Set("CLAUDE_CONFIG_DIR".into(), cdir.to_string_lossy().into()),
            EnvOverride::Set("CODEX_HOME".into(), xdir.to_string_lossy().into()),
        ]);
        PaneRestore::from_spec(&s)
    };
    let agent = |fx: &[Effect]| fx.iter().find_map(|e| match e { Effect::Meta(m) => m.get(META_AGENT).cloned(), _ => None });
    let (mut a, mut b) = (pane("blk-agent-a"), pane("blk-agent-b"));
    let fa = agent(&a.on_running("claude --model opus --verbose", Some(cwd))).expect("agent meta");
    assert_eq!(fa, json!({"kind": "claude", "session": c2, "flags": ["--model", "opus"]}));
    let fb = agent(&b.on_running("claude", Some(cwd))).expect("agent meta");
    assert_eq!(fb["session"], c1, "the newest session is claimed by the other pane");
    assert_eq!(a.on_ready().len(), 1, "agent exit clears term:agent");
    let mut x = pane("blk-agent-x");
    let fx = agent(&x.on_running("codex -m o3 --full-auto --evil=1", Some(cwd))).expect("codex meta");
    assert_eq!(fx, json!({"kind": "codex", "session": x2, "flags": ["-m", "o3", "--full-auto"]}));
    assert_eq!(x.agent().map(|m| m.kind), Some(AgentKind::Codex));
    // Explicit ids on the command line win; invalid ids are refused.
    let mut y = pane("blk-agent-y");
    let fy = agent(&y.on_running("claude --resume 'abc; rm -rf ~'", Some("/nowhere"))).expect("meta");
    assert_eq!(fy["session"], Value::Null);
}

#[test]
fn resume_command_is_typed_exactly_once() {
    let bin = tempfile::tempdir().unwrap();
    let argv_file = bin.path().join("argv.txt");
    let fake = bin.path().join("claude");
    std::fs::write(&fake, "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"$ZT_ARGV_FILE\"\necho fake-claude-ran\n").unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let home = home_with_bin(Some(bin.path()));
    let work = tempfile::tempdir().unwrap();
    let mut s = spec("blk-resume", &canon(work.path()), home.path(), vec![
        EnvOverride::Set("ZT_ARGV_FILE".into(), argv_file.to_string_lossy().into()),
        EnvOverride::Set("CLAUDE_CONFIG_DIR".into(), home.path().join(".claude").to_string_lossy().into()),
    ]);
    let id = "0b7c2a3e-1111-4222-8333-944455556666";
    s.meta.insert(META_AGENT.into(), json!({"kind": "claude", "session": id, "flags": ["--model", "opus", "--evil", "$(id)"]}));
    let cfg = RestoreConfig { durable: None, shell: Some(shell()), argv_of: None, resume_agents: true };
    let mut p = Pane::open(&cfg, s);
    assert_eq!(p.outcome, Outcome::Respawned);
    p.wait_ready(1);
    p.pump_until("fake claude", |p| p.text().contains("fake-claude-ran"));
    p.wait_ready(2);
    p.run("true");
    p.run("echo done-$((2+3))");
    assert!(p.text().contains("done-5"));
    let argv = std::fs::read_to_string(&argv_file).unwrap();
    assert_eq!(argv.lines().collect::<Vec<_>>(), [format!("--resume {id} --model opus")], "typed exactly once");
    assert!(p.toasts.iter().any(|t| t == "Resumed claude session 0b7c2a3e"), "toasts: {:?}", p.toasts);
    assert!(p.agent_seen.iter().any(|a| a["session"] == id), "the resumed agent was tracked: {:?}", p.agent_seen);
    assert!(!p.spec.meta.contains_key(META_AGENT), "normal agent exit clears term:agent");
}

fn p95(mut v: Vec<f64>) -> f64 { v.sort_by(f64::total_cmp); v[(v.len() * 95 / 100).min(v.len() - 1)] }

#[test]
fn budget_flood_100mb_through_durable_backend() {
    let h = Holder::start();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("flood.log");
    let line = "\x1b[32m2026-12-06T10:00:00Z\x1b[0m \x1b[1mINFO\x1b[0m zenterm::flood worker=7 bytes=4096 ok\r\n";
    let mut data = line.repeat((100 << 20) / line.len() + 1).into_bytes();
    data.truncate(100 << 20);
    std::fs::write(&file, &data).unwrap();
    let cmd = format!("stty raw -echo; exec cat '{}'", file.display());
    let cfg = RestoreConfig {
        durable: Some(Arc::clone(&h.jobs)), shell: None, resume_agents: false,
        argv_of: Some(Arc::new(move |_: &BlockSpec| Some(vec!["/bin/sh".into(), "-c".into(), cmd.clone()]))),
    };
    let mut best = f64::MAX;
    for round in 0..3 {
        let s = BlockSpec::new(BlockId::new(format!("blk-flood-{round}")), "term").with_cwd(dir.path().to_string_lossy());
        let t0 = Instant::now();
        let mut o = restore::open(&cfg, &s, SIZE, None).unwrap();
        assert!(o.job.is_some(), "flood runs as a durable job");
        let mut r = o.backend.take_reader().unwrap();
        let (mut n, mut buf) = (o.replay.len(), vec![0u8; 64 * 1024]);
        while n < data.len() { match r.read(&mut buf) { Ok(k @ 1..) => n += k, _ => break } }
        let secs = t0.elapsed().as_secs_f64();
        assert!(n >= data.len(), "read {n} of {} bytes", data.len());
        best = best.min(secs);
        if best < 1.0 { break; }
    }
    eprintln!("ZT_DURABLE_FLOOD_100MB_SECONDS={best:.3}");
    assert!(best < 1.0, "100 MB through the durable backend took {best:.3}s (best of 3)");
}

#[test]
fn budget_key_to_pty_overhead() {
    let h = Holder::start();
    let dir = tempfile::tempdir().unwrap();
    let cfg = RestoreConfig {
        durable: Some(Arc::clone(&h.jobs)), shell: None, resume_agents: false,
        argv_of: Some(Arc::new(|_: &BlockSpec| Some(vec!["/bin/sh".into(), "-c".into(), "stty raw -echo; exec cat >/dev/null".into()]))),
    };
    let s = BlockSpec::new(BlockId::new("blk-keys"), "term").with_cwd(dir.path().to_string_lossy());
    let mut o = restore::open(&cfg, &s, SIZE, None).unwrap();
    assert!(o.job.is_some());
    let mut w = o.backend.take_writer().unwrap();
    std::thread::sleep(Duration::from_millis(200));
    let mut samples = Vec::new();
    for i in 0..2000 {
        let t0 = Instant::now();
        w.write_all(b"x").unwrap();
        w.flush().unwrap();
        if i >= 200 { samples.push(t0.elapsed().as_secs_f64() * 1e3); }
    }
    let p = p95(samples);
    eprintln!("ZT_DURABLE_KEY_P95_MS={p:.4}");
    assert!(p < 0.5, "key-to-PTY overhead p95 {p:.4} ms");
}
EOF
ZT_BB_TEST_ARGS="--skip budget_" zt_blackbox trm_durable "$T/deps.toml" "$T/t.rs"
ZT_BB_TEST_ARGS="--nocapture" zt_blackbox trm_durable "$T/deps.toml" "$T/t.rs" --release budget_flood
ZT_BB_TEST_ARGS="--nocapture" zt_blackbox trm_durable "$T/deps.toml" "$T/t.rs" --release budget_key
# Restore never re-types anything from the PTY stream except the validated resume command.
if grep -nE 'Effect::Write\(' targets/term/crates/zenterm-term-view/src/session.rs targets/term/crates/zenterm-term-view/src/restore.rs | grep -v 'out.push(Effect::Write(bytes))' | grep -v '^\S*:[0-9]*:\s*//' | grep -v 'assert' ; then zt_fail "unexpected PTY write path in restore"; fi
zt_ok "only the resume command is typed"
# Secrets never logged: env values are not formatted into tracing calls.
if grep -nE 'tracing::[a-z]+!\(.*(value|\.set\b|v = %|v = \?)' targets/term/crates/zenterm-term-view/src/restore.rs targets/term/crates/zenterm-term-view/src/durable.rs; then zt_fail "env value in a log line"; fi
zt_ok "no env values in logs"
zt_validate_stack
echo "PASS gate_trm_durable"
