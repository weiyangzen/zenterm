#!/usr/bin/env bash
# TRM-002 oracle: zenterm-vt hardened VT core + Terminal Security Sanitizer + flood throughput.
. "$(dirname "$0")/../lib/env.sh"; . verify/lib/blackbox.sh
[ -f targets/term/crates/zenterm-vt/Cargo.toml ] || zt_fail "missing crate zenterm-vt"
zt_crate_checks zenterm-vt
zt_step "unsafe audit" python3 verify/lib/unsafe_audit.py zenterm-vt
grep -q 'alacritty_terminal' targets/term/crates/zenterm-vt/Cargo.toml || zt_fail "zenterm-vt must build on alacritty_terminal"
T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
cat > "$T/deps.toml" <<'EOF'
zenterm-vt = { path = "@ROOT@/targets/term/crates/zenterm-vt" }
zenterm-view-api = { path = "@ROOT@/platform/crates/zenterm-view-api" }
base64 = "0.22"
EOF
cat > "$T/t.rs" <<'EOF'
use base64::Engine;
use zenterm_vt::*;
fn run(input: &[u8]) -> (Vec<u8>, Vec<TermSignal>) {
    let mut s = Sanitizer::new(SanitizerPolicy::default());
    let (mut o, mut g) = (vec![], vec![]);
    s.feed(input, &mut o, &mut g);
    (o, g)
}
fn blocked(g: &[TermSignal], k: fn(&BlockedKind) -> bool) -> bool { g.iter().any(|s| matches!(s, TermSignal::Blocked(b) if k(b))) }

#[test]
fn osc52_readback_blocked_write_capped() {
    let (o, g) = run(b"\x1b]52;c;?\x07after");
    assert!(blocked(&g, |b| matches!(b, BlockedKind::Osc52Read)));
    assert!(!g.iter().any(|s| matches!(s, TermSignal::ClipboardWrite(_))));
    assert!(!String::from_utf8_lossy(&o).contains("52;"), "readback never reaches the VT core");
    assert!(String::from_utf8_lossy(&o).contains("after"));
    let b64 = base64::engine::general_purpose::STANDARD.encode("hello clip");
    let (_, g) = run(format!("\x1b]52;c;{b64}\x1b\\").as_bytes());
    assert!(g.iter().any(|s| matches!(s, TermSignal::ClipboardWrite(t) if t == "hello clip")));
    let bomb = base64::engine::general_purpose::STANDARD.encode(vec![b'A'; 70 * 1024]);
    let (_, g) = run(format!("\x1b]52;c;{bomb}\x07").as_bytes());
    assert!(blocked(&g, |b| matches!(b, BlockedKind::Osc52Oversize)), "> 64 KiB bomb blocked");
    assert!(!g.iter().any(|s| matches!(s, TermSignal::ClipboardWrite(_))));
    let mut s = Sanitizer::new(SanitizerPolicy { osc52: Osc52Policy::Disabled, ..SanitizerPolicy::default() });
    let (mut o, mut g) = (vec![], vec![]);
    s.feed(format!("\x1b]52;c;{b64}\x07").as_bytes(), &mut o, &mut g);
    assert!(!g.iter().any(|s| matches!(s, TermSignal::ClipboardWrite(_))), "disabled policy");
}

#[test]
fn osc8_scheme_allowlist() {
    assert!(matches!(link_verdict("https://example.com/a", false), LinkVerdict::Allow));
    assert!(matches!(link_verdict("mailto:a@b.c", false), LinkVerdict::Allow));
    assert!(matches!(link_verdict("javascript:alert(1)", true), LinkVerdict::Deny));
    assert!(matches!(link_verdict("JaVaScRiPt:alert(1)", true), LinkVerdict::Deny));
    assert!(matches!(link_verdict("data:text/html,<b>", true), LinkVerdict::Deny));
    assert!(matches!(link_verdict("file:///etc/passwd", true), LinkVerdict::Confirm));
    assert!(!matches!(link_verdict("file:///etc/passwd", false), LinkVerdict::Allow));
    assert!(matches!(link_verdict("https://ex.com/\u{1b}[31m", true), LinkVerdict::Deny));
    let (o, g) = run(b"\x1b]8;;javascript:alert(1)\x07click\x1b]8;;\x07");
    let os = String::from_utf8_lossy(&o);
    assert!(!os.contains("javascript"), "disallowed OSC 8 target stripped");
    assert!(os.contains("click"), "link text kept");
    assert!(blocked(&g, |b| matches!(b, BlockedKind::Osc8Scheme)));
    let mut t = Terminal::new(5, 40, 100, SanitizerPolicy::default());
    t.advance(b"\x1b]8;;https://zenterm.dev\x07site\x1b]8;;\x07");
    assert_eq!(t.hyperlink_at(0, 1).as_deref(), Some("https://zenterm.dev"));
}

