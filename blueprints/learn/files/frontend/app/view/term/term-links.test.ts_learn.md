# frontend/app/view/term/term-links.test.ts
- source_path: `frontend/app/view/term/term-links.test.ts`
- source_hash: `929b07974a8ff95a0ab809dff4a5a024221edfdbfde1feb11375709e8845c785`
- disposition: port_p0 → term:zenterm-vt+zenterm-term-view
- depth: what

## What
Vitest suite for `makeTermLinkHandlers`. For macOS (meta) and other platforms (ctrl): a plain click is prevented and opens nothing, the wrong modifier opens nothing, the right modifier opens exactly once. A second test checks hover reporting: plain URL hover passes `showUrl = false`, OSC 8 hover passes `true`, and leave clears. No test covers URL schemes, since upstream does not filter them.

## Zenterm mapping
- Ported to `zenterm-term-view` tests for modifier-click and OSC 8 tooltip, plus new scheme-allowlist cases (`https`/`http`/`mailto` allowed, `file` needs confirm, `javascript:`/custom schemes refused, control chars stripped).
