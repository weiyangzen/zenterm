# frontend/app/view/term/termtheme.ts
- source_path: `frontend/app/view/term/termtheme.ts`
- source_hash: `63963003ca3b9553f38dc41ba6426481f02c43949a53dd1716906ac28a6de1ec`
- disposition: port_p0 → term:zenterm-vt+zenterm-term-view
- depth: how

## What
`TermThemeUpdater`, a render-nothing React component that recomputes the xterm theme from full config, the block's theme name and transparency, and assigns it to the live terminal's options. Keeps theme changes from recreating the terminal.

## How
- Theme is derived from three reactive inputs (full config, block theme name, transparency) via `computeTheme` — evidence: `frontend/app/view/term/termtheme.ts:21`
- Applied by mutating `terminal.options.theme` in an effect, avoiding terminal re-creation and scrollback loss — evidence: `frontend/app/view/term/termtheme.ts:24`

## Zenterm mapping
- `zenterm-term-view` subscribes to `zenterm-config` theme changes (hot reload) and swaps the palette in place; the cell grid is untouched.
