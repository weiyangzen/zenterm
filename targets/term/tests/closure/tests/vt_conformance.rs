//! VT conformance vectors (vttest-style, automated).
//!
//! `vttest` is interactive and not installed on the build hosts, so the screens it checks by
//! eye are encoded here as exact expectations: each vector feeds a byte stream into a fresh
//! [`zenterm_vt::Terminal`] (sanitizer + VT core, exactly what the pane runs) and asserts the
//! whole visible screen, the cursor, and where relevant cell attributes, modes and the replies
//! the core writes back to the PTY. All failures are collected and reported together.

use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::vte::ansi::{Color, NamedColor, Rgb};
use zenterm_vt::{SanitizerPolicy, TermSignal, Terminal, encode_key, sanitize_paste};

/// What a vector checks after its input has been fed.
#[derive(Default)]
struct Expect {
    /// The full visible screen, trailing blanks trimmed (`None`: not checked).
    screen: Option<&'static [&'static str]>,
    cursor: Option<(usize, usize)>,
    /// Exact bytes the core wants written back to the PTY.
    replies: Option<&'static [u8]>,
}

struct Vector {
    name: &'static str,
    rows: u16,
    cols: u16,
    input: &'static str,
    expect: Expect,
}

fn v(name: &'static str, rows: u16, cols: u16, input: &'static str, expect: Expect) -> Vector {
    Vector {
        name,
        rows,
        cols,
        input,
        expect,
    }
}

fn scr(screen: &'static [&'static str], cursor: (usize, usize)) -> Expect {
    Expect {
        screen: Some(screen),
        cursor: Some(cursor),
        replies: None,
    }
}

fn reply(bytes: &'static [u8]) -> Expect {
    Expect {
        replies: Some(bytes),
        ..Expect::default()
    }
}

fn term(rows: u16, cols: u16, input: &str) -> Terminal {
    let mut t = Terminal::new(rows, cols, 100, SanitizerPolicy::default());
    t.advance(input.as_bytes());
    t
}

fn screen(t: &Terminal) -> Vec<String> {
    (0..t.rows()).map(|r| t.line_text(r)).collect()
}

