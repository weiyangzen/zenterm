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
            b'J' | b'l' if core_fix(&s[..=i]).is_some() => return None,
            0x40..=0x7e => return Some(i + 1),
            _ => return None,
        }
    }
    None
}

/// A conformance repair the terminal applies right after the VT core executed a sequence
/// (alacritty_terminal 0.26 deviates from DEC/xterm behaviour for these).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CoreFix {
    /// `CSI 1 J` (erase above): the core skips the screen's top row when the cursor is on
    /// row 1 (off-by-one), so that row must be erased too.
    EraseAbove,
    /// `CSI ? 6 l` (DECRST origin mode): DEC/xterm home the cursor, the core does not.
    OriginReset,
}

/// The parameters of a complete CSI `seq` as numbers (empty/garbled parameters are 0).
fn params(body: &[u8]) -> impl Iterator<Item = u32> + '_ {
    body.split(|&b| b == b';').map(|p| {
        p.iter().take_while(|b| b.is_ascii_digit()).fold(0u32, |v, &b| {
            v.saturating_mul(10).saturating_add(u32::from(b - b'0'))
        })
    })
}

/// `seq` is a complete CSI. Returns the repair to apply after the core executed it, if any.
/// Cheap for every other sequence: only the final bytes `J` and `l` are inspected further.
pub(crate) fn core_fix(seq: &[u8]) -> Option<CoreFix> {
    let (&final_byte, body) = seq.get(2..)?.split_last()?;
    if !matches!(final_byte, b'J' | b'l') || body.iter().any(|b| (0x20..=0x2f).contains(b)) {
        return None;
    }
    match (final_byte, body.first()) {
        (b'J', Some(b'0'..=b'9')) if params(body).next() == Some(1) => Some(CoreFix::EraseAbove),
        (b'l', Some(b'?')) if params(&body[1..]).any(|p| p == 6) => Some(CoreFix::OriginReset),
        _ => None,
    }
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
    fn core_fixes_are_classified_and_leave_the_fast_path() {
        assert_eq!(core_fix(b"\x1b[1J"), Some(CoreFix::EraseAbove));
        assert_eq!(core_fix(b"\x1b[01J"), Some(CoreFix::EraseAbove));
        assert_eq!(core_fix(b"\x1b[?6l"), Some(CoreFix::OriginReset));
        assert_eq!(core_fix(b"\x1b[?1;6l"), Some(CoreFix::OriginReset));
        for none in [
            &b"\x1b[J"[..],
            b"\x1b[0J",
            b"\x1b[2J",
            b"\x1b[?1J",
            b"\x1b[6l",
            b"\x1b[?6h",
            b"\x1b[?16l",
            b"\x1b[?1049l",
            b"\x1b[1 J",
            b"\x1b[31m",
        ] {
            assert_eq!(core_fix(none), None, "{none:?}");
        }
        assert_eq!(benign_len(b"\x1b[1Jx"), None);
        assert_eq!(benign_len(b"\x1b[?6lx"), None);
        assert_eq!(benign_len(b"\x1b[2Jx"), Some(4));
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
