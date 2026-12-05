# frontend/app/element/markdown-contentblock-plugin.ts
- source_path: `frontend/app/element/markdown-contentblock-plugin.ts`
- source_hash: `6bdd83c60848399559523d8e063805b13619d3625d6be7c3104cd115a98d2a9e`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Remark plugin factory `createContentBlockPlugin({blocks})`: walks paragraph text nodes, finds `!!!key[...]!!!` placeholders produced by `transformBlocks`, and replaces each with a custom `waveblock` node (rendered later as a React component with the stored block content); unknown keys are left as literal text.

## How
- Splits text nodes around matches, preserving surrounding text and non-text siblings — evidence: `frontend/app/element/markdown-contentblock-plugin.ts:34`
- Unknown placeholder keys degrade to plain text instead of erroring — evidence: `frontend/app/element/markdown-contentblock-plugin.ts:57`
- Emitted node carries `hName`/`hProperties` so rehype renders a `waveblock` element with only a `blockkey` attribute (allowlisted in the sanitizer) — evidence: `frontend/app/element/markdown-contentblock-plugin.ts:50`

## Zenterm mapping
- Dropped (AI content blocks not shipped). If embedded blocks are ever needed, they become typed AST nodes in the Rust Markdown pipeline, not string placeholders.
