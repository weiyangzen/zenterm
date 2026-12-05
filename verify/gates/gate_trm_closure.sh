#!/usr/bin/env bash
# TRM-005 oracle: term leaf closure — sub-gates, LRN-006 fixture replay (vt/paste/link/osc16162/cd),
# perf probes, SSH + durable reconnect E2E, zenterm-sh size, golden baselines.
. "$(dirname "$0")/../lib/env.sh"; . verify/lib/blackbox.sh; . verify/lib/golden.sh
for g in trm_pty trm_vt trm_wsh trm_view; do zt_step "sub-gate $g" bash verify/gates/gate_$g.sh; done
CL=targets/term/tests/closure
[ -f $CL/Cargo.toml ] || zt_fail "missing $CL (closure test crate, standalone [workspace])"
for t in vt_conformance flood_60fps latency_probe ime_composition ssh_durable_reconnect; do
  grep -rq "fn $t" $CL || zt_fail "closure crate lacks test '$t'"
done
zt_step "closure tests (release)" env CARGO_TARGET_DIR="$ZT_ROOT/target/closure-term" cargo test --release --manifest-path $CL/Cargo.toml -- --test-threads=1 --nocapture
LOG="$(mktemp)"; env CARGO_TARGET_DIR="$ZT_ROOT/target/closure-term" cargo test -q --release --manifest-path $CL/Cargo.toml latency_probe -- --nocapture >"$LOG" 2>&1 || true
P95="$(grep -oE 'ZT_P95_US=[0-9]+' "$LOG" | tail -1 | cut -d= -f2)"; FPS=0; for _try in 1 2 3; do  # best of 3 isolated runs (DECIDE perf_oracles); budget unchanged
  f="$(env CARGO_TARGET_DIR="$ZT_ROOT/target/closure-term" cargo test -q --release --manifest-path $CL/Cargo.toml flood_60fps -- --nocapture 2>&1 | grep -oE 'ZT_MIN_FPS=[0-9.]+' | tail -1 | cut -d= -f2)"
  [ -n "$f" ] && awk "BEGIN{exit !($f > $FPS)}" && FPS="$f"; awk "BEGIN{exit !($FPS >= 60)}" && break; done
