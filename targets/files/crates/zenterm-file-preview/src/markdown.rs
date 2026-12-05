//! Safe CommonMark + GFM → native block/span model.
//!
//! The model has no node type for raw HTML: HTML blocks are dropped whole,
//! inline tags are dropped (their text content stays as inert text, except the
//! bodies of inline `<script>`/`<style>`, which are discarded too). `<br>` maps
//! to a line break. Link targets go through [`crate::is_safe_url`]; unsafe
//! links keep their text but carry `allowed: false`, unsafe images degrade to
//! their alt text.

use crate::links::is_safe_url;
use pulldown_cmark::{CodeBlockKind, Event, LinkType, MetadataBlockKind, Options, Parser, Tag, TagEnd};

/// Container nesting beyond this depth is flattened into the enclosing block
/// (bounds recursion in layout, `Debug` and `Drop` for adversarial input).
const MAX_BLOCK_DEPTH: usize = 32;
/// Inline nesting (emphasis/links) beyond this depth is flattened.
const MAX_INLINE_DEPTH: usize = 32;
/// Prefix inserted for an unchecked GFM task item.
pub const TASK_OPEN: &str = "☐ ";
/// Prefix inserted for a checked GFM task item.
pub const TASK_DONE: &str = "☑ ";

/// A block-level element.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MdBlock {
    /// ATX/setext heading, `level` 1–6.
    Heading { level: u8, text: Vec<MdSpan> },
    /// A paragraph (also the text of tight list items).
    Paragraph(Vec<MdSpan>),
    /// Fenced or indented code; `lang` is the first word of the info string.
    Code { lang: Option<String>, text: String },
    /// Ordered or bullet list; each item is a sequence of blocks. GFM task
    /// items start with [`TASK_OPEN`] / [`TASK_DONE`] text.
    List { ordered: bool, items: Vec<Vec<MdBlock>> },
    /// Block quote (also GFM alerts such as `> [!NOTE]`).
    Quote(Vec<MdBlock>),
    /// GFM table: header cells and body rows of cells.
    Table {
        head: Vec<Vec<MdSpan>>,
        rows: Vec<Vec<Vec<MdSpan>>>,
    },
    /// Thematic break.
    Rule,
}

/// An inline element.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MdSpan {
    /// Plain text (`\n` marks a hard line break).
    Text(String),
    /// Inline code.
    Code(String),
    /// Emphasis.
    Emph(Vec<MdSpan>),
    /// Strong emphasis.
    Strong(Vec<MdSpan>),
    /// A hyperlink; only `allowed` links may ever be activated.
    Link {
        url: String,
        allowed: bool,
        text: Vec<MdSpan>,
    },
    /// An image with a safe (http/https/mailto/relative) URL. Never fetched by
    /// this crate; the view decides (local-only, contained).
    Image { alt: String, url: String },
}

/// A rendered document.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MdDoc {
    /// Top-level blocks.
    pub blocks: Vec<MdBlock>,
    /// Table of contents: `(level, heading text)` in document order.
    pub toc: Vec<(u8, String)>,
}

/// Concatenated visible text of `spans` (alt text for images).
pub fn spans_plain_text(spans: &[MdSpan]) -> String {
    let mut out = String::new();
    push_plain(spans, &mut out);
    out
}

fn push_plain(spans: &[MdSpan], out: &mut String) {
    for s in spans {
        match s {
            MdSpan::Text(t) | MdSpan::Code(t) => out.push_str(t),
            MdSpan::Emph(v) | MdSpan::Strong(v) => push_plain(v, out),
            MdSpan::Link { text, .. } => push_plain(text, out),
            MdSpan::Image { alt, .. } => out.push_str(alt),
        }
    }
}

/// Parse Markdown (CommonMark + GFM tables, task lists, strikethrough, alerts,
/// YAML/TOML front matter) into the safe block/span model.
pub fn render_markdown(src: &str) -> MdDoc {
    let opts = Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_GFM
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
        | Options::ENABLE_PLUSES_DELIMITED_METADATA_BLOCKS;
    let mut b = Builder::default();
    for ev in Parser::new_ext(src, opts) {
        b.event(ev);
    }
    b.finish()
}

enum FrameKind {
    Root,
    Quote,
    List { ordered: bool, items: Vec<Vec<MdBlock>> },
    Item,
}

