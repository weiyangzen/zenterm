//! Hex dump and text tail for binary / oversize files.

use std::fmt::Write as _;

/// Bytes shown per hex-dump line.
pub const HEX_BYTES_PER_LINE: usize = 16;

/// Canonical `hexdump -C` style lines for the first `max_lines * 16` bytes:
/// `00000010  00 01 61 62 63 00 00 00  00 00 00 00 00 00 00 00  |..abc...........|`.
pub fn hex_dump(bytes: &[u8], max_lines: usize) -> Vec<String> {
    bytes
        .chunks(HEX_BYTES_PER_LINE)
        .take(max_lines)
        .enumerate()
        .map(|(i, chunk)| {
            let mut line = String::with_capacity(80);
            let _ = write!(line, "{:08x} ", i * HEX_BYTES_PER_LINE);
            for col in 0..HEX_BYTES_PER_LINE {
                if col % 8 == 0 {
                    line.push(' ');
                }
                match chunk.get(col) {
                    Some(b) => {
                        let _ = write!(line, "{b:02x} ");
                    }
                    None => line.push_str("   "),
                }
            }
            line.push_str(" |");
            line.extend(chunk.iter().map(|&b| {
                if b.is_ascii_graphic() || b == b' ' {
                    b as char
                } else {
                    '.'
                }
            }));
            line.push('|');
            line
        })
        .collect()
}

/// The last `max_lines` lines of `bytes` as lossy UTF-8 (for previewing the
/// tail of an oversize log that was read with a bounded range).
pub fn tail_text(bytes: &[u8], max_lines: usize) -> String {
    if max_lines == 0 {
        return String::new();
    }
    let body = bytes.strip_suffix(b"\n").unwrap_or(bytes);
    let start = body
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, b)| **b == b'\n')
        .nth(max_lines - 1)
        .map_or(0, |(i, _)| i + 1);
    String::from_utf8_lossy(&bytes[start..]).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dump_format() {
        let lines = hex_dump(b"\x00\x01abc", 4);
        assert_eq!(lines.len(), 1);
        assert_eq!(
            lines[0],
            "00000000  00 01 61 62 63                                    |..abc|"
        );
        let full: Vec<u8> = (0u8..40).collect();
        let lines = hex_dump(&full, 2);
        assert_eq!(lines.len(), 2);
        assert!(lines[1].starts_with("00000010  10 11 12 13 14 15 16 17  18 19"));
        assert!(hex_dump(b"", 3).is_empty());
    }

    #[test]
    fn tail() {
        assert_eq!(tail_text(b"a\nb\nc\n", 2), "b\nc\n");
        assert_eq!(tail_text(b"a\nb\nc", 2), "b\nc");
        assert_eq!(tail_text(b"a\nb", 5), "a\nb");
        assert_eq!(tail_text(b"a", 0), "");
    }
}
