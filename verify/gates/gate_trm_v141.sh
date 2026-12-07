#!/usr/bin/env bash
# TRM-010 oracle: macOS Nerd Font PUA cascade fallback (GitHub #1), clean bare-codex TUI probe
# handling (zero spurious warning toasts, T-04 intact), and UDS-only `zt send` + InjectInput (V141 §2.2).
. "$(dirname "$0")/../lib/env.sh"

zt_crate_checks zenterm-term-view zenterm-sh
zt_step "unsafe audit (term)" python3 verify/lib/unsafe_audit.py zenterm-term-view zenterm-sh

# Verify zenterm-vt in-band ZT_VERBS never includes "send" (V141 §1.3).
if grep -q '"send"' targets/term/crates/zenterm-vt/src/sanitizer/osc.rs; then
  zt_fail "zenterm-vt ZT_VERBS must NEVER allow in-band 'send'"
fi
zt_ok "zenterm-vt excludes in-band 'send'"

for t in ranks_nerd_fonts_by_tier_and_deduplicates_primary missing_or_symbol_only_primary_falls_back_safely mono_font_carries_fallbacks_across_styles codex_startup_probes_emit_zero_toasts_and_zero_replies inject_input_sanitizes_paste_markers_and_caps_size; do
  out="$(cargo test -q -p zenterm-term-view "$t" 2>&1 || true)"
  echo "$out" | grep -qE "test result: ok\. [1-9]" || { echo "$out" | tail -15; zt_fail "required term-view test '$t' missing or failing"; }
done
out="$(cargo test -q -p zenterm-sh send_is_never_inband_and_validates_inputs 2>&1 || true)"
echo "$out" | grep -qE "test result: ok\. [1-9]" || { echo "$out" | tail -15; zt_fail "required zt send test missing or failing"; }
zt_ok "all required v1.4.1 unit tests passing"

# Verify zt send refuses without daemon and never emits OSC 16162.
zt_step "zt-min macOS build" cargo build -p zenterm-sh --profile zt-min
TD="$(cargo metadata --format-version 1 --no-deps | python3 -c 'import json,sys;print(json.load(sys.stdin)["target_directory"])')"
ZT="$TD/zt-min/zenterm-sh"
"$ZT" send --help >/dev/null 2>&1 || zt_fail "zt send subcommand missing"
OUT="$(ZENTERM_SOCK=/nonexistent/zt.sock "$ZT" send blk-1 "hello" --enter 2>&1 || true)"
echo "$OUT" | grep -q '16162' && zt_fail "zt send must never emit in-band OSC 16162"
zt_ok "zt send is strictly UDS-only"

# macOS CoreText regression test for GitHub Issue #1 (process-scoped minimal Nerd Font TTF; zero ~/Library/Fonts writes).
if [ "$(uname -s)" = "Darwin" ] && command -v swift >/dev/null 2>&1; then
  T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
  python3 - "$T/ZentermTestNerdFontMono.ttf" <<'PY'
import struct, sys

def checksum(data):
    padded = data + b'\x00' * ((4 - len(data) % 4) % 4)
    return sum(struct.unpack(f'>{len(padded)//4}I', padded)) & 0xFFFFFFFF

# Minimal valid TTF with glyphs: .notdef(0), U+E70F(1), U+F06D(2), U+F090(3), U+F115(4), U+F0D57(5).
cps = [0xE70F, 0xF06D, 0xF090, 0xF115, 0xF0D57]
num_glyphs = 1 + len(cps)
upem = 1000

# Simple square contour for every glyph so CoreText treats it as a real non-empty glyph.
def box_glyph():
    # numberOfContours=1, xMin=100, yMin=0, xMax=500, yMax=700
    # endPtsOfContours=[3], instructionLength=0
    # flags: 4 on-curve points (0x01)
    # x deltas: 100, 400, 0, -400; y deltas: 0, 0, 700, 0
    g = struct.pack('>5h', 1, 100, 0, 500, 700)
    g += struct.pack('>H', 3)
    g += struct.pack('>H', 0)
    g += bytes([0x01, 0x01, 0x01, 0x01])
    g += struct.pack('>4h', 100, 400, 0, -400)
    g += struct.pack('>4h', 0, 0, 700, 0)
    if len(g) % 4:
        g += b'\x00' * (4 - len(g) % 4)
    return g

glyf_chunks = [box_glyph() for _ in range(num_glyphs)]
offsets = [0]
for ch in glyf_chunks:
    offsets.append(offsets[-1] + len(ch))
