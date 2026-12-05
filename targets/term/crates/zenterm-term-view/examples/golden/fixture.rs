//! Deterministic PTY byte stream for the golden scenes: a zsh session with zenterm shell
//! integration (OSC 7 + OSC 16162) — an `ls -l --color` block (exit 0, CJK file names), a
//! failing `cargo test` block with a box-drawing summary (exit 101), and a running `claude`
//! session framed in rounded box drawing with a CJK line, under a Powerline prompt.
use unicode_width::UnicodeWidthStr;

/// Fixed home directory (never the real one).
pub const HOME: &str = "/Users/zen";
/// Fixed working directory.
pub const CWD: &str = "/Users/zen/Github/zenterm";

const ESC: &str = "\x1b";
const RESET: &str = "\x1b[0m";

fn osc(s: &str) -> String {
    format!("{ESC}]{s}\x07")
}

/// Powerline prompt: ` ~/Github/zenterm ` on blue, ` ⎇ main ` on green (inverse video, so the
/// label uses the canvas colour in both themes), then the command.
fn prompt(cmd: &str) -> String {
    format!(
        "{ready}{ESC}[34;7m  ~/Github/zenterm {ESC}[27;34;42m\u{E0B0}{ESC}[49;32;7m ⎇ main {RESET}{ESC}[32m\u{E0B0}{RESET} {cmd}",
        ready = osc("16162;ready"),
    )
}

fn running(cmd: &str) -> String {
    format!("\r\n{}", osc(&format!("16162;running;{{\"cmd\":\"{cmd}\"}}")))
}

fn exit(code: i32) -> String {
    osc(&format!("16162;exit;{{\"code\":{code}}}"))
}

/// A frame around pre-coloured `lines` (`inner` cells wide, measured without SGR), with an
/// optional title; rounded `╭╮╰╯` or square `┌┐└┘` corners.
fn boxed(lines: &[String], inner: usize, color: &str, title: &str, rounded: bool) -> String {
    let (tl, tr, bl, br) = if rounded {
        ('╭', '╮', '╰', '╯')
    } else {
        ('┌', '┐', '└', '┘')
    };
    let head = if title.is_empty() {
        String::new()
    } else {
        format!("─ {title} ")
    };
    let rest = inner + 2 - UnicodeWidthStr::width(head.as_str());
    let mut out = format!("{color}{tl}{head}{}{tr}{RESET}\r\n", "─".repeat(rest));
    for l in lines {
        let w = UnicodeWidthStr::width(strip_sgr(l).as_str());
        out.push_str(&format!(
            "{color}│{RESET} {l}{} {color}│{RESET}\r\n",
            " ".repeat(inner.saturating_sub(w))
        ));
    }
    out.push_str(&format!("{color}{bl}{}{br}{RESET}\r\n", "─".repeat(inner + 2)));
    out
}

