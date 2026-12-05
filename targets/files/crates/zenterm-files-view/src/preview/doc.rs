//! Headless preview documents: read a file through the VFS, route it with
//! [`classify`], and pre-compute everything the renderer needs (per-line highlight
//! spans, Markdown blocks, CSV table, decoded image) once — not per frame.
use std::ops::Range;
use std::sync::Arc;
use zenterm_file_preview::{
    CSV_STREAM_CAP, CsvTable, FsError, HighlightKind, MAX_HIGHLIGHT_BYTES, MAX_PREVIEW_BYTES, MdDoc,
    PreviewKind, RasterImage, classify, decode_image, hex_dump, highlight, parse_csv, render_markdown,
    render_svg,
};
use zenterm_fs::Vfs;

/// Line-split, highlighted source.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CodeDoc {
    /// Canonical language (or `text`).
    pub lang: String,
    pub text: Arc<str>,
    /// Byte range of each line (without newline).
    pub lines: Vec<Range<usize>>,
    /// Highlight spans per line, relative to the line start.
    pub spans: Vec<Vec<(Range<usize>, HighlightKind)>>,
}

impl CodeDoc {
    /// Highlight `text` as `lang` and split into lines (multi-line spans are split too).
    pub fn new(lang: &str, text: &str) -> Self {
        let mut lines = Vec::new();
        let mut start = 0;
        for (i, _) in text.match_indices('\n') {
            lines.push(start..i);
            start = i + 1;
        }
        if start < text.len() || lines.is_empty() {
            lines.push(start..text.len());
        }
        let mut spans = vec![Vec::new(); lines.len()];
        if text.len() <= MAX_HIGHLIGHT_BYTES {
            let all = highlight(lang, text);
            let mut li = 0;
            for (r, kind) in all {
                while li < lines.len() && lines[li].end < r.start {
                    li += 1;
                }
                let mut l = li;
                while l < lines.len() && lines[l].start < r.end {
                    let line = &lines[l];
                    let (s, e) = (r.start.max(line.start), r.end.min(line.end));
                    if s < e {
                        spans[l].push((s - line.start..e - line.start, kind));
                    }
                    l += 1;
                }
            }
        }
        Self {
            lang: lang.to_string(),
            text: text.into(),
            lines,
            spans,
        }
    }

    /// Text of line `i`.
    pub fn line(&self, i: usize) -> &str {
        self.lines.get(i).map_or("", |r| &self.text[r.clone()])
    }
}

/// What the preview pane shows.
#[derive(Clone, Debug)]
pub enum PreviewBody {
    Code(CodeDoc),
    Markdown(Arc<MdDoc>),
    Csv(Arc<CsvTable>),
    Image(Arc<RasterImage>),
    Hex(Arc<Vec<String>>),
    /// Nothing to render (empty, too large, error) with an explanation.
    Message {
        title: String,
        detail: String,
    },
}

impl PreviewBody {
    /// Short kind label for the pane header.
    pub fn label(&self) -> String {
        match self {
            PreviewBody::Code(c) => c.lang.clone(),
            PreviewBody::Markdown(_) => "markdown".into(),
            PreviewBody::Csv(t) => format!("csv · {} rows", t.rows.len()),
            PreviewBody::Image(i) => format!("{} × {}", i.width, i.height),
            PreviewBody::Hex(_) => "binary".into(),
            PreviewBody::Message { .. } => String::new(),
        }
    }
    /// Whether quick-edit applies.
    pub fn editable(&self) -> bool {
        matches!(self, PreviewBody::Code(_) | PreviewBody::Markdown(_))
    }
}

fn message(title: &str, detail: impl Into<String>) -> PreviewBody {
    PreviewBody::Message {
        title: title.into(),
        detail: detail.into(),
    }
}

