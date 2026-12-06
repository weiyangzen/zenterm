use super::*;
use crate::types::BlockedKind;

fn term(rows: u16, cols: u16) -> Terminal {
    Terminal::new(rows, cols, 1000, SanitizerPolicy::default())
}

#[test]
fn text_cursor_and_wide_chars() {
    let mut t = term(10, 40);
    t.advance("hello\r\n你好世界\r\n\x1b[1;31mred\x1b[0m".as_bytes());
    assert_eq!(t.line_text(0), "hello");
    assert_eq!(t.line_text(1), "你好世界");
    assert_eq!(t.line_text(2), "red");
    assert_eq!(t.line_text(99), "");
    assert_eq!(t.cursor(), (2, 3));
}

#[test]
fn erase_above_from_row_one_clears_row_zero() {
    for split in [false, true] {
        let mut t = term(4, 10);
        t.advance(b"11111111\r\n22222222\r\n33333333");
        t.take_dirty_rows();
        let seq = b"\x1b[2;4H\x1b[1J";
        if split {
            // Repair still applies when the sequence arrives byte by byte.
            for b in seq {
                t.advance(std::slice::from_ref(b));
            }
        } else {
            t.advance(seq);
        }
        let rows: Vec<String> = (0..3).map(|r| t.line_text(r)).collect();
        assert_eq!(rows, ["", "    2222", "33333333"], "split={split}");
        assert!(t.take_dirty_rows().contains(&0), "row 0 repainted");
    }
    // Rows further down were always right; the repair must not touch the screen otherwise.
    let mut t = term(4, 10);
    t.advance(b"11111111\r\n22222222\r\n33333333\x1b[3;2H\x1b[1Jx");
    let rows: Vec<String> = (0..3).map(|r| t.line_text(r)).collect();
    assert_eq!(rows, ["", "", " x333333"]);
}

#[test]
fn origin_mode_reset_homes_cursor_in_stream_order() {
    let mut t = term(6, 20);
    t.advance(b"\x1b[3;5r\x1b[?6h\x1b[2;2HA\x1b[?6lH\x1b[?1;6lI");
    assert_eq!(
        t.line_text(0),
        "I",
        "second DECRST homes again; text after it lands at home"
    );
    assert_eq!(t.line_text(3), " A");
    assert_eq!(t.cursor(), (0, 1));
}

#[test]
fn dirty_rows_drain() {
    let mut t = term(5, 20);
    assert_eq!(
        t.take_dirty_rows(),
        vec![0, 1, 2, 3, 4],
        "fresh terminal is fully dirty"
    );
    t.advance(b"ab");
    assert_eq!(t.take_dirty_rows(), vec![0]);
    assert!(t.take_dirty_rows().is_empty());
    t.advance(b"\r\n\r\nx");
    let d = t.take_dirty_rows();
    assert!(d.contains(&0) && d.contains(&2), "{d:?}");
    t.resize(3, 10);
    assert_eq!(t.take_dirty_rows(), vec![0, 1, 2]);
}

#[test]
fn blocked_sequences_never_reach_the_core() {
    let mut t = term(5, 40);
    let sig = t.advance(b"\x1b[18t\x1b[21t\x1b]52;c;?\x07\x1b]10;?\x07\x1bP$qm\x1b\\\x1b[c");
    assert!(sig.contains(&TermSignal::Blocked(BlockedKind::CsiWindowReport)));
    assert!(sig.contains(&TermSignal::Blocked(BlockedKind::Osc52Read)));
    assert!(sig.contains(&TermSignal::Blocked(BlockedKind::ColorQuery)));
    assert!(sig.contains(&TermSignal::Blocked(BlockedKind::Decrqss)));
    // Only the DA1 reply (allowed) is produced.
    let replies = t.take_pty_replies();
    assert!(replies.starts_with(b"\x1b[?"), "{replies:?}");
    assert!(
        !replies.windows(2).any(|w| w == b"8;"),
        "no size report: {replies:?}"
    );
}

#[test]
fn dsr_cursor_report_allowed() {
    let mut t = term(5, 40);
    t.advance(b"ab\x1b[6n");
    assert_eq!(t.take_pty_replies(), b"\x1b[1;3R");
}