/// The session transcript. `typed` is what sits on the live `claude` input line.
pub fn script(typed: &str) -> Vec<u8> {
    let mut s = String::new();
    s.push_str(&osc(&format!("7;file://zen-mbp{CWD}")));
    s.push_str(&osc("16162;meta;{\"shell\":\"zsh\",\"hascurcwd\":true}"));

    // Block 1: ls -l --color (exit 0).
    s.push_str(&prompt("ls -l --color"));
    s.push_str(&running("ls -l --color"));
    let ls = [
        (
            "drwxr-xr-x",
            "14",
            "448",
            "Dec  5 09:12",
            "\x1b[1;34mblueprints\x1b[0m/",
        ),
        (
            "drwxr-xr-x",
            " 9",
            "288",
            "Dec  5 09:40",
            "\x1b[1;34mplatform\x1b[0m/",
        ),
        (
            "drwxr-xr-x",
            " 5",
            "160",
            "Dec  5 10:02",
            "\x1b[1;34mtargets\x1b[0m/",
        ),
        ("-rw-r--r--", " 1", "1.2K", "Dec  5 08:55", "Cargo.toml"),
        (
            "-rwxr-xr-x",
            " 1",
            "812",
            "Dec  4 18:20",
            "\x1b[1;32mbuild.sh\x1b[0m*",
        ),
        (
            "lrwxr-xr-x",
            " 1",
            "12",
            "Dec  1 11:03",
            "\x1b[36mdocs\x1b[0m -> blueprints/",
        ),
        ("-rw-r--r--", " 1", "18K", "Dec  3 16:47", "设计文档.md"),
        (
            "-rw-r--r--",
            " 1",
            "2.4M",
            "Dec  5 09:58",
            "\x1b[35m截图 2026-12-05.png\x1b[0m",
        ),
        (
            "-rw-r--r--",
            " 1",
            "31M",
            "Dec  2 21:14",
            "\x1b[1;31mrelease.tar.gz\x1b[0m",
        ),
    ];
    s.push_str("total 96\r\n");
    for (perm, links, size, date, name) in ls {
        s.push_str(&format!(
            "{perm}  {links} zen  staff  {size:>4} {date} {name}\r\n"
        ));
    }
    s.push_str(&exit(0));

    // Block 2: failing cargo test with a box-drawing summary (exit 101).
    s.push_str(&prompt("cargo test -p zenterm-cwd"));
    s.push_str(&running("cargo test -p zenterm-cwd"));
    s.push_str(
        "\x1b[1;32m   Compiling\x1b[0m zenterm-cwd v0.1.0 (~/Github/zenterm/platform/crates/zenterm-cwd)\r\n",
    );
    s.push_str(
        "\x1b[1;32m    Finished\x1b[0m `test` profile [unoptimized + debuginfo] target(s) in 2.31s\r\n",
    );
    s.push_str(
        "\x1b[1;32m     Running\x1b[0m unittests src/lib.rs (target/debug/deps/zenterm_cwd-3f2a9c)\r\n\r\n",
    );
    s.push_str("running 4 tests\r\n");
    for (name, ok) in [
        ("osc7::parses_percent_encoding", true),
        ("osc7::rejects_foreign_host", true),
        ("resolve::prefers_focused_terminal", true),
        ("resolve::never_silent_home", false),
    ] {
        let verdict = if ok {
            "\x1b[32mok\x1b[0m"
        } else {
            "\x1b[1;31mFAILED\x1b[0m"
        };
        s.push_str(&format!("test {name} ... {verdict}\r\n"));
    }
    s.push_str("\r\n");
    let failure = [
        "\x1b[1mresolve::never_silent_home\x1b[0m".to_owned(),
        "  assertion `left == right` failed".to_owned(),
        "    left: \x1b[31mHome\x1b[0m".to_owned(),
        "   right: \x1b[32mWorkspaceRoot\x1b[0m".to_owned(),
    ];
    s.push_str(&boxed(&failure, 52, "\x1b[31m", "failures", false));
    s.push_str("test result: \x1b[1;31mFAILED\x1b[0m. 3 passed; 1 failed; 0 ignored; finished in 0.04s\r\n");
    s.push_str("\x1b[1;31merror\x1b[0m: test failed, to rerun pass `-p zenterm-cwd --lib`\r\n");
    s.push_str(&exit(101));

    // Block 3: claude, still running.
    s.push_str(&prompt("claude"));
    s.push_str(&running("claude"));
    s.push_str("\r\n");
    let welcome = [
        "\x1b[38;5;173m✻\x1b[0m Welcome to \x1b[1mClaude Code\x1b[0m".to_owned(),
        String::new(),
        "  /help for help · /status for your current setup".to_owned(),
        "  cwd: ~/Github/zenterm".to_owned(),
        "  你好！今天想一起构建什么？".to_owned(),
    ];
    s.push_str(&boxed(&welcome, 54, "\x1b[38;5;173m", "", true));
    s.push_str("\r\n");
    s.push_str(&boxed(
        &[format!("\x1b[2m>\x1b[0m {typed}")],
        54,
        "\x1b[2m",
        "",
        true,
    ));
    s.push_str("\x1b[2m  ⏵⏵ accept edits on (shift+tab to cycle)\x1b[0m");
    // Park the cursor at the end of the typed input inside the input frame.
    let col = 4 + UnicodeWidthStr::width(typed);
    s.push_str(&format!("\x1b[2A\r\x1b[{col}C"));
    s.into_bytes()
}

/// Remove `ESC [ … m` sequences.
fn strip_sgr(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            for d in chars.by_ref() {
                if d == 'm' {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}