/// Load and route `path`. Never panics; failures become [`PreviewBody::Message`].
pub fn load(vfs: &dyn Vfs, path: &str) -> PreviewBody {
    let stat = match vfs.stat(path) {
        Ok(s) => s,
        Err(e) => return message("Cannot open file", e.to_string()),
    };
    if stat.is_dir {
        return message("This is a folder", path);
    }
    // The VFS has no ranged reads: CSV over 10 MiB degrades to "too large"; smaller CSV
    // is parsed up to CSV_STREAM_CAP.
    let bytes = match vfs.read_file(path, MAX_PREVIEW_BYTES) {
        Ok(b) => b,
        Err(FsError::TooLarge) => {
            return message("Too large to preview", "Files over 10 MiB are not previewed.");
        }
        Err(e) => return message("Cannot read file", e.to_string()),
    };
    route(path, &bytes)
}

/// Route already-read bytes (pure).
pub fn route(path: &str, bytes: &[u8]) -> PreviewBody {
    let head = &bytes[..bytes.len().min(zenterm_file_preview::SNIFF_BYTES)];
    match classify(path, head, bytes.len() as u64) {
        PreviewKind::Code { lang } => PreviewBody::Code(CodeDoc::new(&lang, &String::from_utf8_lossy(bytes))),
        PreviewKind::Markdown => {
            PreviewBody::Markdown(Arc::new(render_markdown(&String::from_utf8_lossy(bytes))))
        }
        PreviewKind::Csv => PreviewBody::Csv(Arc::new(parse_csv(bytes, CSV_STREAM_CAP))),
        PreviewKind::Image => match decode_image(bytes) {
            Ok(img) => PreviewBody::Image(Arc::new(img)),
            Err(e) => message("Cannot decode image", e.to_string()),
        },
        PreviewKind::Svg => match render_svg(bytes, 1024) {
            Ok(img) => PreviewBody::Image(Arc::new(img)),
            Err(e) => message("Cannot render SVG", e.to_string()),
        },
        PreviewKind::Binary => PreviewBody::Hex(Arc::new(hex_dump(bytes, 512))),
        PreviewKind::TooLarge => message("Too large to preview", "Files over 10 MiB are not previewed."),
        PreviewKind::Empty => message("Empty file", "0 bytes"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::MemVfs;

    #[test]
    fn code_lines_and_multiline_spans() {
        let d = CodeDoc::new("rust", "/* a\nb */ fn x() {}\n");
        assert_eq!(d.lines.len(), 2);
        assert_eq!(d.line(1), "b */ fn x() {}");
        assert!(d.spans[0].iter().any(|(_, k)| *k == HighlightKind::Comment));
        assert!(
            d.spans[1]
                .iter()
                .any(|(r, k)| *k == HighlightKind::Comment && r.start == 0)
        );
        assert!(d.spans[1].iter().any(|(_, k)| *k == HighlightKind::Keyword));
        assert_eq!(CodeDoc::new("text", "").lines.len(), 1);
    }

    #[test]
    fn routing() {
        let v = MemVfs::new();
        v.add_file("/a.md", "# T\n\n- x\n", 1);
        v.add_file("/a.csv", "a,b\n1,2\n", 1);
        v.add_file("/a.bin", vec![0u8, 1, 2, 3], 1);
        v.add_file("/e.txt", "", 1);
        v.add_dir("/d", 1);
        assert!(matches!(load(v.as_ref(), "/a.md"), PreviewBody::Markdown(_)));
        assert!(matches!(load(v.as_ref(), "/a.csv"), PreviewBody::Csv(t) if t.rows.len() == 1));
        assert!(matches!(load(v.as_ref(), "/a.bin"), PreviewBody::Hex(_)));
        assert!(matches!(load(v.as_ref(), "/e.txt"), PreviewBody::Message { .. }));
        assert!(matches!(load(v.as_ref(), "/d"), PreviewBody::Message { .. }));
        assert!(matches!(load(v.as_ref(), "/none"), PreviewBody::Message { .. }));
        assert!(load(v.as_ref(), "/a.md").editable());
    }
}