#[test]
fn bell_is_coalesced_and_osc_bel_is_not_a_bell() {
    let mut t = term(5, 40);
    assert_eq!(t.advance(b"a\x07b\x07"), vec![TermSignal::Bell]);
    assert_eq!(t.advance(b"\x1b]2;x\x07"), vec![TermSignal::Title("x".into())]);
}

#[test]
fn hyperlinks() {
    let mut t = term(5, 40);
    t.advance(b"\x1b]8;;https://zenterm.dev\x07site\x1b]8;;\x07 \x1b]8;;javascript:x\x07bad\x1b]8;;\x07");
    assert_eq!(t.hyperlink_at(0, 0).as_deref(), Some("https://zenterm.dev"));
    assert_eq!(t.hyperlink_at(0, 3).as_deref(), Some("https://zenterm.dev"));
    assert_eq!(t.hyperlink_at(0, 4), None);
    assert_eq!(t.hyperlink_at(0, 6), None, "denied link text is plain");
    assert_eq!(t.line_text(0), "site bad");
    assert_eq!(t.hyperlink_at(9, 0), None);
}

#[test]
fn search_scrollback() {
    let mut t = term(5, 30);
    for i in 0..40 {
        t.advance(format!("line {i}\r\n").as_bytes());
    }
    let hits = t.search(r"line 1\d").expect("valid regex");
    assert_eq!(hits.len(), 10);
    assert!(hits.iter().all(|&(line, s, e)| line < 0 && s == 0 && e == 7));
    let hits = t.search("世").expect("valid");
    assert!(hits.is_empty());
    t.advance("ab世界cd".as_bytes());
    assert_eq!(t.search("世界").expect("valid"), vec![(4, 2, 6)]);
    assert_eq!(t.search("cd").expect("valid"), vec![(4, 6, 8)]);
    assert!(t.search("(").is_err());
}

#[test]
fn modes() {
    let mut t = term(5, 40);
    assert!(!t.mode_bracketed_paste() && !t.mode_app_cursor());
    t.advance(b"\x1b[?2004h\x1b[?1h");
    assert!(t.mode_bracketed_paste() && t.mode_app_cursor());
    t.advance(b"\x1b[?1049h");
    assert!(t.mode_alt_screen());
}

#[test]
fn prompt_marks_follow_scrolling() {
    let mut t = term(5, 40);
    t.advance(b"\x1b]133;A\x07$ \x1b]133;B\x07ls\r\n\x1b]133;C\x07");
    assert_eq!(
        t.prompt_marks(),
        vec![
            (0, PromptMark::PromptStart),
            (0, PromptMark::CommandStart),
            (1, PromptMark::OutputStart)
        ]
    );
    for i in 0..10 {
        t.advance(format!("out {i}\r\n").as_bytes());
    }
    t.advance(b"\x1b]133;D;0\x07");
    // 11 lines of output on a 5-row screen: the prompt line scrolled 7 lines into history.
    let marks = t.prompt_marks();
    assert_eq!(marks[0], (-7, PromptMark::PromptStart));
    assert_eq!(marks[2], (-6, PromptMark::OutputStart));
    assert_eq!(marks[3], (4, PromptMark::CommandEnd { exit: Some(0) }));
    assert_eq!(t.line_text(0), "out 6");
    assert_eq!(t.search(r"^\$ ls").expect("valid"), vec![(-7, 0, 4)]);
}

#[test]
fn prompt_marks_survive_full_history_and_flood() {
    let mut t = Terminal::new(5, 40, 300, SanitizerPolicy::default());
    for i in 0..1000 {
        t.advance(format!("pre {i}\r\n").as_bytes());
    }
    t.advance(b"\x1b]133;A\x07$ cmd\r\n");
    let mut chunk = Vec::new();
    for i in 0..100 {
        chunk.extend_from_slice(format!("x{i}\r\n").as_bytes());
    }
    t.advance(&chunk);
    let marks = t.prompt_marks();
    assert_eq!(marks.len(), 1);
    let line = marks[0].0;
    let mut text = String::new();
    super::text::row_text(t.term().grid(), Line(line), &mut text, None);
    assert!(text.starts_with("$ cmd"), "mark at {line}: {text:?}");
    // A flood far beyond the scrollback drops the mark instead of misplacing it.
    let big: Vec<u8> = b"y\r\n".repeat(5000);
    t.advance(&big);
    assert!(t.prompt_marks().is_empty());
}

