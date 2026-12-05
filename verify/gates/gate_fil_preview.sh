#!/usr/bin/env bash
# FIL-002 oracle: zenterm-file-preview zero-script preview & quick-edit.
. "$(dirname "$0")/../lib/env.sh"; . verify/lib/blackbox.sh
[ -f targets/files/crates/zenterm-file-preview/Cargo.toml ] || zt_fail "missing crate"
zt_crate_checks zenterm-file-preview
zt_step "unsafe audit" python3 verify/lib/unsafe_audit.py zenterm-file-preview
TREE="$(cargo tree -p zenterm-file-preview -e normal --prefix none)"
for bad in reqwest ureq hyper wry webkit2gtk deno_core boa_engine quickjs; do echo "$TREE" | grep -qE "^$bad v" && zt_fail "preview links $bad (network/JS)"; done
zt_ok "no network/JS engines in preview tree"
T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
cat > "$T/deps.toml" <<'EOF'
zenterm-file-preview = { path = "@ROOT@/targets/files/crates/zenterm-file-preview" }
zenterm-fs = { path = "@ROOT@/platform/crates/zenterm-fs" }
tempfile = "3"
EOF
cat > "$T/t.rs" <<'EOF'
use std::sync::Arc;
use zenterm_file_preview::*;
use zenterm_fs::*;
fn spans_text(s: &[MdSpan]) -> String { s.iter().map(|x| match x { MdSpan::Text(t) | MdSpan::Code(t) => t.clone(), MdSpan::Emph(v) | MdSpan::Strong(v) => spans_text(v), MdSpan::Link { text, .. } => spans_text(text), MdSpan::Image { alt, .. } => alt.clone() }).collect() }
fn all_links(b: &[MdBlock], out: &mut Vec<(String, bool)>) {
    fn sp(s: &[MdSpan], out: &mut Vec<(String, bool)>) { for x in s { match x { MdSpan::Link { url, allowed, text } => { out.push((url.clone(), *allowed)); sp(text, out) } MdSpan::Emph(v) | MdSpan::Strong(v) => sp(v, out), _ => {} } } }
    for x in b { match x { MdBlock::Heading { text, .. } | MdBlock::Paragraph(text) => sp(text, out), MdBlock::List { items, .. } => for i in items { all_links(i, out) }, MdBlock::Quote(v) => all_links(v, out), MdBlock::Table { head, rows } => { for c in head { sp(c, out) } for r in rows { for c in r { sp(c, out) } } }, _ => {} } }
}
#[test]
fn markdown_has_no_html_execution() {
    let doc = render_markdown("# Title\n\nhello <script>alert(1)</script> <img src=x onerror=alert(2)>\n\n<iframe src='https://evil'></iframe>\n\n[a](javascript:alert(3)) [b](https://ok.dev) [c](data:text/html;base64,AAA)\n\n```rust\nfn main() {}\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n");
    assert_eq!(doc.toc.first().map(|t| t.1.as_str()), Some("Title"));
    let dbg = format!("{doc:?}");
    assert!(!dbg.contains("Html"), "no raw-HTML node types");
    let mut links = vec![]; all_links(&doc.blocks, &mut links);
    assert!(links.iter().any(|(u, a)| u.starts_with("javascript:") && !a));
    assert!(links.iter().any(|(u, a)| u.starts_with("data:") && !a));
    assert!(links.iter().any(|(u, a)| u == "https://ok.dev" && *a));
    assert!(doc.blocks.iter().any(|b| matches!(b, MdBlock::Code { lang: Some(l), .. } if l == "rust")));
    assert!(doc.blocks.iter().any(|b| matches!(b, MdBlock::Table { .. })));
    for b in &doc.blocks { if let MdBlock::Paragraph(s) = b { let t = spans_text(s); assert!(!t.contains("onerror=") || t.contains("<img"), "html must be inert text or dropped"); } }
}
#[test]
fn classify_and_limits() {
    assert!(matches!(classify("a.rs", b"fn main(){}", 11), PreviewKind::Code { .. }));
    assert!(matches!(classify("README.md", b"# x", 3), PreviewKind::Markdown));
    assert!(matches!(classify("d.csv", b"a,b\n1,2", 7), PreviewKind::Csv));
    assert!(matches!(classify("p.png", b"\x89PNG\r\n\x1a\n", 100), PreviewKind::Image));
    assert!(matches!(classify("i.svg", b"<svg", 4), PreviewKind::Svg));
    assert!(matches!(classify("b.bin", b"\x00\x01\x02\x03\xff", 5), PreviewKind::Binary));
    assert!(matches!(classify("huge.log", b"x", 11 * 1024 * 1024), PreviewKind::TooLarge));
    assert!(supported_languages().len() >= 25);
    let hl = highlight("rust", "fn main() { let x = 1; }");
    assert!(!hl.is_empty());
    let t = parse_csv(b"name,size\nzenterm,1\n\"q,uoted\",2\n", 1 << 20);
    assert_eq!(t.headers, vec!["name", "size"]); assert_eq!(t.rows[1][0], "q,uoted");
    assert!(parse_csv(&vec![b'a'; 3 << 20], 1 << 20).truncated);
    assert!(!hex_dump(b"\x00\x01abc", 4).is_empty());
}
#[test]
fn svg_never_fetches_external() {
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="10" height="10"><image xlink:href="https://evil.example/track.png" width="10" height="10"/><image href="file:///etc/passwd" width="5" height="5"/><rect width="10" height="10" fill="red"/></svg>"#;
    let img = render_svg(svg, 64).unwrap();
    assert!(img.width > 0 && img.rgba.len() == (img.width * img.height * 4) as usize);
    assert!(render_svg(b"<svg><script>alert(1)</script></svg>", 64).map(|i| i.width).unwrap_or(1) > 0);
}
#[test]
fn quick_edit_atomic_conflict_readonly() {
    use std::os::unix::fs::PermissionsExt;
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("a.txt"); std::fs::write(&p, "hello").unwrap();
    let vfs: Arc<dyn Vfs> = Arc::new(LocalVfs::new());
    let mut b = EditBuffer::open(vfs.clone(), p.to_str().unwrap()).unwrap();
    assert!(!b.is_dirty());
    b.replace(0..5, "world"); assert!(b.is_dirty());
    b.save().unwrap(); assert!(!b.is_dirty());
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "world");
    std::thread::sleep(std::time::Duration::from_millis(1100));
    std::fs::write(&p, "external").unwrap();
    b.replace(0..0, "!");
    assert!(matches!(b.save(), Err(FsError::Conflict)), "external modification guard");
    let ro = d.path().join("ro.txt"); std::fs::write(&ro, "x").unwrap();
    std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o444)).unwrap();
    let mut r = EditBuffer::open(vfs, ro.to_str().unwrap()).unwrap();
    assert!(r.is_readonly());
    r.replace(0..1, "y");
    assert!(r.save().is_err());
    assert_eq!(std::fs::read_to_string(&ro).unwrap(), "x");
}
EOF
zt_blackbox fil_preview "$T/deps.toml" "$T/t.rs"
zt_validate_stack
echo "PASS gate_fil_preview"
