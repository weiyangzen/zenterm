# frontend/app/element/markdown.tsx
- source_path: `frontend/app/element/markdown.tsx`
- source_hash: `8c5419ad9871e0f3eb79bc5fdf984ba45026ca96ed787d9d0bfebf8f3f6290db`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
`Markdown`: the main Markdown renderer (react-markdown) used by the preview view, help, user-input prompts and AI output. Pipeline: Wave content-block extraction (`transformBlocks`), remark (mermaid-to-tag, GFM, TOC collection, inline `!!!key!!!` content blocks) and, when `rehype` is enabled, raw HTML parsing + syntax highlighting + a sanitize schema (default schema extended with `span` hljs classes, `picture`/`source`, `waveblock`, `mermaidblock`) + heading slugs. Custom renderers: links (in-doc anchors scroll the TOC target, others go to `openLink`), code blocks with copy and optional "execute in terminal", lazy-loaded Mermaid diagrams, images/`srcset` resolved through the backend for relative paths on the current connection, optional TOC side panel, font-size override.

## How
- Raw HTML is allowed (`rehypeRaw`) but then passed through `rehypeSanitize` with an extended allowlist — evidence: `frontend/app/element/markdown.tsx:417`
- Allowlist extensions are narrow: hljs class regex on spans, srcset/media/type, custom `waveblock`/`mermaidblock` tags — evidence: `frontend/app/element/markdown.tsx:428`
- Mermaid is dynamically imported once and initialized with `securityLevel: "strict"` — evidence: `frontend/app/element/markdown.tsx:36`
- External links never navigate the renderer; they go through `openLink` (new web block or OS browser) — evidence: `frontend/app/element/markdown.tsx:53`
- Relative image paths are resolved against the document's base dir on its connection and streamed from the local web server; `data:image/` URIs pass through — evidence: `frontend/app/element/markdown.tsx:255`
- Code blocks can send their text to a terminal via an execute callback (a command-injection-by-click surface) — evidence: `frontend/app/element/markdown.tsx:156`
- Heading ids are prefixed per instance to avoid collisions between multiple markdown views — evidence: `frontend/app/element/markdown.tsx:446`
- Font size override clamped to 6–64 px — evidence: `frontend/app/element/markdown.tsx:490`

## Zenterm mapping
- Replaced by zenterm-file-preview's pure-Rust CommonMark/GFM renderer (e.g. `pulldown-cmark`) drawing native GPUI text: **zero raw HTML, zero JS, no Mermaid execution** (mermaid fenced blocks shown as code). Syntax highlighting via tree-sitter.
- Links open only through the allowlisted opener (`https`/`http`/`mailto`; `file` requires confirm); relative images resolved through zenterm-fs with canonical path containment under the document root (no traversal), never via a local HTTP server.
- "Execute code block" either dropped or routed through the dangerous-paste confirmation toast of zenterm-term-view.
