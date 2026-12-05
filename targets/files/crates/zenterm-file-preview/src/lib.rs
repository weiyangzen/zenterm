//! `zenterm-file-preview` — zero-script, pure-Rust preview and quick-edit engine.
//!
//! Headless (no GPUI): the files view renders these models.
//!
//! - [`classify`]: pure routing (10 MiB cap, CSV streaming, binary sniffing).
//! - [`highlight`]: tree-sitter highlighting for the grammars in
//!   [`supported_languages`] (compiled in, queries cached lazily).
//! - [`render_markdown`]: CommonMark + GFM into [`MdDoc`]; raw HTML is never an
//!   element and link targets follow an http/https/mailto/relative allowlist.
//! - [`parse_csv`], [`decode_image`], [`render_svg`], [`hex_dump`].
//! - [`EditBuffer`]: dirty-tracked text over [`zenterm_fs::Vfs`] with atomic,
//!   mtime-checked saves.
//!
//! Nothing in this crate opens a socket, spawns a process, or runs scripts.
#![forbid(unsafe_code)]

mod classify;
mod csv_table;
mod edit;
mod hexdump;
mod highlight;
mod links;
mod markdown;
mod raster;
mod svg;

pub use classify::{MAX_PREVIEW_BYTES, PLAIN_TEXT, PreviewKind, SNIFF_BYTES, classify};
pub use csv_table::{CSV_STREAM_CAP, CsvTable, cell_number, parse_csv};
pub use edit::{EditBuffer, MAX_EDIT_BYTES};
pub use hexdump::{HEX_BYTES_PER_LINE, hex_dump, tail_text};
pub use highlight::{HighlightKind, MAX_HIGHLIGHT_BYTES, canonical_language, highlight, supported_languages};
pub use links::{MAX_URL_BYTES, is_safe_url};
pub use markdown::{MdBlock, MdDoc, MdSpan, TASK_DONE, TASK_OPEN, render_markdown, spans_plain_text};
pub use raster::{MAX_IMAGE_BYTES, MAX_IMAGE_PIXELS, PreviewError, RasterImage, decode_image};
pub use svg::{MAX_SVG_BYTES, render_svg};
pub use zenterm_fs::FsError;
