//! Public value types shared by the sanitizer, the terminal and the pipeline.

use zenterm_view_api::ShellState;

/// OSC 52 clipboard policy (single source of truth lives in `zenterm-config`).
pub use zenterm_config::Osc52Policy;

/// Default decoded-size cap for OSC 52 clipboard writes (64 KiB, threat model T-02).
pub const DEFAULT_OSC52_MAX_BYTES: usize = 64 * 1024;

/// Tunables for the [`Sanitizer`](crate::Sanitizer).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SanitizerPolicy {
    /// What OSC 52 clipboard *writes* may do. Readback (`?`) is blocked unconditionally.
    pub osc52: Osc52Policy,
    /// Largest decoded OSC 52 payload accepted; larger writes are dropped whole.
    pub osc52_max_bytes: usize,
    /// Whether `file:` OSC 8 links survive (as [`LinkVerdict::Confirm`](crate::LinkVerdict)).
    pub allow_file_links: bool,
}

impl Default for SanitizerPolicy {
    fn default() -> Self {
        Self {
            osc52: Osc52Policy::WriteOnly,
            osc52_max_bytes: DEFAULT_OSC52_MAX_BYTES,
            allow_file_links: false,
        }
    }
}

/// Why the sanitizer refused a sequence. Blocked sequences never reach the VT core and never
/// produce a reply on the PTY.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BlockedKind {
    /// OSC 52 clipboard readback query (`?`), blocked unconditionally.
    Osc52Read,
    /// OSC 52 write larger than the policy cap (dropped whole, never truncated).
    Osc52Oversize,
    /// OSC 8 hyperlink whose target scheme is not allowed (or whose URI is too long).
    Osc8Scheme,
    /// CSI window/size report request (`CSI 11/13/14/15/16/18/19/20/21 t`).
    CsiWindowReport,
    /// DECRQSS (`DCS $ q … ST`) status-string request.
    Decrqss,
    /// Title readback (`CSI 20 t` / `CSI 21 t`); reported together with [`Self::CsiWindowReport`].
    TitleReport,
    /// An OSC payload (hyperlink URI, cwd report) carried control characters.
    ControlCharsInOsc,
    /// OSC 4/5/10–19 colour query (`?`), which would reply into the shell's stdin.
    ColorQuery,
    /// OSC 7 payload that is not a valid `file://` URL (non-control-char reasons).
    Osc7Invalid,
    /// An OSC payload exceeded its bounded buffer and was discarded up to its terminator.
    OscOverflow,
    /// DCS/SOS/PM/APC string (other than DECRQSS); dropped, never interpreted.
    StringSequence,
    /// OSC 16162 `zt` in-band request with a verb outside view/edit/notify/badge/focus.
    ZtVerbDenied,
}

impl BlockedKind {
    /// The variant name (used by fixtures and logs).
    pub fn name(self) -> &'static str {
        match self {
            Self::Osc52Read => "Osc52Read",
            Self::Osc52Oversize => "Osc52Oversize",
            Self::Osc8Scheme => "Osc8Scheme",
            Self::CsiWindowReport => "CsiWindowReport",
            Self::Decrqss => "Decrqss",
            Self::TitleReport => "TitleReport",
            Self::ControlCharsInOsc => "ControlCharsInOsc",
            Self::ColorQuery => "ColorQuery",
            Self::Osc7Invalid => "Osc7Invalid",
            Self::OscOverflow => "OscOverflow",
            Self::StringSequence => "StringSequence",
            Self::ZtVerbDenied => "ZtVerbDenied",
        }
    }
}

/// Semantic prompt marks (OSC 133 `A`/`B`/`C`/`D`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PromptMark {
    /// `A`: the prompt starts.
    PromptStart,
    /// `B`: the prompt ended, user input starts.
    CommandStart,
    /// `C`: the command was submitted, output starts.
    OutputStart,
    /// `D[;exit]`: the command finished.
    CommandEnd {
        /// Exit status, when reported.
        exit: Option<i32>,
    },
}

impl PromptMark {
    /// The OSC 133 letter of this mark.
    pub fn letter(self) -> char {
        match self {
            Self::PromptStart => 'A',
            Self::CommandStart => 'B',
            Self::OutputStart => 'C',
            Self::CommandEnd { .. } => 'D',
        }
    }
}

/// Something the sanitizer extracted from the byte stream for the host to act on.
#[derive(Clone, Debug, PartialEq)]
pub enum TermSignal {
    /// OSC 7 working-directory report (validated via `zenterm_cwd::osc7`).
    Cwd {
        /// Host part of the `file://` URL (`None` when empty).
        host: Option<String>,
        /// Decoded absolute path.
        path: String,
    },
    /// OSC 16162 `ready` / `running` / `exit`.
    Shell(ShellState),
    /// OSC 16162 `meta;{json}` (always a JSON object).
    ShellMeta(serde_json::Value),
    /// OSC 133 semantic prompt mark.
    Prompt(PromptMark),
    /// OSC 52 clipboard write, decoded, within the cap.
    ClipboardWrite(String),
    /// OSC 0/2 window title, control characters stripped, at most 256 chars.
    Title(String),
    /// BEL rang.
    Bell,
    /// OSC 16162 `zt;{json}` in-band request (verb already allow-listed).
    ZtRequest(serde_json::Value),
    /// A sequence was refused.
    Blocked(BlockedKind),
}

impl TermSignal {
    /// The variant name (used by fixtures and logs).
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Cwd { .. } => "Cwd",
            Self::Shell(_) => "Shell",
            Self::ShellMeta(_) => "ShellMeta",
            Self::Prompt(_) => "Prompt",
            Self::ClipboardWrite(_) => "ClipboardWrite",
            Self::Title(_) => "Title",
            Self::Bell => "Bell",
            Self::ZtRequest(_) => "ZtRequest",
            Self::Blocked(_) => "Blocked",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_policy_matches_contract() {
        let p = SanitizerPolicy::default();
        assert_eq!(p.osc52, Osc52Policy::WriteOnly);
        assert_eq!(p.osc52_max_bytes, 65536);
        assert!(!p.allow_file_links);
    }

    #[test]
    fn names_are_variant_names() {
        assert_eq!(BlockedKind::Osc52Read.name(), "Osc52Read");
        assert_eq!(
            format!("{:?}", BlockedKind::ZtVerbDenied),
            BlockedKind::ZtVerbDenied.name()
        );
        assert_eq!(TermSignal::Bell.kind(), "Bell");
        assert_eq!(PromptMark::CommandEnd { exit: Some(1) }.letter(), 'D');
    }
}
