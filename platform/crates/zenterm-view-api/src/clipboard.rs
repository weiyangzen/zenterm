//! Resilient cross-platform clipboard helpers for GPUI views.
//!
//! GPUI 0.2.2 has several Linux clipboard edge cases:
//! - On Wayland, `ALLOWED_TEXT_MIME_TYPES` only accepts lowercase `text/plain;charset=utf-8` and
//!   `UTF8_STRING`, rejecting plain `text/plain`, `text/plain;charset=UTF-8`, `STRING`, and `TEXT`,
//!   and `read()` returns `None` whenever the compositor offer was dropped or not re-announced.
//! - On X11, `get_any()` prioritizes `image/*` atoms ahead of text atoms, so clipboards holding both
//!   an image and text (common in browsers and rich-text apps) return `ClipboardEntry::Image` with
//!   `item.text() == None`, and a failed first `TARGETS` conversion aborts without trying text.
//!
//! When enabled by the desktop runtime ([`enable_linux_cli_fallback`]), these helpers fall back on
//! Linux/FreeBSD to bounded-timeout external clipboard tools (`wl-paste` on Wayland, `xclip`/`xsel`
//! on X11) strictly for plain-text MIME types, preserving image-only clipboard forwarding and never
//! contaminating headless GPUI tests.

