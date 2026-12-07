//! `zenterm-vt`: the hardened terminal core.
//!
//! * [`Terminal`] wraps `alacritty_terminal::Term` and its `vte` processor behind the streaming
//!   **Terminal Security Sanitizer** ([`Sanitizer`]): OSC 52 readback is blocked
//!   unconditionally and writes are capped; OSC 8 targets are allow-listed ([`link_verdict`]);
//!   window/title reports and DECRQSS never reach the VT core; OSC 7/133/16162 become
//!   [`TermSignal`]s. Every sanitizer buffer is bounded and sequences may be split across
//!   feeds at any byte.
//! * [`sanitize_paste`] neutralizes bracketed-paste escapes and flags risky pastes.
//! * [`encode_key`] produces xterm key encodings; [`detect_agent`] names CLI coding agents.
//! * [`VtPipeline`] runs reader → SPSC ring → parser threads and wakes the UI once per frame.
#![forbid(unsafe_code)]

mod agent;
mod keys;
mod link;
mod paste;
mod pipeline;
mod sanitizer;
mod terminal;
mod types;

pub use agent::detect_agent;
pub use keys::encode_key;
pub use link::{LinkVerdict, MAX_URI_BYTES, link_verdict};
pub use paste::{CONFIRM_ABOVE_BYTES, PasteTarget, PasteVerdict, sanitize_paste, sanitize_paste_for};
pub use pipeline::{PipelineConfig, PipelineSink, SharedTerminal, VtPipeline, raise_thread_priority};
pub use sanitizer::{MAX_CSI_BYTES, Sanitizer};
pub use terminal::{MAX_MARKS, MAX_REPLY_BYTES, MAX_SCROLLBACK, MAX_SEARCH_MATCHES, Terminal, VtListener};
pub use types::{BlockedKind, DEFAULT_OSC52_MAX_BYTES, Osc52Policy, PromptMark, SanitizerPolicy, TermSignal};