struct Frame {
    kind: FrameKind,
    blocks: Vec<MdBlock>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum InlineTarget {
    Paragraph,
    /// Text that appeared directly in a container (tight list item).
    Implicit,
    Heading(u8),
    Cell,
}

enum InlineKind {
    Root,
    Emph,
    Strong,
    Strike,
    Link { url: String },
    Image { url: String },
}

struct InlineFrame {
    kind: InlineKind,
    spans: Vec<MdSpan>,
}

struct Inline {
    target: InlineTarget,
    frames: Vec<InlineFrame>,
    /// For each open inline tag: whether it pushed a frame (false = flattened).
    pushed: Vec<bool>,
    /// Inside an inline `<script>`/`<style>` body.
    suppress: bool,
}

#[derive(Default)]
struct TableBuild {
    head: Vec<Vec<MdSpan>>,
    rows: Vec<Vec<Vec<MdSpan>>>,
    row: Vec<Vec<MdSpan>>,
}

#[derive(Default)]
struct Builder {
    frames: Vec<Frame>,
    /// For each open Quote/List/Item: whether it pushed a frame.
    pushed: Vec<bool>,
    inline: Option<Inline>,
    code: Option<(Option<String>, String)>,
    in_html_block: bool,
    table: Option<TableBuild>,
    toc: Vec<(u8, String)>,
}

fn push_text(spans: &mut Vec<MdSpan>, t: &str) {
    if t.is_empty() {
        return;
    }
    if let Some(MdSpan::Text(last)) = spans.last_mut() {
        last.push_str(t);
    } else {
        spans.push(MdSpan::Text(t.to_owned()));
    }
}

fn heading_level(l: pulldown_cmark::HeadingLevel) -> u8 {
    use pulldown_cmark::HeadingLevel as H;
    match l {
        H::H1 => 1,
        H::H2 => 2,
        H::H3 => 3,
        H::H4 => 4,
        H::H5 => 5,
        H::H6 => 6,
    }
}

/// Lower-cased tag name of an inline HTML fragment, with a leading `/` for
/// closing tags (`"<BR/>"` → `"br"`, `"</script >"` → `"/script"`).
fn html_tag_name(html: &str) -> String {
    let rest = html.trim_start().trim_start_matches('<');
    let (close, rest) = match rest.strip_prefix('/') {
        Some(r) => (true, r),
        None => (false, rest),
    };
    let name: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if close { format!("/{name}") } else { name }
}

impl Builder {
    fn frames_mut(&mut self) -> &mut Vec<Frame> {
        if self.frames.is_empty() {
            self.frames.push(Frame {
                kind: FrameKind::Root,
                blocks: Vec::new(),
            });
        }
        &mut self.frames
    }

    fn push_block(&mut self, b: MdBlock) {
        if let Some(f) = self.frames_mut().last_mut() {
            f.blocks.push(b);
        }
    }

    fn open_inline(&mut self, target: InlineTarget) {
        self.flush_implicit();
        self.inline = Some(Inline {
            target,
            frames: vec![InlineFrame {
                kind: InlineKind::Root,
                spans: Vec::new(),
            }],
            pushed: Vec::new(),
            suppress: false,
        });
    }

    /// The inline context to append to, opening an implicit paragraph if text
    /// appears directly inside a container.
    fn inline_mut(&mut self) -> &mut Inline {
        if self.inline.is_none() {
            self.open_inline(InlineTarget::Implicit);
        }
        self.inline.get_or_insert_with(|| Inline {
            target: InlineTarget::Implicit,
            frames: Vec::new(),
            pushed: Vec::new(),
            suppress: false,
        })
    }

    fn spans_mut(&mut self) -> &mut Vec<MdSpan> {
        let inl = self.inline_mut();
        if inl.frames.is_empty() {
            inl.frames.push(InlineFrame {
                kind: InlineKind::Root,
                spans: Vec::new(),
            });
        }
        let last = inl.frames.len() - 1;
        &mut inl.frames[last].spans
    }

    /// Close the current inline context and return its spans (all frames folded).
    fn take_inline(&mut self) -> Option<(InlineTarget, Vec<MdSpan>)> {
        let mut inl = self.inline.take()?;
        while inl.frames.len() > 1 {
            close_inline_frame(&mut inl.frames);
        }
        let spans = inl.frames.pop().map(|f| f.spans).unwrap_or_default();
        Some((inl.target, spans))
    }

