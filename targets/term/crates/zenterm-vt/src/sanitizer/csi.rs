//! CSI classification: which complete CSI sequences are report requests that must never reach
//! the VT core (they would make it write window geometry or the title into the shell's stdin).

use crate::types::BlockedKind;

const WINDOW_REPORT: &[BlockedKind] = &[BlockedKind::CsiWindowReport];
const TITLE_REPORT: &[BlockedKind] = &[BlockedKind::CsiWindowReport, BlockedKind::TitleReport];

/// Fast-path check on `s` (which starts at an ESC): the length of a complete CSI made only of
/// parameter/intermediate bytes whose final byte is not `t`, i.e. one the state machine would
/// forward verbatim. `None` means "take the slow path" (not a CSI, contains controls, `t`
/// final, longer than [`MAX_CSI_BYTES`](super::MAX_CSI_BYTES), or split at the slice end).
#[inline]
pub(super) fn benign_len(s: &[u8]) -> Option<usize> {
    if s.get(1) != Some(&b'[') {
        return None;
    }
    let limit = s.len().min(super::MAX_CSI_BYTES);
    for (i, &b) in s.iter().enumerate().take(limit).skip(2) {
        match b {
            0x20..=0x3f => {}
            b't' => return None,
            0x40..=0x7e => return Some(i + 1),
            _ => return None,
        }
    }
    None
}

/// `seq` is a complete CSI (`ESC [` params/intermediates final). Returns the blocked kinds when
/// it is an XTWINOPS report request:
/// `11` (state), `13` (position), `14`/`15`/`16` (pixel sizes), `18`/`19` (char sizes) and the
/// title/icon readbacks `20`/`21`.
pub(super) fn blocked_report(seq: &[u8]) -> Option<&'static [BlockedKind]> {
    let (&final_byte, body) = seq.get(2..)?.split_last()?;
    if final_byte != b't' {
        return None;
    }
    // Private-marker (`CSI > … t`, xterm title modes) and intermediate (`CSI SP t`, DECSWBV)
    // forms are different controls.
    if matches!(body.first(), Some(0x3c..=0x3f)) || body.iter().any(|b| (0x20..=0x2f).contains(b)) {
        return None;
    }
    let first = body.split(|&b| b == b';' || b == b':').next().unwrap_or_default();
    let mut value: u32 = 0;
    for &b in first {
        if !b.is_ascii_digit() {
            return None;
        }
        value = value.saturating_mul(10).saturating_add(u32::from(b - b'0'));
    }
    match value {
        20 | 21 => Some(TITLE_REPORT),
        11 | 13 | 14 | 15 | 16 | 18 | 19 => Some(WINDOW_REPORT),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_blocked() {
        for seq in [
            &b"\x1b[21t"[..],
            b"\x1b[20t",
            b"\x1b[18t",
            b"\x1b[14t",
            b"\x1b[13t",
            b"\x1b[14;2t",
            b"\x1b[019t",
        ] {
            assert!(blocked_report(seq).is_some(), "{seq:?}");
        }
        assert_eq!(blocked_report(b"\x1b[21t"), Some(TITLE_REPORT));
    }

    #[test]
    fn fast_path_only_takes_plain_complete_csis() {
        assert_eq!(benign_len(b"\x1b[31mabc"), Some(5));
        assert_eq!(benign_len(b"\x1b[?2004h"), Some(8));
        assert_eq!(benign_len(b"\x1b[ q"), Some(4));
        for slow in [
            &b"\x1b[21t"[..],
            b"\x1b[8;1;1t",
            b"\x1b[3",
            b"\x1b[3\nm",
            b"\x1b]0;x",
            b"\x1b",
            b"\x1b[\x1b[m",
        ] {
            assert_eq!(benign_len(slow), None, "{slow:?}");
        }
        let mut long = b"\x1b[".to_vec();
        long.extend(std::iter::repeat_n(b'1', 300));
        long.push(b'm');
        assert_eq!(benign_len(&long), None);
    }

    #[test]
    fn benign_passes() {
        for seq in [
            &b"\x1b[8;24;80t"[..],
            b"\x1b[22;0t",
            b"\x1b[23t",
            b"\x1b[t",
            b"\x1b[>21t",
            b"\x1b[21 t",
            b"\x1b[31m",
        ] {
            assert!(blocked_report(seq).is_none(), "{seq:?}");
        }
    }
}
