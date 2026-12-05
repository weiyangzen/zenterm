# frontend/app/element/streamdown.tsx
- source_path: `frontend/app/element/streamdown.tsx`
- source_hash: `4093edb5778e119a0f91fbbb5dd8f16cc33f1cf254ac34e312ec00b64bb01ac6`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
`WaveStreamdown`: Markdown renderer for streaming (partially received) text, built on the `streamdown` library — used for AI chat output. Supplies custom components: code (Shiki highlighting for bundled languages, plain fallback), code blocks with copy / optional execute and a max-width atom, headings/paragraph/emphasis styling, collapsibles; enables Mermaid controls with a dark theme and can parse incomplete Markdown so half-streamed tokens render sensibly.

## How
- Highlighting is throttled to 300 ms and guarded by a sequence number plus disposed flag so stale async results never overwrite newer text — evidence: `frontend/app/element/streamdown.tsx:64`
- Highlighted HTML from Shiki is injected with `dangerouslySetInnerHTML` (trusts the highlighter's escaping) — evidence: `frontend/app/element/streamdown.tsx:103`
- Before highlighting completes, code is rendered transparent to reserve layout and avoid flicker — evidence: `frontend/app/element/streamdown.tsx:93`
- Highlight failure falls back to plain text — evidence: `frontend/app/element/streamdown.tsx:83`
- Only languages in the bundled set are highlighted — evidence: `frontend/app/element/streamdown.tsx:114`
- Mermaid rendering enabled; table/code controls disabled — evidence: `frontend/app/element/streamdown.tsx:312`

## Zenterm mapping
- Dropped with the AI chat. The reusable invariant — async highlight results tagged with a sequence number and discarded if stale — applies to zenterm-file-preview's background tree-sitter highlighting worker.
