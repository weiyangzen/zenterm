# frontend/app/element/remark-mermaid-to-tag.ts
- source_path: `frontend/app/element/remark-mermaid-to-tag.ts`
- source_hash: `79cbc5dc964833cf2fe6b9d35d444967dfdfa553f59b24b6803621dd84f3bcec`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Remark plugin that replaces fenced code blocks tagged `mermaid` with an HTML node `<mermaidblock>…</mermaidblock>` containing the HTML-escaped diagram source, so the rehype stage (with raw HTML + sanitize allowlisting `mermaidblock`) can hand it to the Mermaid renderer component.

## How
- Only code nodes whose language is `mermaid` (case-insensitive) are rewritten — evidence: `frontend/app/element/remark-mermaid-to-tag.ts:16`
- Diagram text is HTML-escaped before being wrapped in the raw tag, preventing tag injection through diagram source — evidence: `frontend/app/element/remark-mermaid-to-tag.ts:10`
- Replaced nodes are skipped during traversal — evidence: `frontend/app/element/remark-mermaid-to-tag.ts:24`

## Zenterm mapping
- Dropped: zenterm-file-preview never executes Mermaid (a JS diagram engine); mermaid fences render as highlighted code. Zero-JS preview policy.
