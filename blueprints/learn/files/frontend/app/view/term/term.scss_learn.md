# frontend/app/view/term/term.scss
- source_path: `frontend/app/view/term/term.scss`
- source_hash: `a6446442964ebc40698a7403a234ec9abd2de880a26c109e9d789fbcd5bfbce4`
- disposition: port_p0 → term:zenterm-vt+zenterm-term-view
- depth: what

## What
Styles for the terminal view: `.connection-btn`, `.view-term` container with `.term-header`, `.term-toolbar` (vdom toolbar), `.term-cmd-toolbar`, `.term-connectelem` (where xterm mounts) and `.term-htmlelem` (vdom mode), mode-specific visibility switching between terminal and vdom, `.ijson iframe` sizing, `.term-stickers` layer with its own z-index, and overview-ruler decoration tweaks on `.terminal`.

## Zenterm mapping
- Replaced by GPUI layout in `zenterm-term-view` using `zenterm-view-api` tokens (clean active/dimmed pane header, 2 px prompt gutter); vdom/sticker/ijson styles dropped.