glyf = b''.join(glyf_chunks)
loca = b''.join(struct.pack('>I', o) for o in offsets)  # indexToLocFormat = 1 (long)

# cmap format 12 (segmented coverage, supports both BMP PUA and Plane-15 U+F0D57)
groups = b''.join(struct.pack('>III', cp, cp, idx + 1) for idx, cp in enumerate(cps))
fmt12 = struct.pack('>HHIII', 12, 0, 16 + len(groups), 0, len(cps)) + groups
# Header with 2 encodings: (0, 4) Unicode full & (3, 10) Windows UCS-4 pointing to same subtable
sub_off = 4 + 2 * 8
cmap = struct.pack('>HH', 0, 2)
cmap += struct.pack('>HHI', 0, 4, sub_off)
cmap += struct.pack('>HHI', 3, 10, sub_off)
cmap += fmt12

head = struct.pack(
    '>IIHHIIHHqqhhhhHHhhh',
    0x00010000, 0x00010000, 0, 0x5F0F3CF5, 0x000B, upem,
    0, 0, 100, 0, 500, 700, 0, 8, 2, 1, 0, 0
) if False else (
    struct.pack('>II', 0x00010000, 0x00010000) +
    struct.pack('>II', 0, 0x5F0F3CF5) +
    struct.pack('>HH', 0x000B, upem) +
    struct.pack('>qq', 0, 0) +
    struct.pack('>hhhh', 100, 0, 500, 700) +
    struct.pack('>HHhhh', 0, 8, 2, 1, 0)
)
hhea = struct.pack(
    '>I3hH11hH',
    0x00010000, 800, -200, 0, 600,
    100, 100, 500, 1, 0, 0, 0, 0, 0, 0, 0,
    num_glyphs,
)
maxp = struct.pack('>I14H', 0x00010000, num_glyphs, 4, 1, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0)
hmtx = b''.join(struct.pack('>Hh', 600, 100) for _ in range(num_glyphs))
post = struct.pack('>IihhIIIII', 0x00030000, 0, -100, 50, 1, 0, 0, 0, 0)

# OS/2 version 4
os2 = (
    struct.pack('>HhHHh11h10B4I4sHHHhhhHHIIhH',
        4, 600, 400, 5, 0,
        650, 600, 0, 75, 650, 600, 0, 350, 50, 300, 0,
        2, 0, 5, 9, 0, 0, 0, 0, 0, 0,
        0, 0, 0, 0,
        b'ZNTM', 0x0040, 0xE70F, 0xFFFF,
        800, -200, 0, 800, 200,
        1, 0, 500, 700, 0, 0, 1)
) if False else (
    struct.pack('>HhHHh', 4, 600, 400, 5, 0) +
    struct.pack('>11h', 650, 600, 0, 75, 650, 600, 0, 350, 50, 300, 0) +
    bytes([2, 0, 5, 9, 0, 0, 0, 0, 0, 0]) +
    struct.pack('>4I', 0, 0, 0, 0) +
    b'ZNTM' +
    struct.pack('>HHH', 0x0040, 0xE70F, 0xFFFF) +
    struct.pack('>hhhHH', 800, -200, 0, 800, 200) +
    struct.pack('>IIhhHHH', 1, 0, 500, 700, 0, 0, 1)
)

family = "ZentermTest Nerd Font Mono"
psname = "ZentermTestNerdFontMono-Regular"
names = {1: family, 2: "Regular", 4: family, 6: psname, 16: family, 17: "Regular"}
records = []
str_buf = b''
for nid, val in sorted(names.items()):
    enc = val.encode('utf-16-be')
    records.append(struct.pack('>6H', 3, 1, 0x0409, nid, len(enc), len(str_buf)))
    str_buf += enc
name_tbl = struct.pack('>3H', 0, len(records), 6 + len(records) * 12) + b''.join(records) + str_buf

tables = {
    b'OS/2': os2, b'cmap': cmap, b'glyf': glyf, b'head': head,
    b'hhea': hhea, b'hmtx': hmtx, b'loca': loca, b'maxp': maxp,
    b'name': name_tbl, b'post': post,
}
nt = len(tables)
sr = 1
while sr * 2 <= nt: sr *= 2
es = sr.bit_length() - 1
header = struct.pack('>I4H', 0x00010000, nt, sr * 16, es, nt * 16 - sr * 16)
offset = 12 + nt * 16
dir_entries = []
body = b''
head_pos = 0
for tag in sorted(tables):
    data = tables[tag]
    if tag == b'head':
        head_pos = offset
    cs = checksum(data)
    dir_entries.append(struct.pack('>4s3I', tag, cs, offset, len(data)))
    pad = (4 - len(data) % 4) % 4
    body += data + b'\x00' * pad
    offset += len(data) + pad