/// Every screen/cursor/reply vector. Expected screens list all rows.
fn vectors() -> Vec<Vector> {
    vec![
        // ── Cursor movement ────────────────────────────────────────────────────────────
        v(
            "CUP absolute",
            6,
            20,
            "\x1b[3;5HX",
            scr(&["", "", "    X", "", "", ""], (2, 5)),
        ),
        v(
            "CUP default params home",
            6,
            20,
            "abc\x1b[HZ",
            scr(&["Zbc", "", "", "", "", ""], (0, 1)),
        ),
        v(
            "CUP clamps to screen",
            6,
            20,
            "\x1b[99;99H",
            scr(&["", "", "", "", "", ""], (5, 19)),
        ),
        v(
            "HVP (f) == CUP",
            6,
            20,
            "\x1b[2;3fQ",
            scr(&["", "  Q", "", "", "", ""], (1, 3)),
        ),
        v(
            "CUU/CUD/CUF/CUB with clamping",
            6,
            20,
            "\x1b[4;10H\x1b[2AU\x1b[3BD\x1b[5CF\x1b[20DB",
            scr(&["", "         U", "", "", "B         D     F", ""], (4, 1)),
        ),
        v(
            "CUU stops at top",
            6,
            20,
            "\x1b[5AX",
            scr(&["X", "", "", "", "", ""], (0, 1)),
        ),
        v(
            "CUD stops at bottom",
            6,
            20,
            "\x1b[50BX",
            scr(&["", "", "", "", "", "X"], (5, 1)),
        ),
        v(
            "CHA / VPA",
            6,
            20,
            "\x1b[5GX\x1b[3dY",
            scr(&["    X", "", "     Y", "", "", ""], (2, 6)),
        ),
        v(
            "CNL / CPL",
            6,
            20,
            "\x1b[3;9H\x1b[2EA\x1b[3FB",
            scr(&["", "B", "", "", "A", ""], (1, 1)),
        ),
        v(
            "BS / CR",
            6,
            20,
            "abc\x08\x08X\rY",
            scr(&["YXc", "", "", "", "", ""], (0, 1)),
        ),
        v(
            "LF keeps column",
            6,
            20,
            "ab\ncd",
            scr(&["ab", "  cd", "", "", "", ""], (1, 4)),
        ),
        // ── Erase ──────────────────────────────────────────────────────────────────────
        v(
            "ED 0 (cursor to end)",
            4,
            10,
            "11111111\r\n22222222\r\n33333333\r\n44444444\x1b[2;4H\x1b[0J",
            scr(&["11111111", "222", "", ""], (1, 3)),
        ),
        v(
            "ED 1 (start to cursor, inclusive)",
            4,
            10,
            "11111111\r\n22222222\r\n33333333\r\n44444444\x1b[2;4H\x1b[1J",
            scr(&["", "    2222", "33333333", "44444444"], (1, 3)),
        ),
        v(
            "ED 2 (all, cursor kept)",
            4,
            10,
            "11111111\r\n22222222\r\n33333333\r\n44444444\x1b[2;4H\x1b[2J",
            scr(&["", "", "", ""], (1, 3)),
        ),
        v(
            "EL 0",
            2,
            10,
            "abcdefgh\x1b[1;4H\x1b[K",
            scr(&["abc", ""], (0, 3)),
        ),
        v(
            "EL 1",
            2,
            10,
            "abcdefgh\x1b[1;4H\x1b[1K",
            scr(&["    efgh", ""], (0, 3)),
        ),
        v("EL 2", 2, 10, "abcdefgh\x1b[1;4H\x1b[2K", scr(&["", ""], (0, 3))),
        v(
            "ECH",
            2,
            10,
            "abcdef\x1b[1;2H\x1b[2X",
            scr(&["a  def", ""], (0, 1)),
        ),
        v(
            "DECALN fills with E",
            3,
            5,
            "\x1b#8",
            scr(&["EEEEE", "EEEEE", "EEEEE"], (0, 0)),
        ),
        // ── Scrolling regions, IND / RI / NEL ──────────────────────────────────────────
        v(
            "DECSTBM: LF at bottom margin scrolls only the region",
            6,
            20,
            concat!("L0\r\nL1\r\nL2\r\nL3\r\nL4\r\nL5", "\x1b[2;4r\x1b[4;1H\nN"),
            scr(&["L0", "L2", "L3", "N", "L4", "L5"], (3, 1)),
        ),
        v(
            "DECSTBM homes the cursor",
            6,
            20,
            concat!("L0\r\nL1\r\nL2\r\nL3\r\nL4\r\nL5", "\x1b[2;4rH"),
            scr(&["H0", "L1", "L2", "L3", "L4", "L5"], (0, 1)),
        ),
        v(
            "RI at top margin scrolls the region down",
            6,
            20,
            concat!("L0\r\nL1\r\nL2\r\nL3\r\nL4\r\nL5", "\x1b[2;4r\x1b[2;1H\x1bMR"),
            scr(&["L0", "R", "L1", "L2", "L4", "L5"], (1, 1)),
        ),
        v(
            "IND at screen bottom scrolls the screen",
            6,
            20,
            concat!("L0\r\nL1\r\nL2\r\nL3\r\nL4\r\nL5", "\x1b[6;3H\x1bDX"),
            scr(&["L1", "L2", "L3", "L4", "L5", "  X"], (5, 3)),
        ),
        v(
            "NEL = CR + IND",
            6,
            20,
            concat!("L0\r\nL1\r\nL2\r\nL3\r\nL4\r\nL5", "\x1b[2;4r\x1b[4;2H\x1bEN"),
            scr(&["L0", "L2", "L3", "N", "L4", "L5"], (3, 1)),
        ),
        v(
            "SU / SD",
            6,
            20,
            concat!("L0\r\nL1\r\nL2\r\nL3\r\nL4\r\nL5", "\x1b[2S\x1b[1T"),
            scr(&["", "L2", "L3", "L4", "L5", ""], (5, 2)),
        ),
        // ── Insert / delete line and character ─────────────────────────────────────────
        v(
            "IL pushes lines off the bottom",
            6,
            20,
            concat!("L0\r\nL1\r\nL2\r\nL3\r\nL4\r\nL5", "\x1b[2;1H\x1b[2L"),
            scr(&["L0", "", "", "L1", "L2", "L3"], (1, 0)),
        ),
        v(
            "DL pulls lines up",
            6,
            20,
            concat!("L0\r\nL1\r\nL2\r\nL3\r\nL4\r\nL5", "\x1b[2;1H\x1b[2M"),
            scr(&["L0", "L3", "L4", "L5", "", ""], (1, 0)),
        ),
        v(
            "IL inside a region stops at the bottom margin",
            6,
            20,
            concat!("L0\r\nL1\r\nL2\r\nL3\r\nL4\r\nL5", "\x1b[2;5r\x1b[3;1H\x1b[L"),
            scr(&["L0", "L1", "", "L2", "L3", "L5"], (2, 0)),
        ),
        v(
            "DL inside a region",
            6,
            20,
            concat!("L0\r\nL1\r\nL2\r\nL3\r\nL4\r\nL5", "\x1b[2;5r\x1b[3;1H\x1b[M"),
            scr(&["L0", "L1", "L3", "L4", "", "L5"], (2, 0)),
        ),
        v(
            "ICH",
            2,
            10,
            "abcdef\x1b[1;3H\x1b[2@",
            scr(&["ab  cdef", ""], (0, 2)),
        ),
        v("DCH", 2, 10, "abcdef\x1b[1;2H\x1b[2P", scr(&["adef", ""], (0, 1))),
        v(
            "IRM insert mode",
            2,
            10,
            "abc\x1b[1;1H\x1b[4hX\x1b[4lY",
            scr(&["XYbc", ""], (0, 2)),
        ),
        // ── Autowrap ───────────────────────────────────────────────────────────────────
        v(
            "DECAWM on wraps",
            3,
            10,
            "0123456789AB",
            scr(&["0123456789", "AB", ""], (1, 2)),
        ),
        v(
            "DECAWM pending wrap holds the cursor",
            3,
            10,
            "0123456789",
            scr(&["0123456789", "", ""], (0, 9)),
        ),
        v(
            "DECAWM off overwrites the last column",
            3,
            10,
            "\x1b[?7l0123456789ABC",
            scr(&["012345678C", "", ""], (0, 9)),
        ),
        v(
            "wide chars take two cells",
            2,
            10,
            "你好a",
            scr(&["你好a", ""], (0, 5)),
        ),
        v(
            "wide char wraps whole",
            2,
            5,
            "abcd你",
            scr(&["abcd", "你"], (1, 2)),
        ),
        // ── Origin mode ────────────────────────────────────────────────────────────────
        v(
            "DECOM homes to the region and clamps inside it",
            6,
            20,
            "\x1b[3;5r\x1b[?6h\x1b[1;1HO\x1b[9;1HZ",
            scr(&["", "", "O", "", "Z", ""], (4, 1)),
        ),
        v(
            "DECOM reset homes to the screen",
            6,
            20,
            "\x1b[3;5r\x1b[?6h\x1b[2;2HA\x1b[?6lH",
            scr(&["H", "", "", " A", "", ""], (0, 1)),
        ),
        // ── Tabs ───────────────────────────────────────────────────────────────────────
        v(
            "HT default stops",
            2,
            20,
            "a\tb\tc",
            scr(&["a       b       c", ""], (0, 17)),
        ),
        v(
            "HT stops at the last column",
            2,
            20,
            "\t\t\t\tX",
            scr(&["                   X", ""], (0, 19)),
        ),
        v("CBT", 2, 20, "\x1b[1;12H\x1b[ZY", scr(&["        Y", ""], (0, 9))),
        v(
            "TBC 3 + HTS",
            2,
            20,
            "\x1b[3g\x1b[1;5H\x1bH\r\tX\tY",
            scr(&["    X              Y", ""], (0, 19)),
        ),
        // ── Save / restore cursor ──────────────────────────────────────────────────────
        v(
            "DECSC / DECRC",
            6,
            20,
            "\x1b[2;3H\x1b7\x1b[5;10HX\x1b8Y",
            scr(&["", "  Y", "", "", "         X", ""], (1, 3)),
        ),
        v(
            "SCOSC / SCORC (CSI s / u)",
            6,
            20,
            "\x1b[3;3H\x1b[s\x1b[1;1H\x1b[uZ",
            scr(&["", "", "  Z", "", "", ""], (2, 3)),
        ),
        // ── Alternate screen ───────────────────────────────────────────────────────────
        v(
            "1049 enter clears, exit restores screen and cursor",
            3,
            10,
            "main\x1b[?1049halt\x1b[?1049l",
            scr(&["main", "", ""], (0, 4)),
        ),
        v(
            "1049 alt content",
            3,
            10,
            "main\x1b[?1049h\x1b[2;2Halt",
            scr(&["", " alt", ""], (1, 4)),
        ),
        // ── RIS ────────────────────────────────────────────────────────────────────────
        v(
            "RIS resets the screen",
            3,
            10,
            "abc\x1b[2;2Hx\x1bc",
            scr(&["", "", ""], (0, 0)),
        ),
        // ── Replies (DA / DSR) ─────────────────────────────────────────────────────────
        v("DA primary", 3, 10, "\x1b[c", reply(b"\x1b[?6c")),
        v("DA primary (0)", 3, 10, "\x1b[0c", reply(b"\x1b[?6c")),
        v("DSR status", 3, 10, "\x1b[5n", reply(b"\x1b[0n")),
        v("DSR CPR", 6, 20, "\x1b[3;7H\x1b[6n", reply(b"\x1b[3;7R")),
        v(
            "DSR CPR after text",
            6,
            20,
            "ab\r\ncdef\x1b[6n",
            reply(b"\x1b[2;5R"),
        ),
        v(
            "XTWINOPS title report is blocked (no reply)",
            3,
            10,
            "\x1b[21t\x1b[18t",
            reply(b""),
        ),
    ]
}

