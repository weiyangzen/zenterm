# frontend/app/view/term/fitaddon.ts
- source_path: `frontend/app/view/term/fitaddon.ts`
- source_hash: `89fc924e825472be094b55dfe30d21b74ac00f85771fd38da508ca8a6d64686f`
- disposition: port_p0 → term:zenterm-vt+zenterm-term-view
- depth: how

## What
Vendored and modified copy of xterm.js `FitAddon`. `proposeDimensions` computes rows/cols from the parent element's computed size, the element's padding, an optional known scrollbar width, and the renderer's cell size; `fit` resizes the terminal only if rows/cols changed, clearing the render service first. Used by TermWrap's debounced resize.

## How
- Modification: the default scrollbar-width allowance is removed; callers may set `scrollbarWidth`, otherwise it is measured from the viewport — evidence: `frontend/app/view/term/fitaddon.ts:86`
- Floor division by CSS cell size with minimums of 2 cols and 1 row, so tiny panes never produce a zero-size PTY — evidence: `frontend/app/view/term/fitaddon.ts:110`
- No-op when not attached or cell size is zero (fonts not measured yet) — evidence: `frontend/app/view/term/fitaddon.ts:82`
- Resize only on actual change, and force a full render clear to avoid stale glyphs — evidence: `frontend/app/view/term/fitaddon.ts:63`
- Depends on xterm private internals (`_core`, render service), flagged with TODOs — evidence: `frontend/app/view/term/fitaddon.ts:59`

## Zenterm mapping
- `zenterm-term-view` computes `cols = floor(width_px / cell_w)`, `rows = floor(height_px / cell_h)` from GPUI bounds and CoreText metrics with the same minimums (2x1), and emits PTY resize only on change after layout settles. No private-API dependency.
