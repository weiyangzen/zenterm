# frontend/app/view/term/xterm.css
- source_path: `frontend/app/view/term/xterm.css`
- source_hash: `854a7c0fb70e8b1a083c16797ab827299fb18744f5ad34f227b48337e33293c6`
- disposition: port_p0 → term:zenterm-vt+zenterm-term-view
- depth: what

## What
Vendored xterm.js base stylesheet: `.xterm` root and focus, hidden helper textarea used for keyboard/IME input, `.composition-view` for IME preedit, viewport/screen/canvas layering, char-measure element, mouse-event and pointer cursors, column-select, accessibility tree and live region, dim text, five underline styles (single, double, curly, dotted, dashed) and overline combinations, plus decoration layers.

## Zenterm mapping
- Behaviour it supports is native in `zenterm-term-view`: CJK IME preedit anchored at the cursor, all SGR underline styles and overline drawn by the GPUI glyph pipeline, accessibility via the OS accessibility API. No CSS.