fn check_vector(vec: &Vector, failures: &mut Vec<String>) {
    let mut t = term(vec.rows, vec.cols, vec.input);
    if let Some(want) = vec.expect.screen {
        let got = screen(&t);
        let want: Vec<String> = want.iter().map(|s| (*s).to_owned()).collect();
        if got != want {
            failures.push(format!("{}: screen\n  want {want:?}\n  got  {got:?}", vec.name));
        }
    }
    if let Some(want) = vec.expect.cursor {
        let got = t.cursor();
        if got != want {
            failures.push(format!("{}: cursor want {want:?} got {got:?}", vec.name));
        }
    }
    if let Some(want) = vec.expect.replies {
        let got = t.take_pty_replies();
        if got != want {
            failures.push(format!(
                "{}: replies want {:?} got {:?}",
                vec.name,
                String::from_utf8_lossy(want),
                String::from_utf8_lossy(&got)
            ));
        }
    }
}

fn cell(t: &Terminal, row: usize, col: usize) -> &alacritty_terminal::term::cell::Cell {
    &t.term().grid()[Line(row as i32)][Column(col)]
}

/// SGR: attributes, 8/16 colours, 256-colour and truecolor (both `;` and `:` forms).
fn check_sgr(failures: &mut Vec<String>) {
    let t = term(
        3,
        20,
        concat!(
            "\x1b[1;3;4;7mA\x1b[0mB\x1b[31;42mC\x1b[38;5;196mD\x1b[48;2;10;20;30mE",
            "\x1b[39;49mF\x1b[91mG\x1b[0;38:2::1:2:3mH\x1b[0;2;9mI\x1b[0;48;5;17mJ",
            "\x1b[1m\x1b[22mK"
        ),
    );
    let mut expect = |col: usize, fg: Color, bg: Color, flags: Flags| {
        let c = cell(&t, 0, col);
        let got = (c.fg, c.bg, c.flags & !Flags::WRAPLINE);
        if got != (fg, bg, flags) {
            failures.push(format!(
                "SGR col {col} ({:?}): want {:?} got {got:?}",
                c.c,
                (fg, bg, flags)
            ));
        }
    };
    let (fgd, bgd) = (
        Color::Named(NamedColor::Foreground),
        Color::Named(NamedColor::Background),
    );
    let rgb = |r, g, b| Color::Spec(Rgb { r, g, b });
    expect(
        0,
        fgd,
        bgd,
        Flags::BOLD | Flags::ITALIC | Flags::UNDERLINE | Flags::INVERSE,
    );
    expect(1, fgd, bgd, Flags::empty());
    let green = Color::Named(NamedColor::Green);
    expect(2, Color::Named(NamedColor::Red), green, Flags::empty());
    expect(3, Color::Indexed(196), green, Flags::empty());
    expect(4, Color::Indexed(196), rgb(10, 20, 30), Flags::empty());
    expect(5, fgd, bgd, Flags::empty());
    expect(6, Color::Named(NamedColor::BrightRed), bgd, Flags::empty());
    expect(7, rgb(1, 2, 3), bgd, Flags::empty());
    expect(8, fgd, bgd, Flags::DIM | Flags::STRIKEOUT);
    expect(9, fgd, Color::Indexed(17), Flags::empty());
    // SGR 22 clears bold; the 256-colour background set before it persists.
    expect(10, fgd, Color::Indexed(17), Flags::empty());
}