font_bytes = bytearray(header + b''.join(dir_entries) + body)
adj = (0xB1B0AFBA - checksum(bytes(font_bytes))) & 0xFFFFFFFF
font_bytes[head_pos + 8:head_pos + 12] = struct.pack('>I', adj)
with open(sys.argv[1], 'wb') as f:
    f.write(font_bytes)
PY

  swift - "$T/ZentermTestNerdFontMono.ttf" <<'SWIFT'
import Foundation
import CoreText

let url = URL(fileURLWithPath: CommandLine.arguments[1])
var err: Unmanaged<CFError>?
guard CTFontManagerRegisterFontsForURL(url as CFURL, .process, &err) else {
    fputs("Failed to register process-scoped test Nerd Font: \(String(describing: err))\n", stderr)
    exit(1)
}
defer { CTFontManagerUnregisterFontsForURL(url as CFURL, .process, nil) }

func checkLine(_ label: String, font: CTFont, text: String, expectFallback: String?) {
    let attr = NSAttributedString(string: text, attributes: [
        NSAttributedString.Key(kCTFontAttributeName as String): font
    ])
    let line = CTLineCreateWithAttributedString(attr)
    let runs = CTLineGetGlyphRuns(line) as! [CTRun]
    var puaFonts: [String] = []
    for run in runs {
        let attrs = CTRunGetAttributes(run) as NSDictionary
        let rf = attrs[kCTFontAttributeName] as! CTFont
        let ps = CTFontCopyPostScriptName(rf) as String
        let range = CTRunGetStringRange(run)
        let ns = text as NSString
        let sub = ns.substring(with: NSRange(location: range.location, length: range.length))
        for scalar in sub.unicodeScalars where (0xE000...0xF8FF).contains(scalar.value) {
            puaFonts.append(ps)
        }
    }
    if let want = expectFallback {
        guard !puaFonts.isEmpty && puaFonts.allSatisfy({ $0 == want }) else {
            fputs("FAIL [\(label)]: expected all BMP PUA icons to resolve via \(want), got \(puaFonts)\n", stderr)
            exit(1)
        }
    } else {
        guard puaFonts.contains("LastResort") else {
            fputs("FAIL [\(label)]: expected baseline without cascade list to hit LastResort, got \(puaFonts)\n", stderr)
            exit(1)
        }
    }
}

let workingLine = "⠋ 2s \u{F06D} Opus \u{F115} ~/proj \u{E70F} 12%"
let statsLine   = "\u{F090} 1.2k  \u{F06D} 3.4k"
let fallbackDesc = CTFontDescriptorCreateWithNameAndSize("ZentermTest Nerd Font Mono" as CFString, 0.0)
let cascade = [fallbackDesc] as CFArray

// 1. Baseline without explicit cascade list reproduces GitHub Issue #1 (LastResort on Working... & stats).
let plainMenlo = CTFontCreateWithName("Menlo-Regular" as CFString, 13.0, nil)
checkLine("baseline-working", font: plainMenlo, text: workingLine, expectFallback: nil)
checkLine("baseline-stats", font: plainMenlo, text: statsLine, expectFallback: nil)

// 2. With explicit cascade list (same mechanism as gpui FontFallbacks), every BMP PUA icon resolves across Regular/Bold/Italic.
for style in ["Menlo-Regular", "Menlo-Bold", "Menlo-Italic"] {
    let base = CTFontCreateWithName(style as CFString, 13.0, nil)
    let attrs = [kCTFontCascadeListAttribute: cascade] as CFDictionary
    let desc = CTFontDescriptorCreateWithAttributes(attrs)
    let withCascade = CTFontCreateCopyWithAttributes(base, 0.0, nil, desc)
    checkLine("\(style)-working", font: withCascade, text: workingLine, expectFallback: "ZentermTestNerdFontMono-Regular")
    checkLine("\(style)-stats", font: withCascade, text: statsLine, expectFallback: "ZentermTestNerdFontMono-Regular")
}
print("ok: macOS CoreText Nerd Font cascade test passed (Regular/Bold/Italic, Working... + stats)")
SWIFT
fi

zt_step "non-regression gate_trm_vt" bash verify/gates/gate_trm_vt.sh
zt_step "non-regression gate_trm_keys" bash verify/gates/gate_trm_keys.sh
zt_validate_stack
echo "PASS gate_trm_v141"