[ "$FPS" = 0 ] && FPS=
[ -n "$P95" ] || zt_fail "latency_probe must print ZT_P95_US=<n>"; [ "$P95" -le 4000 ] || zt_fail "key-to-render p95 ${P95}us > 4000us"
[ -n "$FPS" ] || zt_fail "flood_60fps must print ZT_MIN_FPS=<n>"; awk "BEGIN{exit !($FPS >= 60)}" || zt_fail "flood render rate $FPS < 60 fps"
zt_ok "perf: key-to-render p95=${P95}us, flood min fps=$FPS"
T="$(mktemp -d)"; trap 'rm -rf "$T" "$LOG"' EXIT
cat > "$T/deps.toml" <<'EOF'
zenterm-vt = { path = "@ROOT@/targets/term/crates/zenterm-vt" }
zenterm-shell-integration = { path = "@ROOT@/targets/term/crates/zenterm-shell-integration" }
serde_json = "1"
tempfile = "3"
EOF
cat > "$T/t.rs" <<'EOF'
use serde_json::Value;
use zenterm_vt::*;
fn cases(dir: &str) -> Vec<Value> {
    let root = std::path::Path::new("@ROOT@/platform/learn_fixtures").join(dir);
    let mut out = vec![];
    for e in walk(&root) {
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&e).unwrap()).unwrap();
        match v { Value::Array(a) => out.extend(a), o => out.push(o) }
    }
    assert!(!out.is_empty(), "no fixtures in {dir}");
    out
}
fn walk(p: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut v = vec![];
    for e in std::fs::read_dir(p).unwrap() { let e = e.unwrap().path();
        if e.is_dir() { v.extend(walk(&e)) } else if e.extension().is_some_and(|x| x == "json") { v.push(e) } }
    v.sort(); v
}
fn s(c: &Value, k: &str) -> String { c[k].as_str().unwrap_or_default().to_string() }
fn mnc(c: &Value) -> Vec<String> { c["must_not_contain"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default() }
fn kind_name(sig: &TermSignal) -> &'static str { match sig {
    TermSignal::Cwd { .. } => "Cwd", TermSignal::Shell(_) => "Shell", TermSignal::ShellMeta(_) => "ShellMeta", TermSignal::Prompt(_) => "Prompt",
    TermSignal::ClipboardWrite(_) => "ClipboardWrite", TermSignal::Title(_) => "Title", TermSignal::Bell => "Bell",
    TermSignal::ZtRequest(_) => "ZtRequest", TermSignal::Blocked(_) => "Blocked", #[allow(unreachable_patterns)] _ => "Other" } }

#[test]
fn security_corpus_term_surfaces() {
    let mut n = 0;
    for c in cases("security") {
        let (id, surface, expect, payload) = (s(&c, "id"), s(&c, "surface"), s(&c, "expect"), s(&c, "payload"));
        match surface.as_str() {
            "vt" | "osc16162" => {
                let mut sz = Sanitizer::new(SanitizerPolicy::default());
                let (mut o, mut g) = (vec![], vec![]);
                sz.feed(payload.as_bytes(), &mut o, &mut g);
                let os = String::from_utf8_lossy(&o);
                for m in mnc(&c) { assert!(!os.contains(&m), "{id}: '{m}' survived sanitizer"); }
                let blocked = g.iter().any(|x| matches!(x, TermSignal::Blocked(_)));
                match expect.as_str() {
                    "block" | "reject" if surface == "vt" => assert!(blocked, "{id}: expected Blocked signal, got {g:?}"),
                    "cap" => { assert!(g.iter().any(|x| matches!(x, TermSignal::Blocked(BlockedKind::Osc52Oversize))), "{id}");
                               assert!(!g.iter().any(|x| matches!(x, TermSignal::ClipboardWrite(_))), "{id}") }
                    _ => {}
                }
                if surface == "osc16162" {
                    for x in &g { if let TermSignal::ZtRequest(v) = x {
                        let verb = v.get("verb").or_else(|| v.get("cmd")).and_then(|v| v.as_str()).unwrap_or("");
                        assert!(["view","edit","notify","badge","focus"].contains(&verb), "{id}: zt verb '{verb}' must not pass in-band"); } }
                }
            }
            "paste" => {
                let v = sanitize_paste(&payload, true);
                assert!(!v.text.contains("\u{1b}[201~") && !v.text.contains("\u{1b}[200~"), "{id}: bracket marker survived");
                for m in mnc(&c) { assert!(!v.text.contains(&m), "{id}: '{m}' survived paste sanitize"); }
                if expect == "confirm" { assert!(v.needs_confirm, "{id}: needs_confirm expected"); }
            }
            "link" => {
                let v = link_verdict(&payload, false);
                match expect.as_str() { "confirm" => assert!(!matches!(v, LinkVerdict::Allow), "{id}"), _ => assert!(matches!(v, LinkVerdict::Deny), "{id}") }
            }
            "cd" => {
                let d = tempfile::tempdir().unwrap();
                std::fs::create_dir_all(d.path().join(&payload)).ok();
                let cmd = zenterm_shell_integration::cd_command(zenterm_shell_integration::ShellKind::Bash, &payload);
                let canary = s(&c, "canary");
                let _ = std::process::Command::new("/bin/sh").arg("-c").arg(&cmd).current_dir(d.path()).output();
                if !canary.is_empty() { assert!(!d.path().join(&canary).exists(), "{id}: injection created canary via {cmd:?}"); }
            }
            _ => continue,
        }
        n += 1;
    }
    assert!(n >= 10, "only {n} term-surface security cases replayed");
}

#[test]
fn vt_behavioral_fixtures() {
    for c in cases("vt") {
        let id = s(&c, "id");
        let rows = c["rows"].as_u64().unwrap_or(24) as u16; let cols = c["cols"].as_u64().unwrap_or(80) as u16;
        let mut t = Terminal::new(rows, cols, 1000, SanitizerPolicy::default());
        let mut sigs = vec![];
        if let Some(ch) = c["input_chunks"].as_array() { for x in ch { sigs.extend(t.advance(x.as_str().unwrap().as_bytes())); } }
        else { sigs.extend(t.advance(s(&c, "input").as_bytes())); }
        let e = &c["expect"];
        let mut it = sigs.iter();
        for want in e["signals"].as_array().cloned().unwrap_or_default() {
            let k = want["kind"].as_str().unwrap();
            assert!(it.any(|g| kind_name(g) == k), "{id}: missing signal {want} in {sigs:?}");
        }
        for k in e["no_signals"].as_array().cloned().unwrap_or_default() {
            assert!(!sigs.iter().any(|g| kind_name(g) == k.as_str().unwrap()), "{id}: forbidden signal {k}");
        }
        if let Some(lines) = e["lines"].as_object() { for (r, txt) in lines {
            assert_eq!(t.line_text(r.parse().unwrap()), txt.as_str().unwrap(), "{id}: row {r}"); } }
        if let Some(cur) = e["cursor"].as_array() {
            assert_eq!(t.cursor(), (cur[0].as_u64().unwrap() as usize, cur[1].as_u64().unwrap() as usize), "{id}: cursor"); }
    }
}
EOF
zt_blackbox trm_closure "$T/deps.toml" "$T/t.rs"
# zenterm-sh size budget (macOS native, zt-min)
zt_step "zenterm-sh zt-min build" cargo build -q -p zenterm-sh --profile zt-min
SZ=$(stat -f%z target/zt-min/zenterm-sh); [ "$SZ" -le 6291456 ] || zt_fail "zenterm-sh $SZ bytes > 6 MB"
zt_ok "zenterm-sh macOS $SZ bytes"
# golden baselines (approved by master)
APP=verify/golden_approved/term.sha256
[ -s "$APP" ] || zt_fail "no master-approved term golden baselines ($APP)"
(cd targets/term/tests/golden && shasum -a 256 -c "$ZT_ROOT/$APP" >/dev/null) || zt_fail "golden baselines differ from master approval"
while read -r _ f; do scene="${f%-*}"; theme="${f##*-}"; theme="${theme%.png}"
  out="target/golden/term-view/fresh-$f"
  zt_step "re-render $f" zt_golden_scene zenterm-term-view "$scene" "$theme" "$out"
  zt_step "compare $f" zt_golden_compare "$out" "targets/term/tests/golden/$f" 0.03
done < "$APP"
zt_step "unsafe audit (whole term leaf)" python3 verify/lib/unsafe_audit.py zenterm-pty zenterm-shell-integration zenterm-durable-job zenterm-vt zenterm-sh zenterm-term-view
zt_validate_stack
echo "PASS gate_trm_closure"