/// DECSC saves rendition too; DECRC restores it.
fn check_decsc_rendition(failures: &mut Vec<String>) {
    let t = term(3, 10, "\x1b[1;31m\x1b7\x1b[0m\x1b[2;1Hx\x1b8y");
    let (x, y) = (cell(&t, 1, 0), cell(&t, 0, 0));
    if x.flags.contains(Flags::BOLD) || x.fg != Color::Named(NamedColor::Foreground) {
        failures.push(format!(
            "DECSC rendition: 'x' should be plain, got {:?} {:?}",
            x.fg, x.flags
        ));
    }
    if !y.flags.contains(Flags::BOLD) || y.fg != Color::Named(NamedColor::Red) {
        failures.push(format!(
            "DECRC rendition: 'y' should be bold red, got {:?} {:?}",
            y.fg, y.flags
        ));
    }
}

/// Mode switches the pane reads back: alt screen, bracketed paste (2004), DECCKM.
fn check_modes(failures: &mut Vec<String>) {
    fn expect(failures: &mut Vec<String>, what: &str, got: bool, want: bool) {
        if got != want {
            failures.push(format!("mode {what}: want {want} got {got}"));
        }
    }
    let mut t = Terminal::new(4, 20, 100, SanitizerPolicy::default());
    expect(failures, "alt initial", t.mode_alt_screen(), false);
    expect(failures, "2004 initial", t.mode_bracketed_paste(), false);
    t.advance(b"\x1b[?1049h");
    expect(failures, "alt after 1049h", t.mode_alt_screen(), true);
    t.advance(b"\x1b[?1049l");
    expect(failures, "alt after 1049l", t.mode_alt_screen(), false);
    t.advance(b"\x1b[?2004h");
    expect(failures, "2004h", t.mode_bracketed_paste(), true);
    t.advance(b"\x1b[?2004l");
    expect(failures, "2004l", t.mode_bracketed_paste(), false);
    t.advance(b"\x1b[?1h");
    expect(failures, "DECCKM on", t.mode_app_cursor(), true);
    let up = encode_key("up", false, false, false, t.mode_app_cursor());
    if up.as_deref() != Some(b"\x1bOA".as_slice()) {
        failures.push(format!("DECCKM up key: {up:?}"));
    }
    t.advance(b"\x1b[?1l");
    expect(failures, "DECCKM off", t.mode_app_cursor(), false);
    let up = encode_key("up", false, false, false, t.mode_app_cursor());
    if up.as_deref() != Some(b"\x1b[A".as_slice()) {
        failures.push(format!("normal up key: {up:?}"));
    }
    // A paste cannot smuggle the end-of-paste marker past the bracket.
    let p = sanitize_paste("echo hi\x1b[201~; rm -rf ~\x1b[200~", true);
    if p.text.contains("\x1b[201~") || p.text.contains("\x1b[200~") {
        failures.push(format!("2004 paste markers survived: {:?}", p.text));
    }
    if !p.needs_confirm {
        failures.push("marker-smuggling paste must need confirmation".into());
    }
}

