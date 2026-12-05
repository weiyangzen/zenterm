# frontend/app/view/term/term.tsx
- source_path: `frontend/app/view/term/term.tsx`
- source_hash: `869203f41051dac5c175232665539b1088166a2ae31bcae304ba801e0f95f650`
- disposition: port_p0 → term:zenterm-vt+zenterm-term-view
- depth: how

## What
React view `TerminalView`: creates a `TermWrap` into a connect element with options from settings/meta (theme, font, scrollback, BPM, cursor, macOptionIsMeta), wires a ResizeObserver, search (xterm search addon with decorations), multi-input callback, context menu, and renders overlays: background, `TermResyncHandler`, `TermThemeUpdater`, `TermStickers`, vdom toolbar and inline vdom sub-blocks, and the link tooltip.

## How
- Terminal is recreated when block id, term settings, font size or connection font family change; previous instance is disposed and focus restored if it had focus — evidence: `frontend/app/view/term/term.tsx:345`
- Scrollback clamped to 0..50000 (default 2000), block meta overrides settings — evidence: `frontend/app/view/term/term.tsx:285`
- BPM is enabled by default and can be disabled via `ignoreBracketedPasteMode`; `allowProposedApi` is on for search decorations — evidence: `frontend/app/view/term/term.tsx:309`
- No `windowOptions` are passed, so xterm.js defaults govern window-op reports such as title readback (CSI 21 t) — evidence: `frontend/app/view/term/term.tsx:300`
- Resync on connection change: when connected state or connection name changes after first resize, the controller is resynced — evidence: `frontend/app/view/term/term.tsx:60`
- Multi-input is enabled only for the focused basic terminal — evidence: `frontend/app/view/term/term.tsx:356`

## Zenterm mapping
- `zenterm-term-view` GPUI element: settings-driven font/theme/scrollback (bounded arena), floating Cmd+F search pill, reconnection resync; window-op readbacks (`CSI 21 t`, `CSI 18 t`, DECRQSS) are explicitly hard-blocked in `zenterm-vt` rather than relying on library defaults. vdom/sticker overlays dropped.
