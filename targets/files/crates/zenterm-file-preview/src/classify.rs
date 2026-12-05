//! Pure routing decision: which preview renders a file.

use crate::highlight::{detect_by_path, detect_by_shebang};

/// Files larger than this are not previewed (except CSV, which streams).
pub const MAX_PREVIEW_BYTES: u64 = 10 * 1024 * 1024;
/// How many leading bytes [`classify`] wants to sniff (callers may pass less).
pub const SNIFF_BYTES: usize = 8 * 1024;
/// Language reported for plain text with no grammar.
pub const PLAIN_TEXT: &str = "text";

/// How a file is previewed.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum PreviewKind {
    /// Text, highlighted as `lang` (a canonical name from
    /// [`crate::supported_languages`], or [`PLAIN_TEXT`]).
    Code { lang: String },
    /// Markdown document.
    Markdown,
    /// CSV/TSV table (at most [`crate::CSV_STREAM_CAP`] is read, whatever the size).
    Csv,
    /// PNG/JPEG/GIF/WebP raster image.
    Image,
    /// SVG/SVGZ vector image (rasterized offline).
    Svg,
    /// Non-text content (hex dump).
    Binary,
    /// Over [`MAX_PREVIEW_BYTES`].
    TooLarge,
    /// Zero-length file.
    Empty,
}

fn extension(path: &str) -> String {
    let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
    match file.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => ext.to_ascii_lowercase(),
        _ => String::new(),
    }
}

fn is_raster_magic(head: &[u8]) -> bool {
    head.starts_with(b"\x89PNG\r\n\x1a\n")
        || head.starts_with(b"\xFF\xD8\xFF")
        || head.starts_with(b"GIF87a")
        || head.starts_with(b"GIF89a")
        || (head.len() >= 12 && &head[..4] == b"RIFF" && &head[8..12] == b"WEBP")
}

/// `<svg` as the first element (after an optional BOM, XML declaration,
/// comments and doctype).
fn looks_like_svg(head: &[u8]) -> bool {
    let s = String::from_utf8_lossy(&head[..head.len().min(SNIFF_BYTES)]);
    let mut rest = s.trim_start_matches('\u{FEFF}').trim_start();
    loop {
        if rest.starts_with("<svg") {
            return true;
        }
        let skip = if rest.starts_with("<?") {
            rest.find("?>").map(|i| i + 2)
        } else if rest.starts_with("<!--") {
            rest.find("-->").map(|i| i + 3)
        } else if rest.starts_with("<!") {
            rest.find('>').map(|i| i + 1)
        } else {
            None
        };
        match skip {
            Some(n) => rest = rest[n..].trim_start(),
            None => return false,
        }
    }
}

/// Binary sniffing: any NUL byte, invalid UTF-8 (a sequence cut off at the end
/// of `head` is fine), or more than 10% control characters other than
/// whitespace/escape.
fn looks_binary(head: &[u8]) -> bool {
    if head.contains(&0) {
        return true;
    }
    if let Err(e) = std::str::from_utf8(head)
        && e.error_len().is_some()
    {
        return true;
    }
    let controls = head
        .iter()
        .filter(|&&b| (b < 0x20 && !matches!(b, b'\n' | b'\r' | b'\t' | 0x0C | 0x1B)) || b == 0x7F)
        .count();
    controls * 10 > head.len()
}