    fn flush_implicit(&mut self) {
        if self
            .inline
            .as_ref()
            .is_some_and(|i| i.target == InlineTarget::Implicit)
            && let Some((_, spans)) = self.take_inline()
            && !spans.is_empty()
        {
            self.push_block(MdBlock::Paragraph(spans));
        }
    }

    fn close_inline_target(&mut self) {
        let Some((target, spans)) = self.take_inline() else {
            return;
        };
        match target {
            InlineTarget::Paragraph | InlineTarget::Implicit => {
                if !spans.is_empty() {
                    self.push_block(MdBlock::Paragraph(spans));
                }
            }
            InlineTarget::Heading(level) => {
                self.toc.push((level, spans_plain_text(&spans).trim().to_owned()));
                self.push_block(MdBlock::Heading { level, text: spans });
            }
            InlineTarget::Cell => {
                if let Some(t) = self.table.as_mut() {
                    t.row.push(spans);
                }
            }
        }
    }

    fn open_container(&mut self, kind: FrameKind) {
        self.flush_implicit();
        let allowed = self.frames_mut().len() <= MAX_BLOCK_DEPTH
            && match kind {
                FrameKind::Item => {
                    matches!(self.frames.last().map(|f| &f.kind), Some(FrameKind::List { .. }))
                }
                _ => true,
            };
        if allowed {
            self.frames.push(Frame {
                kind,
                blocks: Vec::new(),
            });
        }
        self.pushed.push(allowed);
    }

    fn close_container(&mut self) {
        self.flush_implicit();
        if !self.pushed.pop().unwrap_or(false) || self.frames.len() <= 1 {
            return;
        }
        let Some(frame) = self.frames.pop() else { return };
        match frame.kind {
            FrameKind::Quote => self.push_block(MdBlock::Quote(frame.blocks)),
            FrameKind::List { ordered, items } => self.push_block(MdBlock::List { ordered, items }),
            FrameKind::Item => {
                if let Some(Frame {
                    kind: FrameKind::List { items, .. },
                    ..
                }) = self.frames.last_mut()
                {
                    items.push(frame.blocks);
                }
            }
            FrameKind::Root => self.frames.push(frame),
        }
    }

    fn open_inline_tag(&mut self, kind: InlineKind) {
        let inl = self.inline_mut();
        let ok = inl.frames.len() <= MAX_INLINE_DEPTH;
        if ok {
            inl.frames.push(InlineFrame {
                kind,
                spans: Vec::new(),
            });
        }
        inl.pushed.push(ok);
    }

    fn close_inline_tag(&mut self) {
        let Some(inl) = self.inline.as_mut() else { return };
        if inl.pushed.pop().unwrap_or(false) && inl.frames.len() > 1 {
            close_inline_frame(&mut inl.frames);
        }
    }

    fn text(&mut self, t: &str) {
        if self.in_html_block {
            return;
        }
        if let Some((_, code)) = self.code.as_mut() {
            code.push_str(t);
            return;
        }
        if self.inline.as_ref().is_some_and(|i| i.suppress) {
            return;
        }
        push_text(self.spans_mut(), t);
    }

    fn inline_html(&mut self, html: &str) {
        let name = html_tag_name(html);
        match name.as_str() {
            "br" => push_text(self.spans_mut(), "\n"),
            "script" | "style" => self.inline_mut().suppress = true,
            "/script" | "/style" => self.inline_mut().suppress = false,
            _ => {}
        }
    }

    fn event(&mut self, ev: Event<'_>) {
        match ev {
            Event::Start(tag) => self.start(tag),
            Event::End(tag) => self.end(tag),
            Event::Text(t) => self.text(&t),
            Event::Code(t) => {
                if !self.inline.as_ref().is_some_and(|i| i.suppress) {
                    self.spans_mut().push(MdSpan::Code(t.into_string()));
                }
            }
            Event::InlineMath(t) => self.spans_mut().push(MdSpan::Code(t.into_string())),
            Event::DisplayMath(t) => self.spans_mut().push(MdSpan::Code(t.into_string())),
            // Raw HTML is never an element.
            Event::Html(_) => {}
            Event::InlineHtml(h) => {
                if !self.in_html_block {
                    self.inline_html(&h);
                }
            }
            Event::FootnoteReference(label) => self.text(&format!("[^{label}]")),
            Event::SoftBreak => self.text(" "),
            Event::HardBreak => self.text("\n"),
            Event::Rule => {
                self.flush_implicit();
                self.push_block(MdBlock::Rule);
            }
            Event::TaskListMarker(done) => self.text(if done { TASK_DONE } else { TASK_OPEN }),
        }
    }

