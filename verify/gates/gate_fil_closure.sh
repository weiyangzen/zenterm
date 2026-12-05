#!/usr/bin/env bash
# FIL-004 oracle: files leaf closure — sub-gates, E2E closure suite (mock HotCwdBus + loopback SSH/SFTP),
# LRN-006 vfs/markdown/svg corpus replay, 50k-row scroll rate, golden baselines.
. "$(dirname "$0")/../lib/env.sh"; . verify/lib/blackbox.sh; . verify/lib/golden.sh
for g in fil_hot_cwd_model fil_preview fil_view; do zt_step "sub-gate $g" bash verify/gates/gate_$g.sh; done
CL=targets/files/tests/closure
[ -f $CL/Cargo.toml ] || zt_fail "missing $CL (closure test crate, standalone [workspace])"
for t in never_starts_at_home_when_context_exists hot_cd_sync_local_100ms hot_cd_sync_ssh_250ms local_ssh_focus_hop zero_focus_steal preview_autopin_survives_cd_and_resync big_dir_scroll_60fps busy_pty_cd_refused; do
  grep -rq "fn $t" $CL || zt_fail "closure crate lacks test '$t'"
done
grep -rqE 'russh::server|russh_sftp::server' $CL || zt_fail "SSH E2E must use a loopback in-process russh/SFTP server"
LOG="$(mktemp)"
env CARGO_TARGET_DIR="$ZT_ROOT/target/closure-files" cargo test --release --manifest-path $CL/Cargo.toml -- --test-threads=1 --nocapture >"$LOG" 2>&1 || { tail -40 "$LOG"; zt_fail "closure tests"; }
zt_ok "closure tests"
FPS="$(grep -oE 'ZT_MIN_FPS=[0-9.]+' "$LOG" | tail -1 | cut -d= -f2)"
[ -n "$FPS" ] || zt_fail "big_dir_scroll_60fps must print ZT_MIN_FPS=<n>"; awk "BEGIN{exit !($FPS >= 60)}" || zt_fail "50k scroll $FPS < 60 fps"
for k in LOCAL SSH; do v="$(grep -oE "ZT_SYNC_${k}_MS=[0-9.]+" "$LOG" | tail -1 | cut -d= -f2)"; [ -n "$v" ] || zt_fail "missing ZT_SYNC_${k}_MS"; done
L="$(grep -oE 'ZT_SYNC_LOCAL_MS=[0-9.]+' "$LOG" | tail -1 | cut -d= -f2)"; S="$(grep -oE 'ZT_SYNC_SSH_MS=[0-9.]+' "$LOG" | tail -1 | cut -d= -f2)"
awk "BEGIN{exit !($L <= 100 && $S <= 250)}" || zt_fail "hot-CWD sync local=${L}ms ssh=${S}ms over budget"
zt_ok "perf: scroll min fps=$FPS, sync local=${L}ms ssh=${S}ms"
T="$(mktemp -d)"; trap 'rm -rf "$T" "$LOG"' EXIT
cat > "$T/deps.toml" <<'EOF'
zenterm-fs = { path = "@ROOT@/platform/crates/zenterm-fs" }
zenterm-file-preview = { path = "@ROOT@/targets/files/crates/zenterm-file-preview" }
serde_json = "1"
tempfile = "3"
EOF
cat > "$T/t.rs" <<'EOF'
use serde_json::Value;
use zenterm_file_preview::*;
fn corpus() -> Vec<Value> {
    fn walk(p: &std::path::Path, v: &mut Vec<Value>) {
        for e in std::fs::read_dir(p).unwrap() { let e = e.unwrap().path();
            if e.is_dir() { walk(&e, v) } else if e.extension().is_some_and(|x| x == "json") {
                match serde_json::from_str(&std::fs::read_to_string(&e).unwrap()).unwrap() { Value::Array(a) => v.extend(a), o => v.push(o) } } }
    }
    let mut v = vec![]; walk(std::path::Path::new("@ROOT@/platform/learn_fixtures/security"), &mut v); v
}
fn safe_scheme(u: &str) -> bool { let l = u.trim().to_ascii_lowercase(); !l.contains(':') || l.starts_with("http://") || l.starts_with("https://") || l.starts_with("mailto:") }
fn check_spans(id: &str, sp: &[MdSpan]) { for s in sp { match s {
    MdSpan::Link { url, allowed, text } => { if *allowed { assert!(safe_scheme(url), "{id}: unsafe link allowed {url}"); } check_spans(id, text) }
    MdSpan::Emph(x) | MdSpan::Strong(x) => check_spans(id, x),
    _ => {} } } }
