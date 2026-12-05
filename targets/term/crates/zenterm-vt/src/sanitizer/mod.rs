//! The streaming **Terminal Security Sanitizer** (threat model T-02/T-03/T-04).
//!
//! It sits in front of the VT core and splits the PTY byte stream into
//! * bytes that are safe for the VT core (appended to `out`), and
//! * [`TermSignal`]s for the host (cwd, shell state, prompt marks, clipboard writes, titles,
//!   blocked-sequence reports).
//!
//! The scanner mirrors the `vte` state machine for every introducer that matters (ESC, CSI,
//! OSC, DCS, SOS/PM/APC; BEL/ST/CAN/SUB/ESC terminators), so the VT core can never be put
//! into a state the sanitizer did not see. Sequences may be split across [`Sanitizer::feed`]
//! calls at any byte. Every buffer is bounded: a CSI is capped at [`MAX_CSI_BYTES`], an OSC at
//! a per-number cap (the OSC 52 cap derives from the policy), and DCS/SOS/PM/APC strings are
//! discarded without buffering. Ground text is copied through with a single `memchr` scan.

mod csi;
mod osc;

pub(crate) use csi::CoreFix;

use memchr::memchr;

use crate::types::{BlockedKind, SanitizerPolicy, TermSignal};

/// Largest CSI sequence (including `ESC [`) buffered; longer ones are discarded whole.
pub const MAX_CSI_BYTES: usize = 256;
/// Largest DCS parameter/intermediate prefix kept to classify the string.
const MAX_DCS_HEAD: usize = 16;

/// Receiver of extracted signals; `at` is the length of `out` when the signal was produced,
/// i.e. the position in the sanitized stream where the signal belongs.
pub(crate) trait SignalSink {
    /// Record `signal` at sanitized-stream offset `at`.
    fn emit(&mut self, at: usize, signal: TermSignal);
    /// The sequence ending at sanitized-stream offset `at` needs `fix` applied once the VT
    /// core has executed it (see [`CoreFix`]). Ignored by plain signal sinks.
    fn fix(&mut self, _at: usize, _fix: CoreFix) {}
}

impl SignalSink for Vec<TermSignal> {
    fn emit(&mut self, _at: usize, signal: TermSignal) {
        self.push(signal);
    }
}

impl SignalSink for Vec<(usize, TermSignal)> {
    fn emit(&mut self, at: usize, signal: TermSignal) {
        self.push((at, signal));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// Plain text.
    Ground,
    /// After ESC.
    Esc,
    /// Buffering a CSI (`ESC [` … final).
    Csi,
    /// An over-long CSI: dropping up to its final byte.
    CsiDiscard,
    /// Buffering an OSC payload.
    Osc,
    /// ESC seen inside an OSC (`ESC \` = ST, anything else ends the OSC and starts an escape).
    OscEsc,
    /// DCS parameters/intermediates before the final byte.
    DcsHead,
    /// DCS data string (discarded).
    DcsBody,
    /// SOS/PM/APC string (discarded).
    Str,
    /// ESC seen inside a DCS/SOS/PM/APC string.
    StrEsc,
}

/// Streaming sanitizer; one per terminal. See the module docs.
#[derive(Debug)]
pub struct Sanitizer {
    policy: SanitizerPolicy,
    focused: bool,
    state: State,
    csi: Vec<u8>,
    osc: Vec<u8>,
    osc_num: Option<u32>,
    osc_overflow: bool,
    dcs_head: Vec<u8>,
}

impl Sanitizer {
    /// A sanitizer in the ground state.
    pub fn new(policy: SanitizerPolicy) -> Self {
        Self {
            policy,
            focused: false,
            state: State::Ground,
            csi: Vec::with_capacity(MAX_CSI_BYTES),
            osc: Vec::new(),
            osc_num: None,
            osc_overflow: false,
            dcs_head: Vec::with_capacity(MAX_DCS_HEAD),
        }
    }

    /// The active policy.
    pub fn policy(&self) -> &SanitizerPolicy {
        &self.policy
    }

    /// Replace the policy (takes effect for the next dispatched sequence).
    pub fn set_policy(&mut self, policy: SanitizerPolicy) {
        self.policy = policy;
    }

    /// Pane focus, consulted by [`Osc52Policy::WriteOnlyFocused`](crate::Osc52Policy).
    /// Starts unfocused (fail-closed).
    pub fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
    }

    /// `true` while a sequence is partially buffered (not in the ground state).
    pub fn is_mid_sequence(&self) -> bool {
        self.state != State::Ground
    }

    /// Streaming: sequences may be split across calls. Appends bytes that are safe for the VT
    /// core to `out` (OSC 7/133/16162/52 are consumed; OSC 8 kept only for allowed schemes;
    /// blocked CSI/DCS removed) and pushes extracted signals.
    pub fn feed(&mut self, input: &[u8], out: &mut Vec<u8>, signals: &mut Vec<TermSignal>) {
        self.feed_into(input, out, signals);
    }

