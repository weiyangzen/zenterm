#!/usr/bin/env bash
# TRM-001 oracle: zenterm-pty (audited FFI), zenterm-shell-integration (OSC 7/16162/133), zenterm-durable-job.
. "$(dirname "$0")/../lib/env.sh"; . verify/lib/blackbox.sh
CR="zenterm-pty zenterm-shell-integration zenterm-durable-job"
for c in $CR; do [ -f "targets/term/crates/$c/Cargo.toml" ] || zt_fail "missing crate $c"; done
zt_crate_checks $CR
zt_step "unsafe audit (pty allowlisted with SAFETY)" python3 verify/lib/unsafe_audit.py $CR
N=$(cargo test -p zenterm-durable-job reattach -- --list 2>/dev/null | grep -c ': test$' || true)
[ "$N" -ge 1 ] || zt_fail "zenterm-durable-job must ship a 'reattach' test (detach + reattach replays ring then streams live)"
zt_step "durable reattach test" cargo test -p zenterm-durable-job reattach
T="$(mktemp -d /tmp/zttrm.XXXX)"; trap 'rm -rf "$T"' EXIT
cat > "$T/deps.toml" <<'EOF'
zenterm-pty = { path = "@ROOT@/targets/term/crates/zenterm-pty" }
zenterm-shell-integration = { path = "@ROOT@/targets/term/crates/zenterm-shell-integration" }
tempfile = "3"
EOF
cat > "$T/t.rs" <<'EOF'
use std::io::{Read, Write};
use std::time::{Duration, Instant};
use zenterm_pty::*;
use zenterm_shell_integration::*;

fn read_until(r: &mut Box<dyn Read + Send>, needle: &str, secs: u64) -> String {
    let (tx, rx) = std::sync::mpsc::channel();
    let mut r2: Box<dyn Read + Send> = std::mem::replace(r, Box::new(std::io::empty()));
    std::thread::spawn(move || { let mut b = [0u8; 4096]; loop { match r2.read(&mut b) { Ok(0) | Err(_) => break, Ok(n) => { if tx.send(b[..n].to_vec()).is_err() { break; } } } } });
    let mut acc = Vec::new(); let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(secs) {
        if let Ok(c) = rx.recv_timeout(Duration::from_millis(50)) { acc.extend(c); if String::from_utf8_lossy(&acc).contains(needle) { break; } }
    }
    String::from_utf8_lossy(&acc).into_owned()
}
fn size() -> PtySize { PtySize { rows: 24, cols: 80, pixel_width: 0, pixel_height: 0 } }

#[test]
fn spawn_read_resize_cwd() {
    let d = tempfile::tempdir().unwrap();
    let cwd = d.path().canonicalize().unwrap();
    let mut p = Pty::spawn(&SpawnSpec { program: "/bin/sh".into(), args: vec!["-c".into(), "stty size; pwd; echo ZT_DONE; sleep 2".into()], cwd: cwd.clone(), env: vec![], env_remove: vec![], size: size() }).unwrap();
    let mut r = p.take_reader().unwrap();
    let out = read_until(&mut r, "ZT_DONE", 5);
    assert!(out.contains("24 80"), "pty size: {out}");
    assert!(out.contains(cwd.to_str().unwrap()), "cwd: {out}");
    assert!(p.pid() > 0);
    assert_eq!(process_cwd(p.pid()).map(|c| c.canonicalize().unwrap()), Some(cwd));
    p.resize(PtySize { rows: 40, cols: 120, pixel_width: 0, pixel_height: 0 }).unwrap();
    p.kill().unwrap();
}

#[test]
fn foreground_process_tracking() {
    let d = tempfile::tempdir().unwrap();
    let mut p = Pty::spawn(&SpawnSpec { program: "/bin/sh".into(), args: vec![], cwd: d.path().into(), env: vec![("PS1".into(), "$ ".into())], env_remove: vec![], size: size() }).unwrap();
    let mut w = p.take_writer().unwrap();
    w.write_all(b"exec sleep 3\n").unwrap();
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(p.foreground_name().as_deref(), Some("sleep"));
    p.kill().unwrap();
}

