# frontend/app/view/preview/preview-markdown.tsx
- source_path: `frontend/app/view/preview/preview-markdown.tsx`
- source_hash: `af5949a1ac2e3f235f42b4e22bd42ec034c90e6fa0147e1e722e67f8cf712bf9`
- disposition: replace_redesign → files:zenterm-files-model+zenterm-file-preview+zenterm-files-view
- depth: how

## What
Thin `markdown` specialized view: feeds `model.fileContent` into the shared `Markdown` element with a TOC toggle atom, per-block font-size overrides, and `resolveOpts` (connection + file's directory) so relative images/links resolve against the file location on the right host. Registers a refresh callback that bumps `refreshVersion`.
Risk is inherited from the shared Markdown element: it parses raw HTML (rehype-raw) and then sanitizes with an extended allowlist (custom `waveblock`, `mermaidblock`, `picture`/`source`), and resolves relative media through the local web server.

## How
- Refresh is a version bump rather than a watcher; the callback is installed on mount and cleared on unmount — evidence: `frontend/app/view/preview/preview-markdown.tsx:13`
- Relative asset resolution uses connection name + `fileInfo.dir` as base — evidence: `frontend/app/view/preview/preview-markdown.tsx:27`
- Raw HTML embedded in markdown is parsed into the DOM tree before sanitization — evidence: `frontend/app/element/markdown.tsx:418`
- The sanitizer schema is widened with custom tags and attributes (srcset, media, hljs classes) — evidence: `frontend/app/element/markdown.tsx:421`

## Zenterm mapping
- `zenterm-file-preview`: pure-Rust CommonMark/GFM renderer (pulldown-cmark class) to GPUI text runs; raw HTML blocks rendered as literal text or dropped, zero JS execution, no mermaid; relative images loaded only within the canonical files root, remote images off by default.