#[test]
fn shell_integration_feeds_the_mark_index_once() {
    let mut t = term(5, 40);
    t.advance(b"\x1b]133;A\x07\x1b]16162;ready\x07$ ");
    assert_eq!(
        t.prompt_marks(),
        vec![(0, PromptMark::PromptStart)],
        "same mark on same line deduped"
    );
    t.advance(b"\x1b]16162;running;{\"cmd\":\"x\"}\x07\r\n\x1b]16162;exit;{\"code\":3}\x07");
    assert_eq!(t.prompt_marks()[2], (1, PromptMark::CommandEnd { exit: Some(3) }));
}

#[test]
fn prompt_marks_hidden_on_alt_screen_and_reanchored_after_resize() {
    let mut t = term(5, 40);
    t.advance(b"\x1b]133;A\x07$ vim\r\n\x1b[?1049h");
    assert!(t.prompt_marks().is_empty());
    t.advance(b"\x1b]133;A\x07");
    t.resize(4, 30);
    t.advance(b"\x1b[?1049l");
    t.advance(b"");
    assert_eq!(t.prompt_marks(), vec![(0, PromptMark::PromptStart)]);
    t.resize(4, 60);
    assert_eq!(t.prompt_marks(), vec![(0, PromptMark::PromptStart)]);
}

#[test]
fn viewport_scrolling() {
    let mut t = term(3, 20);
    for i in 0..10 {
        t.advance(format!("l{i}\r\n").as_bytes());
    }
    t.take_dirty_rows();
    t.scroll_display(2);
    assert_eq!(t.display_offset(), 2);
    assert_eq!(t.line_text(0), "l6");
    assert_eq!(t.take_dirty_rows(), vec![0, 1, 2]);
    t.scroll_to_bottom();
    assert_eq!(t.line_text(0), "l8");
    assert_eq!(t.history_size(), 8);
}

#[test]
fn clipboard_focus_policy_through_terminal() {
    let policy = SanitizerPolicy {
        osc52: crate::Osc52Policy::WriteOnlyFocused,
        ..SanitizerPolicy::default()
    };
    let mut t = Terminal::new(5, 40, 100, policy);
    assert!(t.advance(b"\x1b]52;c;aGk=\x07").is_empty());
    t.set_focused(true);
    assert_eq!(
        t.advance(b"\x1b]52;c;aGk=\x07"),
        vec![TermSignal::ClipboardWrite("hi".into())]
    );
}

/// A pane spawns at 24×80 and is then laid out larger in both dimensions: marks recorded
/// before the resize must stay on their rows (`⌘↑/⌘↓`, gutter ticks).
#[test]
fn prompt_marks_survive_growing_rows_and_cols_together() {
    for (rows, cols) in [(45, 120), (30, 100), (12, 60), (45, 60)] {
        for history in [0usize, 10, 40] {
            let mut t = term(24, 80);
            for i in 0..history {
                t.advance(format!("filler {i}\r\n").as_bytes());
            }
            t.advance(b"\x1b]133;A\x07$ one\r\nout\r\n\x1b]133;A\x07$ two\r\n");
            let before: Vec<String> = t
                .prompt_marks()
                .iter()
                .map(|(l, _)| t.line_text(*l as usize))
                .collect();
            assert_eq!(before, vec!["$ one", "$ two"]);
            t.resize(rows, cols);
            let after: Vec<String> = t
                .prompt_marks()
                .iter()
                .map(|(l, _)| {
                    if *l >= 0 {
                        t.line_text(*l as usize)
                    } else {
                        format!("history {l}")
                    }
                })
                .collect();
            assert_eq!(after, before, "history {history}: resize 24x80 -> {rows}x{cols}");
        }
    }
}