/// Decide the preview for `path` given its first bytes (`head`, ideally
/// [`SNIFF_BYTES`]) and total `size`.
///
/// Precedence: CSV by extension (streams, any size) → [`PreviewKind::TooLarge`]
/// over 10 MiB → [`PreviewKind::Empty`] → raster magic → SVG (extension or
/// content) → binary sniff → Markdown → language by file name/extension or
/// shebang → plain text.
pub fn classify(path: &str, head: &[u8], size: u64) -> PreviewKind {
    let ext = extension(path);
    let is_csv = matches!(ext.as_str(), "csv" | "tsv");
    if is_csv && size > 0 && !head.contains(&0) {
        return PreviewKind::Csv;
    }
    if size > MAX_PREVIEW_BYTES {
        return PreviewKind::TooLarge;
    }
    if size == 0 || head.is_empty() {
        return PreviewKind::Empty;
    }
    if is_raster_magic(head) {
        return PreviewKind::Image;
    }
    if ext == "svgz" && head.starts_with(&[0x1f, 0x8b]) {
        return PreviewKind::Svg;
    }
    if looks_binary(head) {
        return PreviewKind::Binary;
    }
    if ext == "svg" || looks_like_svg(head) {
        return PreviewKind::Svg;
    }
    if matches!(ext.as_str(), "md" | "markdown" | "mdown" | "mkd" | "mkdn" | "mdx") {
        return PreviewKind::Markdown;
    }
    let lang = detect_by_path(path)
        .or_else(|| detect_by_shebang(head))
        .map_or(PLAIN_TEXT, |l| l.name);
    PreviewKind::Code {
        lang: lang.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(l: &str) -> PreviewKind {
        PreviewKind::Code { lang: l.into() }
    }

    #[test]
    fn routing() {
        assert_eq!(classify("a.rs", b"fn main(){}", 11), code("rust"));
        assert_eq!(classify("README.md", b"# x", 3), PreviewKind::Markdown);
        assert_eq!(classify("d.csv", b"a,b\n1,2", 7), PreviewKind::Csv);
        assert_eq!(classify("p.png", b"\x89PNG\r\n\x1a\n", 100), PreviewKind::Image);
        assert_eq!(classify("photo", b"\xFF\xD8\xFF\xE0", 100), PreviewKind::Image);
        assert_eq!(
            classify("x.webp", b"RIFF\0\0\0\0WEBPVP8 ", 100),
            PreviewKind::Image
        );
        assert_eq!(classify("i.svg", b"<svg", 4), PreviewKind::Svg);
        assert_eq!(
            classify(
                "logo",
                b"\xEF\xBB\xBF<?xml version='1.0'?>\n<!-- c --><!DOCTYPE svg><svg>",
                60
            ),
            PreviewKind::Svg
        );
        assert_eq!(classify("b.bin", b"\x00\x01\x02\x03\xff", 5), PreviewKind::Binary);
        assert_eq!(
            classify("huge.log", b"x", 11 * 1024 * 1024),
            PreviewKind::TooLarge
        );
        assert_eq!(classify("e.txt", b"", 0), PreviewKind::Empty);
        assert_eq!(classify("notes.txt", b"hello", 5), code(PLAIN_TEXT));
        assert_eq!(
            classify("run", b"#!/usr/bin/env python3\nprint()", 30),
            code("python")
        );
        assert_eq!(classify("/home/u/.zshrc", b"export A=1", 10), code("bash"));
        assert_eq!(classify("Makefile", b"all:\n\ttrue", 10), code("make"));
    }

    #[test]
    fn csv_streams_at_any_size() {
        assert_eq!(classify("big.csv", b"a,b\n", 50 * 1024 * 1024), PreviewKind::Csv);
        assert_eq!(classify("d.tsv", b"a\tb\n", 9), PreviewKind::Csv);
        assert_eq!(classify("bad.csv", b"\0\0\0", 3), PreviewKind::Binary);
    }

    #[test]
    fn utf8_cut_at_head_end_is_text() {
        let mut head = "héllo ".repeat(10).into_bytes();
        head.push(0xC3); // first byte of a 2-byte sequence, cut off
        assert_eq!(classify("a.txt", &head, 1000), code(PLAIN_TEXT));
        assert_eq!(classify("a.txt", b"ab\xffcd", 5), PreviewKind::Binary);
        assert_eq!(classify("a.txt", b"\x01\x02\x03\x04abc", 7), PreviewKind::Binary);
        assert_eq!(classify("log.txt", b"\x1b[31mred\x1b[0m\n", 14), code(PLAIN_TEXT));
    }

    #[test]
    fn misnamed_image_falls_back_to_content() {
        assert_eq!(classify("fake.png", b"just text", 9), code(PLAIN_TEXT));
        assert_eq!(classify(".md", b"x", 1), code(PLAIN_TEXT));
    }
}