fn integrated(shell: ShellKind, prog: &str) -> String {
    let d = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let rt = d.path().join("rt"); std::fs::create_dir_all(&rt).unwrap();
    let l = prepare(shell, &rt).unwrap();
    let target = d.path().canonicalize().unwrap().join("with space");
    std::fs::create_dir_all(&target).unwrap();
    let mut env = l.env.clone(); env.push(("HOME".into(), home.path().to_string_lossy().into()));
    let mut p = Pty::spawn(&SpawnSpec { program: prog.into(), args: l.args.clone(), cwd: d.path().into(), env, env_remove: vec![], size: size() }).unwrap();
    let mut w = p.take_writer().unwrap();
    let mut r = p.take_reader().unwrap();
    std::thread::sleep(Duration::from_millis(600));
    w.write_all(cd_command(shell, target.to_str().unwrap()).as_bytes()).unwrap();
    w.write_all(b"false\r").unwrap();
    let out = read_until(&mut r, "exit;{\"code\":1", 8);
    let _ = p.kill();
    out
}
#[test]
fn zsh_emits_osc7_16162_133() {
    if !std::path::Path::new("/bin/zsh").exists() { return; }
    let out = integrated(ShellKind::Zsh, "/bin/zsh");
    assert!(out.contains("\x1b]7;file://"), "OSC 7 missing: {out:?}");
    assert!(out.contains("with%20space"), "OSC 7 path must be percent-encoded: {out:?}");
    assert!(out.contains("\x1b]16162;ready"), "OSC 16162 ready missing");
    assert!(out.contains("\x1b]16162;exit;{\"code\":1"), "OSC 16162 exit code missing");
    assert!(out.contains("\x1b]133;A"), "OSC 133 prompt mark missing");
}
#[test]
fn bash_emits_osc7_16162() {
    let bash = ["/opt/homebrew/bin/bash", "/bin/bash"].into_iter().find(|p| std::path::Path::new(p).exists()).unwrap();
    let out = integrated(ShellKind::Bash, bash);
    assert!(out.contains("\x1b]7;file://"), "OSC 7 missing: {out:?}");
    assert!(out.contains("\x1b]16162;ready"));
    assert!(out.contains("\x1b]16162;exit;{\"code\":1"));
}

#[test]
fn rc_files_are_0600_and_detection() {
    use std::os::unix::fs::PermissionsExt;
    let d = tempfile::tempdir().unwrap();
    prepare(ShellKind::Zsh, d.path()).unwrap();
    for e in walk(d.path()) { if e.is_file() { assert_eq!(std::fs::metadata(&e).unwrap().permissions().mode() & 0o077, 0, "{e:?} not owner-only"); } }
    assert!(matches!(detect_shell("/bin/zsh"), ShellKind::Zsh));
    assert!(matches!(detect_shell("/usr/local/bin/fish"), ShellKind::Fish));
    assert!(matches!(detect_shell("pwsh"), ShellKind::Pwsh));
    assert!(matches!(detect_shell("bash"), ShellKind::Bash));
    for k in [ShellKind::Zsh, ShellKind::Bash, ShellKind::Fish, ShellKind::Pwsh] { assert!(rc_file_text(k).contains("16162")); }
}
fn walk(p: &std::path::Path) -> Vec<std::path::PathBuf> { let mut v = vec![]; for e in std::fs::read_dir(p).unwrap() { let e = e.unwrap().path(); if e.is_dir() { v.extend(walk(&e)); } else { v.push(e); } } v }

#[test]
fn cd_command_resists_injection() {
    let d = tempfile::tempdir().unwrap();
    let pwn = d.path().join("PWNED");
    for name in ["a b", "x'; touch PWNED; '", "$(touch PWNED)", "`touch PWNED`", "-rf", "semi;colon", "new\nline", "back\\slash", "\u{4f60}\u{597d}"] {
        let dir = d.path().join(name);
        std::fs::create_dir_all(&dir).unwrap();
        let cmd = cd_command(ShellKind::Bash, dir.to_str().unwrap());
        let script = format!("cd {}; {}\npwd", d.path().display(), cmd.trim_end_matches(['\r', '\n']));
        let o = std::process::Command::new("/bin/sh").arg("-c").arg(&script).output().unwrap();
        assert!(!pwn.exists(), "injection via {name:?}");
        let got = String::from_utf8_lossy(&o.stdout);
        assert!(got.trim_end().ends_with(dir.file_name().unwrap().to_str().unwrap().trim_end()) || name.contains('\n'), "cd landed wrong for {name:?}: {got}");
    }
    assert!(!quote_arg(ShellKind::Fish, "a'b").is_empty());
    assert!(!quote_arg(ShellKind::Pwsh, "a'b").is_empty());
}
EOF
zt_blackbox trm_pty "$T/deps.toml" "$T/t.rs"
zt_validate_stack
echo "PASS gate_trm_pty"
