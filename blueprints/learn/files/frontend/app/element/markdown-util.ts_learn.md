# frontend/app/element/markdown-util.ts
- source_path: `frontend/app/element/markdown-util.ts`
- source_hash: `04b58c0d01a25d0f4cdde2cae1948fda7876d8efac60eddb4c970b053eb67055`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Helpers for the Markdown renderer: (1) `transformBlocks` scans lines for `@@@start <type> "<id>" opts` … `@@@end <type> "<id>"` regions (Wave content blocks, e.g. embedded tool output in AI responses), stores their content in a map and replaces them with inline `!!!type[id]!!!` placeholders; (2) `resolveRemoteFile` / `resolveSrcSet` turn relative image paths into URLs on the local web server's `/wave/stream-file` endpoint, after joining the path with the document's base dir on its connection via `FileJoinCommand`.

## How
- Line-oriented state machine: nested starts are treated as content, mismatched ends stay as content, unclosed blocks are still captured — evidence: `frontend/app/element/markdown-util.ts:54`
- Block identity = type + quoted id; only a matching end closes — evidence: `frontend/app/element/markdown-util.ts:111`
- Absolute http(s) URLs are returned untouched (remote images load directly, a tracking/privacy leak) — evidence: `frontend/app/element/markdown-util.ts:158`
- Relative paths are joined by the backend and served over a localhost HTTP stream URL — evidence: `frontend/app/element/markdown-util.ts:163`
- `srcset` candidates are parsed and each resolved independently — evidence: `frontend/app/element/markdown-util.ts:179`

## Zenterm mapping
- Content-block placeholders dropped (AI-only feature). Relative asset resolution moves to zenterm-fs with canonical containment under the previewed document's root; remote `http(s)` images are not fetched by default (privacy) and there is no localhost stream endpoint.