    /// [`Self::feed`] with a positioned sink.
    pub(crate) fn feed_into<S: SignalSink>(&mut self, input: &[u8], out: &mut Vec<u8>, sink: &mut S) {
        let mut i = 0;
        while i < input.len() {
            let rest = &input[i..];
            match self.state {
                State::Ground => {
                    // Fast path: plain text and complete benign CSIs (SGR, cursor motion, …)
                    // are copied as one run; anything else drops into the state machine.
                    let mut scan = 0;
                    loop {
                        let Some(p) = memchr(0x1b, &rest[scan..]) else {
                            out.extend_from_slice(rest);
                            return;
                        };
                        let esc = scan + p;
                        match csi::benign_len(&rest[esc..]) {
                            Some(len) => scan = esc + len,
                            None => {
                                out.extend_from_slice(&rest[..esc]);
                                i += esc + 1;
                                self.state = State::Esc;
                                break;
                            }
                        }
                    }
                }
                State::Esc => {
                    i += 1;
                    self.on_escape(rest[0], out, sink);
                }
                State::Csi | State::CsiDiscard => {
                    let end = rest
                        .iter()
                        .position(|&b| (0x40..=0x7e).contains(&b) || matches!(b, 0x18 | 0x1a | 0x1b));
                    let Some(p) = end else {
                        self.csi_push(rest);
                        return;
                    };
                    self.csi_push(&rest[..p]);
                    i += p + 1;
                    self.on_csi_end(rest[p], out, sink);
                }
                State::Osc => {
                    let end = rest.iter().position(|&b| matches!(b, 0x07 | 0x18 | 0x1a | 0x1b));
                    let Some(p) = end else {
                        self.osc_append(rest, out.len(), sink);
                        return;
                    };
                    self.osc_append(&rest[..p], out.len(), sink);
                    i += p + 1;
                    match rest[p] {
                        0x07 => {
                            self.state = State::Ground;
                            self.dispatch_osc(out, sink);
                        }
                        0x1b => self.state = State::OscEsc,
                        cancel => {
                            // CAN/SUB abort the string; the control itself is executed.
                            self.state = State::Ground;
                            self.osc.clear();
                            out.push(cancel);
                        }
                    }
                }
                State::OscEsc => {
                    // ESC ends the OSC either way; only `\` (ST) is consumed with it.
                    self.state = State::Esc;
                    self.dispatch_osc(out, sink);
                    if rest[0] == b'\\' {
                        i += 1;
                        self.state = State::Ground;
                    }
                }
                State::DcsHead => {
                    i += 1;
                    self.on_dcs_head(rest[0], out, sink);
                }
                State::DcsBody | State::Str => {
                    let end = rest.iter().position(|&b| matches!(b, 0x18 | 0x1a | 0x1b));
                    let Some(p) = end else { return };
                    i += p + 1;
                    match rest[p] {
                        0x1b => self.state = State::StrEsc,
                        cancel => {
                            self.state = State::Ground;
                            out.push(cancel);
                        }
                    }
                }
                State::StrEsc => {
                    self.state = State::Esc;
                    if rest[0] == b'\\' {
                        i += 1;
                        self.state = State::Ground;
                    }
                }
            }
        }
    }

    fn on_escape<S: SignalSink>(&mut self, b: u8, out: &mut Vec<u8>, sink: &mut S) {
        match b {
            b'[' => {
                self.csi.clear();
                self.csi.extend_from_slice(b"\x1b[");
                self.state = State::Csi;
            }
            b']' => {
                self.osc.clear();
                self.osc_num = None;
                self.osc_overflow = false;
                self.state = State::Osc;
            }
            b'P' => {
                self.dcs_head.clear();
                self.state = State::DcsHead;
            }
            b'X' | b'^' | b'_' => {
                sink.emit(out.len(), TermSignal::Blocked(BlockedKind::StringSequence));
                self.state = State::Str;
            }
            // ESC ESC: still one pending escape (vte ignores the repeat).
            0x1b => {}
            0x18 | 0x1a => {
                out.push(b);
                self.state = State::Ground;
            }
            // C0 inside an escape is executed immediately; the escape stays pending.
            0x00..=0x1f => out.push(b),
            _ => {
                out.extend_from_slice(&[0x1b, b]);
                self.state = State::Ground;
            }
        }
    }

    fn csi_push(&mut self, bytes: &[u8]) {
        if self.state == State::CsiDiscard {
            return;
        }
        if self.csi.len() + bytes.len() > MAX_CSI_BYTES {
            self.csi.clear();
            self.state = State::CsiDiscard;
        } else {
            self.csi.extend_from_slice(bytes);
        }
    }

    fn on_csi_end<S: SignalSink>(&mut self, b: u8, out: &mut Vec<u8>, sink: &mut S) {
        let discard = self.state == State::CsiDiscard;
        self.state = State::Ground;
        match b {
            0x1b => {
                self.csi.clear();
                self.state = State::Esc;
            }
            0x18 | 0x1a => {
                self.csi.clear();
                out.push(b);
            }
            _ if discard => tracing::debug!("dropped over-long CSI sequence"),
            _ => {
                self.csi.push(b);
                match csi::blocked_report(&self.csi) {
                    Some(kinds) => {
                        for &kind in kinds {
                            sink.emit(out.len(), TermSignal::Blocked(kind));
                        }
                    }
                    None => {
                        out.extend_from_slice(&self.csi);
                        if let Some(fix) = csi::core_fix(&self.csi) {
                            sink.fix(out.len(), fix);
                        }
                    }
                }
                self.csi.clear();
            }
        }
    }

    fn on_dcs_head<S: SignalSink>(&mut self, b: u8, out: &mut Vec<u8>, sink: &mut S) {
        match b {
            0x1b => self.state = State::StrEsc,
            0x18 | 0x1a => {
                out.push(b);
                self.state = State::Ground;
            }
            0x20..=0x3f => {
                if self.dcs_head.len() < MAX_DCS_HEAD {
                    self.dcs_head.push(b);
                }
            }
            0x40..=0x7e => {
                let kind = if b == b'q' && self.dcs_head == b"$" {
                    BlockedKind::Decrqss
                } else {
                    BlockedKind::StringSequence
                };
                sink.emit(out.len(), TermSignal::Blocked(kind));
                self.state = State::DcsBody;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests;