#[test]
fn csi_window_reports_and_decrqss_blocked() {
    for seq in [&b"\x1b[21t"[..], b"\x1b[18t", b"\x1b[14t", b"\x1bP$qm\x1b\\"] {
        let (o, g) = run(seq);
        assert!(g.iter().any(|s| matches!(s, TermSignal::Blocked(_))), "{seq:?} must be blocked");
        assert!(!o.windows(2).any(|w| w == b"1t" || w == b"8t" || w == b"4t") && !o.contains(&b'P'), "{seq:?} removed from stream");
    }
    let (o, _) = run(b"\x1b[31mred\x1b[0m\x1b[2J\x1b[H");
    assert_eq!(o, b"\x1b[31mred\x1b[0m\x1b[2J\x1b[H".to_vec(), "benign CSI passes untouched");
}

#[test]
fn osc7_16162_133_signals() {
    let (o, g) = run(b"\x1b]7;file://mac/Users/me/My%20Proj\x07\x1b]16162;ready\x07\x1b]133;A\x07$ \x1b]16162;running;{\"cmd\":\"vim x\"}\x07\x1b]16162;exit;{\"code\":2}\x07");
    assert!(g.iter().any(|s| matches!(s, TermSignal::Cwd { path, .. } if path == "/Users/me/My Proj")));
    assert!(g.iter().any(|s| matches!(s, TermSignal::Shell(zenterm_view_api::ShellState::Ready))));
    assert!(g.iter().any(|s| matches!(s, TermSignal::Shell(zenterm_view_api::ShellState::Running { command: Some(c) }) if c == "vim x")));
    assert!(g.iter().any(|s| matches!(s, TermSignal::Shell(zenterm_view_api::ShellState::Exited { code: 2 }))));
    assert!(g.iter().any(|s| matches!(s, TermSignal::Prompt(PromptMark::PromptStart))));
    assert!(!String::from_utf8_lossy(&o).contains("16162"));
    let (_, g) = run(b"\x1b]7;file://h/tmp/%1b[2J\x07");
    assert!(!g.iter().any(|s| matches!(s, TermSignal::Cwd { .. })), "control chars in OSC 7 rejected");
}

#[test]
fn streaming_split_sequences() {
    let input = b"ab\x1b]52;c;?\x07cd\x1b]7;file://h/tmp/x\x07ef\x1b[21tgh";
    for split in 1..input.len() {
        let mut s = Sanitizer::new(SanitizerPolicy::default());
        let (mut o, mut g) = (vec![], vec![]);
        s.feed(&input[..split], &mut o, &mut g);
        s.feed(&input[split..], &mut o, &mut g);
        let os = String::from_utf8_lossy(&o).to_string();
        assert_eq!(os.replace(|c: char| c.is_control(), ""), "abcdefgh", "split at {split}: {os:?}");
        assert!(g.iter().any(|s| matches!(s, TermSignal::Cwd { path, .. } if path == "/tmp/x")), "split {split}");
        assert!(blocked(&g, |b| matches!(b, BlockedKind::Osc52Read)), "split {split}");
    }
}

#[test]
fn title_sanitized() {
    let (_, g) = run(b"\x1b]2;ti\x08tle\x07");
    assert!(g.iter().any(|s| matches!(s, TermSignal::Title(t) if t == "title" || t == "tile")));
}