fn check_blocks(id: &str, b: &[MdBlock]) { for x in b { match x {
    MdBlock::Heading { text, .. } | MdBlock::Paragraph(text) => check_spans(id, text),
    MdBlock::List { items, .. } => for i in items { check_blocks(id, i) },
    MdBlock::Quote(q) => check_blocks(id, q),
    MdBlock::Table { head, rows } => { for c in head { check_spans(id, c) } for r in rows { for c in r { check_spans(id, c) } } }
    _ => {} } } }
#[test]
fn vfs_markdown_svg_corpus() {
    let (mut nv, mut nm, mut ns) = (0, 0, 0);
    for c in corpus() {
        let id = c["id"].as_str().unwrap().to_string(); let p = c["payload"].as_str().unwrap_or_default().to_string();
        match c["surface"].as_str().unwrap_or("") {
            "vfs" => {
                let d = tempfile::tempdir().unwrap(); let root = d.path().join("root"); std::fs::create_dir_all(&root).unwrap();
                std::fs::write(d.path().join("secret.txt"), "TOPSECRET").unwrap();
                if let Some(fs) = c["setup"]["files"].as_array() { for f in fs { let f = root.join(f.as_str().unwrap()); std::fs::create_dir_all(f.parent().unwrap()).unwrap(); std::fs::write(f, "x").unwrap(); } }
                if let Some(ls) = c["setup"]["symlinks"].as_array() { for l in ls {
                    let tgt = l["target"].as_str().unwrap().replace("@OUTSIDE@", d.path().to_str().unwrap());
                    std::os::unix::fs::symlink(tgt, root.join(l["name"].as_str().unwrap())).unwrap(); } }
                let root = std::fs::canonicalize(&root).unwrap();
                assert!(zenterm_fs::safe_join(&root, &p).is_err(), "{id}: safe_join accepted {p:?}");
                let vfs = zenterm_fs::LocalVfs::contained(&root).unwrap();
                use zenterm_fs::Vfs;
                let r = vfs.read_file(&root.join(&p).to_string_lossy(), 1 << 20);
                if let Ok(bytes) = r { assert!(!String::from_utf8_lossy(&bytes).contains("TOPSECRET"), "{id}: escaped root"); panic!("{id}: contained read succeeded for {p:?}"); }
                nv += 1;
            }
            "markdown" => { let doc = render_markdown(&p); check_blocks(&id, &doc.blocks); nm += 1; }
            "svg" => {
                let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap(); l.set_nonblocking(true).unwrap();
                let svg = p.replace("@PORT@", &l.local_addr().unwrap().port().to_string());
                let _ = render_svg(svg.as_bytes(), 512);
                std::thread::sleep(std::time::Duration::from_millis(200));
                assert!(l.accept().is_err(), "{id}: SVG renderer made a network connection");
                ns += 1;
            }
            _ => {}
        }
    }
    assert!(nv >= 2 && nm >= 2 && ns >= 1, "corpus coverage vfs={nv} md={nm} svg={ns}");
}
EOF
zt_blackbox fil_closure "$T/deps.toml" "$T/t.rs"
APP=verify/golden_approved/files.sha256
[ -s "$APP" ] || zt_fail "no master-approved files golden baselines ($APP)"
(cd targets/files/tests/golden && shasum -a 256 -c "$ZT_ROOT/$APP" >/dev/null) || zt_fail "golden baselines differ from master approval"
while read -r _ f; do scene="${f%-*}"; theme="${f##*-}"; theme="${theme%.png}"
  out="target/golden/files-view/fresh-$f"
  zt_step "re-render $f" zt_golden_scene zenterm-files-view "$scene" "$theme" "$out"
  zt_step "compare $f" zt_golden_compare "$out" "targets/files/tests/golden/$f" 0.03
done < "$APP"
zt_step "unsafe audit (whole files leaf)" python3 verify/lib/unsafe_audit.py zenterm-files-model zenterm-file-preview zenterm-files-view zenterm-side-widgets
zt_validate_stack
echo "PASS gate_fil_closure"