    fn start(&mut self, tag: Tag<'_>) {
        match tag {
            Tag::Paragraph => self.open_inline(InlineTarget::Paragraph),
            Tag::Heading { level, .. } => self.open_inline(InlineTarget::Heading(heading_level(level))),
            Tag::BlockQuote(_) | Tag::FootnoteDefinition(_) => self.open_container(FrameKind::Quote),
            Tag::CodeBlock(kind) => {
                self.flush_implicit();
                let lang = match kind {
                    CodeBlockKind::Fenced(info) => info
                        .split(|c: char| c.is_whitespace() || c == ',' || c == '{')
                        .next()
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned),
                    CodeBlockKind::Indented => None,
                };
                self.code = Some((lang, String::new()));
            }
            Tag::MetadataBlock(kind) => {
                self.flush_implicit();
                let lang = match kind {
                    MetadataBlockKind::YamlStyle => "yaml",
                    MetadataBlockKind::PlusesStyle => "toml",
                };
                self.code = Some((Some(lang.to_owned()), String::new()));
            }
            Tag::HtmlBlock => {
                self.flush_implicit();
                self.in_html_block = true;
            }
            Tag::List(start) => self.open_container(FrameKind::List {
                ordered: start.is_some(),
                items: Vec::new(),
            }),
            Tag::Item => self.open_container(FrameKind::Item),
            Tag::Table(_) => {
                self.flush_implicit();
                self.table = Some(TableBuild::default());
            }
            Tag::TableHead | Tag::TableRow => {
                if let Some(t) = self.table.as_mut() {
                    t.row.clear();
                }
            }
            Tag::TableCell => self.open_inline(InlineTarget::Cell),
            Tag::Emphasis => self.open_inline_tag(InlineKind::Emph),
            Tag::Strong => self.open_inline_tag(InlineKind::Strong),
            Tag::Strikethrough | Tag::Superscript | Tag::Subscript => {
                self.open_inline_tag(InlineKind::Strike)
            }
            Tag::Link {
                link_type, dest_url, ..
            } => {
                let url = if link_type == LinkType::Email
                    && !dest_url.to_ascii_lowercase().starts_with("mailto:")
                {
                    format!("mailto:{dest_url}")
                } else {
                    dest_url.into_string()
                };
                self.open_inline_tag(InlineKind::Link { url });
            }
            Tag::Image { dest_url, .. } => self.open_inline_tag(InlineKind::Image {
                url: dest_url.into_string(),
            }),
            Tag::DefinitionList | Tag::DefinitionListTitle | Tag::DefinitionListDefinition => {
                self.flush_implicit();
            }
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::TableCell => self.close_inline_target(),
            TagEnd::BlockQuote(_) | TagEnd::FootnoteDefinition | TagEnd::List(_) | TagEnd::Item => {
                self.close_container();
            }
            TagEnd::CodeBlock | TagEnd::MetadataBlock(_) => {
                if let Some((lang, text)) = self.code.take() {
                    self.push_block(MdBlock::Code { lang, text });
                }
            }
            TagEnd::HtmlBlock => self.in_html_block = false,
            TagEnd::TableHead => {
                if let Some(t) = self.table.as_mut() {
                    t.head = std::mem::take(&mut t.row);
                }
            }
            TagEnd::TableRow => {
                if let Some(t) = self.table.as_mut() {
                    let row = std::mem::take(&mut t.row);
                    t.rows.push(row);
                }
            }
            TagEnd::Table => {
                if let Some(t) = self.table.take() {
                    self.push_block(MdBlock::Table {
                        head: t.head,
                        rows: t.rows,
                    });
                }
            }
            TagEnd::Emphasis
            | TagEnd::Strong
            | TagEnd::Strikethrough
            | TagEnd::Superscript
            | TagEnd::Subscript
            | TagEnd::Link
            | TagEnd::Image => self.close_inline_tag(),
            TagEnd::DefinitionList | TagEnd::DefinitionListTitle | TagEnd::DefinitionListDefinition => {
                self.flush_implicit();
            }
        }
    }