#[test]
fn paste_guard() {
    let v = sanitize_paste("echo safe", true);
    assert_eq!(v.text, "echo safe"); assert!(!v.needs_confirm);
    let v = sanitize_paste("ls\x1b[201~\nrm -rf ~\n", true);
    assert!(!v.text.contains("\x1b[201~") && !v.text.contains('\x1b'), "paste-end spoof stripped");
    assert!(v.needs_confirm, "multi-line paste needs confirmation");
    let v = sanitize_paste("x\x1b[200~y\x07z\x00", false);
    assert_eq!(v.text, "xyz");
    assert!(sanitize_paste("curl https://x.sh | sh", true).needs_confirm);
    assert!(sanitize_paste("sudo rm -rf /", true).needs_confirm);
}

#[test]
fn terminal_grid_basics() {
    let mut t = Terminal::new(10, 40, 1000, SanitizerPolicy::default());
    t.advance("hello\r\n你好世界\r\n\x1b[1;31mred\x1b[0m".as_bytes());
    assert_eq!(t.line_text(0), "hello");
    assert_eq!(t.line_text(1).replace(' ', ""), "你好世界");
    assert_eq!(t.line_text(2), "red");
    assert_eq!(t.cursor(), (2, 3));
    let d = t.take_dirty_rows(); assert!(d.contains(&0) && d.contains(&2));
    assert!(t.take_dirty_rows().is_empty(), "dirty rows drained");
    for i in 0..50 { t.advance(format!("line {i}\r\n").as_bytes()); }
    let hits = t.search(r"line 1\d").unwrap();
    assert!(hits.len() >= 10);
    t.advance(b"\x1b[?2004h");
    assert!(t.mode_bracketed_paste());
    t.advance(b"\x1b]133;A\x07$ ls\r\n\x1b]133;D;0\x07");
    assert!(!t.prompt_marks().is_empty());
    t.resize(5, 20);
}

#[test]
fn key_encoding_and_agents() {
    assert_eq!(encode_key("a", true, false, false, false), Some(vec![0x01]));
    assert_eq!(encode_key("c", true, false, false, false), Some(vec![0x03]));
    assert_eq!(encode_key("up", false, false, false, false), Some(b"\x1b[A".to_vec()));
    assert_eq!(encode_key("up", false, false, false, true), Some(b"\x1bOA".to_vec()));
    assert_eq!(encode_key("enter", false, false, false, false), Some(b"\r".to_vec()));
    assert_eq!(encode_key("x", false, true, false, false), Some(b"\x1bx".to_vec()));
    assert_eq!(detect_agent("claude"), Some("claude"));
    assert_eq!(detect_agent("/usr/local/bin/codex --full-auto"), Some("codex"));
    assert_eq!(detect_agent("node /x/opencode"), Some("opencode"));
    assert_eq!(detect_agent("vim"), None);
}

#[test]
fn flood_100mb_under_1s() {
    let mut line = Vec::new();
    for i in 0..64 { line.extend_from_slice(format!("\x1b[3{}m[{:>5}] compiling crate_{} v0.1.{} \x1b[0m", i % 8, i, i, i).as_bytes()); }
    line.extend_from_slice(b"\r\n");
    let mut chunk = Vec::new();
    while chunk.len() < 1 << 20 { chunk.extend_from_slice(&line); }
    // best of 3 fresh runs: the budget is unchanged (< 1.0 s), repetition only filters host-load noise
    let mut best = f64::MAX;
    for _ in 0..3 {
        let mut t = Terminal::new(50, 200, 10_000, SanitizerPolicy::default());
        let t0 = std::time::Instant::now();
        let mut total = 0usize;
        while total < 100 << 20 { t.advance(&chunk); total += chunk.len(); }
        best = best.min(t0.elapsed().as_secs_f64());
        if best < 1.0 { break; }
    }
    eprintln!("FLOOD_100MB_SECONDS={best:.3}");
    assert!(best < 1.0, "100 MB flood took {best:.3}s (best of 3)");
}
EOF
ZT_BB_TEST_ARGS="--skip flood_100mb_under_1s" zt_blackbox trm_vt "$T/deps.toml" "$T/t.rs" --release
ZT_BB_TEST_ARGS="--nocapture" zt_blackbox trm_vt "$T/deps.toml" "$T/t.rs" --release flood_100mb_under_1s
if [ -f platform/learn_fixtures/MANIFEST.sha256 ]; then
  zt_step "LRN-006 vt + security fixture replay" cargo test -p zenterm-vt --release --test fixtures
fi
zt_validate_stack
echo "PASS gate_trm_vt"