use gpui::{App, ClipboardEntry, ClipboardItem};
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
use std::{
    env,
    io::Read as _,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

static LINUX_CLI_FALLBACK: AtomicBool = AtomicBool::new(false);

/// Enable Linux/FreeBSD external clipboard CLI fallback (`wl-paste` / `xclip` / `xsel`).
///
/// Called once during normal desktop app startup so headless `TestAppContext` tests and probes
/// stay completely isolated from the host session clipboard. Can be suppressed via
/// `ZENTERM_DISABLE_CLI_CLIPBOARD=1`.
pub fn enable_linux_cli_fallback() {
    let disabled = std::env::var_os("ZENTERM_DISABLE_CLI_CLIPBOARD")
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    LINUX_CLI_FALLBACK.store(!disabled, Ordering::Relaxed);
}

/// Explicitly toggle the Linux/FreeBSD external clipboard CLI fallback (primarily for tests).
pub fn set_linux_cli_fallback(enabled: bool) {
    LINUX_CLI_FALLBACK.store(enabled, Ordering::Relaxed);
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
fn linux_cli_fallback_enabled() -> bool {
    LINUX_CLI_FALLBACK.load(Ordering::Relaxed)
}

fn has_non_empty_text(item: &ClipboardItem) -> bool {
    item.text().is_some_and(|s| !s.is_empty())
}

fn has_image(item: &ClipboardItem) -> bool {
    item.entries()
        .iter()
        .any(|e| matches!(e, ClipboardEntry::Image(_)))
}

/// Read the platform clipboard as a [`ClipboardItem`] (text or image).
///
/// Order on Linux/FreeBSD:
/// 1. GPUI `CLIPBOARD` if it contains non-empty text (fast path, zero subprocesses).
/// 2. External CLI `CLIPBOARD` plain-text fallback (`wl-paste` / `xclip` / `xsel`) when enabled,
///    recovering Wayland `text/plain` offers and X11 mixed image+text clipboards.
/// 3. GPUI `CLIPBOARD` image entry if present (so genuine image-only clipboards still forward
///    `Ctrl+V` / `0x16` to TUIs instead of pasting stale `PRIMARY` text).
/// 4. GPUI `PRIMARY` selection, then external CLI `PRIMARY` fallback.
pub fn read_clipboard_item(cx: &App) -> Option<ClipboardItem> {
    let clip = cx.read_from_clipboard();
    if let Some(item) = clip.as_ref()
        && has_non_empty_text(item)
    {
        return clip;
    }

    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    if linux_cli_fallback_enabled()
        && let Some(text) = read_linux_cli_text(LinuxSelection::Clipboard)
    {
        return Some(ClipboardItem::new_string(text));
    }

    if let Some(item) = clip
        && has_image(&item)
    {
        return Some(item);
    }

    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    {
        if let Some(primary) = cx.read_from_primary()
            && (has_non_empty_text(&primary) || has_image(&primary))
        {
            return Some(primary);
        }
        if linux_cli_fallback_enabled()
            && let Some(text) = read_linux_cli_text(LinuxSelection::Primary)
        {
            return Some(ClipboardItem::new_string(text));
        }
    }

    None
}

/// Read non-empty plain text from the platform clipboard (for UI text fields and inputs).
pub fn read_clipboard_text(cx: &App) -> Option<String> {
    if let Some(text) = cx
        .read_from_clipboard()
        .and_then(|item| item.text())
        .filter(|s| !s.is_empty())
    {
        return Some(text);
    }

    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    {
        if linux_cli_fallback_enabled()
            && let Some(text) = read_linux_cli_text(LinuxSelection::Clipboard)
        {
            return Some(text);
        }
        if let Some(text) = cx
            .read_from_primary()
            .and_then(|item| item.text())
            .filter(|s| !s.is_empty())
        {
            return Some(text);
        }
        if linux_cli_fallback_enabled()
            && let Some(text) = read_linux_cli_text(LinuxSelection::Primary)
        {
            return Some(text);
        }
    }

    None
}

/// Read non-empty plain text preferring the Linux/FreeBSD `PRIMARY` selection, then `CLIPBOARD`
/// (used for middle-click paste).
pub fn read_primary_text(cx: &App) -> Option<String> {
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    {
        if let Some(text) = cx
            .read_from_primary()
            .and_then(|item| item.text())
            .filter(|s| !s.is_empty())
        {
            return Some(text);
        }
        if linux_cli_fallback_enabled()
            && let Some(text) = read_linux_cli_text(LinuxSelection::Primary)
        {
            return Some(text);
        }
    }

    read_clipboard_text(cx)
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LinuxSelection {
    Clipboard,
    Primary,
}

/// Ordered plain-text MIME types / X11 atoms accepted by the CLI fallback.
/// Binary and image MIME types are deliberately excluded so image-only clipboards return `None`.
#[cfg(any(target_os = "linux", target_os = "freebsd", test))]
const PREFERRED_TEXT_MIMES: &[&str] = &[
    "UTF8_STRING",
    "text/plain;charset=utf-8",
    "text/plain;charset=UTF-8",
    "text/plain",
    "STRING",
    "TEXT",
];

#[cfg(any(target_os = "linux", target_os = "freebsd", test))]
fn pick_preferred_text_mime(offered: &str) -> Option<String> {
    let lines: Vec<&str> = offered
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    for &wanted in PREFERRED_TEXT_MIMES {
        if let Some(&exact) = lines.iter().find(|&&m| m == wanted) {
            return Some(exact.to_owned());
        }
    }
    for &wanted in PREFERRED_TEXT_MIMES {
        if let Some(&ci) = lines.iter().find(|&&m| m.eq_ignore_ascii_case(wanted)) {
            return Some(ci.to_owned());
        }
    }
    None
}

#[cfg(any(target_os = "linux", target_os = "freebsd", test))]
fn decode_clipboard_bytes(bytes: Vec<u8>, target_mime: &str) -> Option<String> {
    if bytes.is_empty() {
        return None;
    }
    let text = match String::from_utf8(bytes) {
        Ok(s) => s,
        Err(err) if target_mime.eq_ignore_ascii_case("STRING") => {
            err.into_bytes().into_iter().map(char::from).collect()
        }
        Err(_) => return None,
    };
    let normalized = text.replace("\r\n", "\n");
    (!normalized.is_empty()).then_some(normalized)
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
const CLI_CLIPBOARD_TIMEOUT: Duration = Duration::from_millis(250);

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
const CLI_CLIPBOARD_MAX_BYTES: u64 = 4 * 1024 * 1024;

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
fn run_cmd_with_timeout(program: &str, args: &[&str], timeout: Duration) -> Option<Vec<u8>> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let stdout = child.stdout.take()?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.take(CLI_CLIPBOARD_MAX_BYTES).read_to_end(&mut buf);
        let _ = tx.send(buf);
    });

    let deadline = Instant::now() + timeout;
    let success = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };
    if !success {
        return None;
    }
    let remaining = deadline
        .saturating_duration_since(Instant::now())
        .max(Duration::from_millis(20));
    rx.recv_timeout(remaining).ok()
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
fn read_wayland_cli_text(selection: LinuxSelection) -> Option<String> {
    let list_args: &[&str] = match selection {
        LinuxSelection::Clipboard => &["--list-types"],
        LinuxSelection::Primary => &["--primary", "--list-types"],
    };
    let offered_bytes = run_cmd_with_timeout("wl-paste", list_args, CLI_CLIPBOARD_TIMEOUT)?;
    let offered = String::from_utf8_lossy(&offered_bytes);
    let mime = pick_preferred_text_mime(&offered)?;
    let bytes = match selection {
        LinuxSelection::Clipboard => run_cmd_with_timeout(
            "wl-paste",
            &["--no-newline", "--type", &mime],
            CLI_CLIPBOARD_TIMEOUT,
        )?,
        LinuxSelection::Primary => run_cmd_with_timeout(
            "wl-paste",
            &["--primary", "--no-newline", "--type", &mime],
            CLI_CLIPBOARD_TIMEOUT,
        )?,
    };
    decode_clipboard_bytes(bytes, &mime)
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
fn read_x11_cli_text(selection: LinuxSelection) -> Option<String> {
    let xclip_sel = match selection {
        LinuxSelection::Clipboard => "clipboard",
        LinuxSelection::Primary => "primary",
    };
    if let Some(targets_bytes) = run_cmd_with_timeout(
        "xclip",
        &["-o", "-selection", xclip_sel, "-t", "TARGETS"],
        CLI_CLIPBOARD_TIMEOUT,
    ) {
        let offered = String::from_utf8_lossy(&targets_bytes);
        if let Some(mime) = pick_preferred_text_mime(&offered)
            && let Some(bytes) = run_cmd_with_timeout(
                "xclip",
                &["-o", "-selection", xclip_sel, "-t", &mime],
                CLI_CLIPBOARD_TIMEOUT,
            )
            && let Some(text) = decode_clipboard_bytes(bytes, &mime)
        {
            return Some(text);
        }
        // TARGETS succeeded but offered no text format (e.g. image-only clipboard).
        return None;
    }

    // Some X11 selection owners omit TARGETS; try UTF8_STRING directly, then xsel.
    if let Some(bytes) = run_cmd_with_timeout(
        "xclip",
        &["-o", "-selection", xclip_sel, "-t", "UTF8_STRING"],
        CLI_CLIPBOARD_TIMEOUT,
    ) && let Some(text) = decode_clipboard_bytes(bytes, "UTF8_STRING")
    {
        return Some(text);
    }

    let xsel_flag = match selection {
        LinuxSelection::Clipboard => "-ob",
        LinuxSelection::Primary => "-op",
    };
    let bytes = run_cmd_with_timeout("xsel", &[xsel_flag], CLI_CLIPBOARD_TIMEOUT)?;
    decode_clipboard_bytes(bytes, "UTF8_STRING")
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
fn read_linux_cli_text(selection: LinuxSelection) -> Option<String> {
    let has_wayland = env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());
    let has_x11 = env::var_os("DISPLAY").is_some_and(|v| !v.is_empty());

    if has_wayland && let Some(text) = read_wayland_cli_text(selection) {
        return Some(text);
    }
    if has_x11 && let Some(text) = read_x11_cli_text(selection) {
        return Some(text);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_preferred_plain_text_mime_and_ignores_image_only() {
        assert_eq!(
            pick_preferred_text_mime("image/png\nimage/jpeg\n"),
            None,
            "image-only clipboard must not return a text MIME"
        );
        assert_eq!(
            pick_preferred_text_mime("image/png\ntext/plain\n"),
            Some("text/plain".to_owned()),
            "mixed image+text clipboard must recover text/plain"
        );
        assert_eq!(
            pick_preferred_text_mime("text/plain\ntext/plain;charset=UTF-8\n"),
            Some("text/plain;charset=UTF-8".to_owned())
        );
        assert_eq!(
            pick_preferred_text_mime("text/plain\nUTF8_STRING\ntext/plain;charset=utf-8\n"),
            Some("UTF8_STRING".to_owned())
        );
        assert_eq!(
            pick_preferred_text_mime("TEXT/PLAIN;CHARSET=UTF-8\n"),
            Some("TEXT/PLAIN;CHARSET=UTF-8".to_owned())
        );
    }

    #[test]
    fn decodes_utf8_crlf_and_latin1_string() {
        assert_eq!(
            decode_clipboard_bytes(b"hello\r\nworld".to_vec(), "text/plain"),
            Some("hello\nworld".to_owned())
        );
        assert_eq!(decode_clipboard_bytes(Vec::new(), "UTF8_STRING"), None);
        assert_eq!(
            decode_clipboard_bytes(vec![0xe9], "UTF8_STRING"),
            None,
            "invalid UTF-8 under UTF8_STRING must be rejected"
        );
        assert_eq!(
            decode_clipboard_bytes(vec![0x63, 0x61, 0x66, 0xe9], "STRING"),
            Some("caf\u{00e9}".to_owned()),
            "X11 STRING atom decodes as ISO-8859-1"
        );
    }

    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    #[test]
    fn timeout_kills_hung_command_cleanly() {
        let start = Instant::now();
        let res = run_cmd_with_timeout("sleep", &["5"], Duration::from_millis(60));
        assert!(res.is_none());
        assert!(start.elapsed() < Duration::from_secs(2));
    }
}