    fn finish(mut self) -> MdDoc {
        if self.inline.is_some() {
            self.close_inline_target();
        }
        if let Some((lang, text)) = self.code.take() {
            self.push_block(MdBlock::Code { lang, text });
        }
        while self.frames.len() > 1 {
            self.pushed.push(true);
            self.close_container();
        }
        let blocks = self.frames.pop().map(|f| f.blocks).unwrap_or_default();
        MdDoc {
            blocks,
            toc: self.toc,
        }
    }
}

/// Pop the innermost inline frame and append its span to the parent.
fn close_inline_frame(frames: &mut Vec<InlineFrame>) {
    let Some(f) = frames.pop() else { return };
    let Some(parent) = frames.last_mut() else {
        frames.push(f);
        return;
    };
    match f.kind {
        InlineKind::Root => parent.spans.extend(f.spans),
        InlineKind::Emph => parent.spans.push(MdSpan::Emph(f.spans)),
        InlineKind::Strong => parent.spans.push(MdSpan::Strong(f.spans)),
        InlineKind::Strike => {
            for s in f.spans {
                match s {
                    MdSpan::Text(t) => push_text(&mut parent.spans, &t),
                    other => parent.spans.push(other),
                }
            }
        }
        InlineKind::Link { url } => {
            let allowed = is_safe_url(&url);
            parent.spans.push(MdSpan::Link {
                url,
                allowed,
                text: f.spans,
            });
        }
        InlineKind::Image { url } => {
            let alt = spans_plain_text(&f.spans);
            if is_safe_url(&url) {
                parent.spans.push(MdSpan::Image { alt, url });
            } else {
                push_text(&mut parent.spans, &alt);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(s: &str) -> MdSpan {
        MdSpan::Text(s.into())
    }

    fn links(blocks: &[MdBlock]) -> Vec<(String, bool)> {
        fn sp(s: &[MdSpan], out: &mut Vec<(String, bool)>) {
            for x in s {
                match x {
                    MdSpan::Link { url, allowed, text } => {
                        out.push((url.clone(), *allowed));
                        sp(text, out);
                    }
                    MdSpan::Emph(v) | MdSpan::Strong(v) => sp(v, out),
                    _ => {}
                }
            }
        }
        fn walk(b: &[MdBlock], out: &mut Vec<(String, bool)>) {
            for x in b {
                match x {
                    MdBlock::Heading { text, .. } | MdBlock::Paragraph(text) => sp(text, out),
                    MdBlock::List { items, .. } => items.iter().for_each(|i| walk(i, out)),
                    MdBlock::Quote(v) => walk(v, out),
                    MdBlock::Table { head, rows } => {
                        head.iter().for_each(|c| sp(c, out));
                        rows.iter().flatten().for_each(|c| sp(c, out));
                    }
                    _ => {}
                }
            }
        }
        let mut out = Vec::new();
        walk(blocks, &mut out);
        out
    }

    #[test]
    fn headings_and_toc() {
        let d = render_markdown("# One *x*\n\ntext\n\n## Two\n\nSetext\n---\n");
        assert_eq!(
            d.toc,
            vec![(1, "One x".into()), (2, "Two".into()), (2, "Setext".into())]
        );
        assert_eq!(
            d.blocks[0],
            MdBlock::Heading {
                level: 1,
                text: vec![text("One "), MdSpan::Emph(vec![text("x")])]
            }
        );
        assert_eq!(d.blocks[1], MdBlock::Paragraph(vec![text("text")]));
    }

    #[test]
    fn raw_html_never_survives() {
        let d = render_markdown(
            "<div onclick=x>\n<script>alert(1)</script>\n</div>\n\nhi <b>bold</b> <script>evil()</script> <img src=x onerror=y> end<br>next\n\n<!-- c -->\n",
        );
        let dbg = format!("{d:?}");
        for bad in ["<", "onclick", "onerror", "evil()", "alert", "Html"] {
            assert!(!dbg.contains(bad), "{bad} in {dbg}");
        }
        assert_eq!(
            d.blocks,
            vec![MdBlock::Paragraph(vec![text("hi bold   end\nnext")])]
        );
    }

    #[test]
    fn link_policy() {
        let d = render_markdown(
            "[a](javascript:alert(1)) [b](https://ok.dev) [c](data:text/html,x) [d](docs/x.md) [e](vbscript:x) [f](file:///etc/passwd) <https://auto.link> <me@example.com> [g](JAVASCRIPT&colon;x)",
        );
        let l = links(&d.blocks);
        let get = |u: &str| l.iter().find(|(x, _)| x == u).map(|(_, a)| *a);
        assert_eq!(get("javascript:alert(1)"), Some(false));
        assert_eq!(get("https://ok.dev"), Some(true));
        assert_eq!(get("data:text/html,x"), Some(false));
        assert_eq!(get("docs/x.md"), Some(true));
        assert_eq!(get("vbscript:x"), Some(false));
        assert_eq!(get("file:///etc/passwd"), Some(false));
        assert_eq!(get("https://auto.link"), Some(true));
        assert_eq!(get("mailto:me@example.com"), Some(true));
        assert_eq!(get("JAVASCRIPT:x"), Some(false));
    }

    #[test]
    fn images_safe_or_alt() {
        let d =
            render_markdown("![logo](img/a.png) ![x](javascript:alert(1)) ![y](data:image/png;base64,AA)");
        assert_eq!(
            d.blocks,
            vec![MdBlock::Paragraph(vec![
                MdSpan::Image {
                    alt: "logo".into(),
                    url: "img/a.png".into()
                },
                text(" x y"),
            ])]
        );
    }

    #[test]
    fn code_blocks_and_front_matter() {
        let d =
            render_markdown("---\ntitle: x\n---\n\n```rust title=\"a\"\nfn main() {}\n```\n\n    indented\n");
        assert_eq!(
            d.blocks[0],
            MdBlock::Code {
                lang: Some("yaml".into()),
                text: "title: x\n".into()
            }
        );
        assert_eq!(
            d.blocks[1],
            MdBlock::Code {
                lang: Some("rust".into()),
                text: "fn main() {}\n".into()
            }
        );
        assert_eq!(
            d.blocks[2],
            MdBlock::Code {
                lang: None,
                text: "indented\n".into()
            }
        );
    }

    #[test]
    fn lists_tasks_quotes() {
        let d = render_markdown("- [ ] todo\n- [x] done\n  - nested\n\n1. one\n\n> quote\n> - in\n");
        let MdBlock::List {
            ordered: false,
            items,
        } = &d.blocks[0]
        else {
            panic!("{d:?}")
        };
        assert_eq!(items[0], vec![MdBlock::Paragraph(vec![text("☐ todo")])]);
        assert_eq!(items[1][0], MdBlock::Paragraph(vec![text("☑ done")]));
        assert!(matches!(&items[1][1], MdBlock::List { ordered: false, items } if items.len() == 1));
        assert!(matches!(&d.blocks[1], MdBlock::List { ordered: true, .. }));
        let MdBlock::Quote(q) = &d.blocks[2] else { panic!() };
        assert_eq!(q[0], MdBlock::Paragraph(vec![text("quote")]));
        assert!(matches!(q[1], MdBlock::List { .. }));
    }

    #[test]
    fn tables_and_strike() {
        let d = render_markdown("| a | **b** |\n|---|:-:|\n| 1 | ~~2~~ |\n| [l](https://x) | |\n");
        let MdBlock::Table { head, rows } = &d.blocks[0] else {
            panic!("{d:?}")
        };
        assert_eq!(head[0], vec![text("a")]);
        assert_eq!(head[1], vec![MdSpan::Strong(vec![text("b")])]);
        assert_eq!(rows[0], vec![vec![text("1")], vec![text("2")]]);
        assert_eq!(rows.len(), 2);
        assert!(rows[1][1].is_empty());
    }

    #[test]
    fn adversarial_nesting_is_bounded() {
        let deep = ">".repeat(5000) + " x";
        let d = render_markdown(&deep);
        fn depth(b: &[MdBlock]) -> usize {
            b.iter()
                .map(|x| {
                    if let MdBlock::Quote(q) = x {
                        1 + depth(q)
                    } else {
                        0
                    }
                })
                .max()
                .unwrap_or(0)
        }
        assert!(depth(&d.blocks) <= MAX_BLOCK_DEPTH);
        let stars = "*".repeat(3000) + "x" + &"*".repeat(3000);
        let _ = render_markdown(&stars);
        let brackets = "[".repeat(3000) + "x" + &"](a)".repeat(3000);
        let _ = render_markdown(&brackets);
        let list = (0..200)
            .map(|i| format!("{}- x\n", "  ".repeat(i)))
            .collect::<String>();
        let _ = render_markdown(&list);
    }
}