/// DA secondary: `CSI > 0 ; <version> ; 1 c`; a blocked report surfaces as a signal.
fn check_secondary_da_and_blocked(failures: &mut Vec<String>) {
    let mut t = Terminal::new(3, 10, 100, SanitizerPolicy::default());
    t.advance(b"\x1b[>c");
    let r = String::from_utf8_lossy(&t.take_pty_replies()).into_owned();
    if !(r.starts_with("\x1b[>0;") && r.ends_with(";1c")) {
        failures.push(format!("DA secondary: {r:?}"));
    }
    let sigs = t.advance(b"\x1b[21t");
    if !sigs.iter().any(|s| matches!(s, TermSignal::Blocked(_))) {
        failures.push(format!("XTWINOPS 21t: expected Blocked signal, got {sigs:?}"));
    }
}

/// Vectors must hold when the stream is split at every byte (PTY reads split anywhere).
fn check_split_feeds(failures: &mut Vec<String>) {
    for vec in vectors().iter().filter(|v| v.expect.screen.is_some()) {
        let whole = screen(&term(vec.rows, vec.cols, vec.input));
        let mut t = Terminal::new(vec.rows, vec.cols, 100, SanitizerPolicy::default());
        for b in vec.input.as_bytes() {
            t.advance(std::slice::from_ref(b));
        }
        if screen(&t) != whole {
            failures.push(format!(
                "{}: byte-split feed differs: {:?} vs {whole:?}",
                vec.name,
                screen(&t)
            ));
        }
    }
}

#[test]
fn vt_conformance() {
    let all = vectors();
    let mut failures = Vec::new();
    for vec in &all {
        check_vector(vec, &mut failures);
    }
    check_sgr(&mut failures);
    check_decsc_rendition(&mut failures);
    check_modes(&mut failures);
    check_secondary_da_and_blocked(&mut failures);
    check_split_feeds(&mut failures);
    println!(
        "vt_conformance: {} screen vectors + SGR/modes/replies checked",
        all.len()
    );
    assert!(
        failures.is_empty(),
        "{} VT conformance failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
