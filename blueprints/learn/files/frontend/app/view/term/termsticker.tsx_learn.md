# frontend/app/view/term/termsticker.tsx
- source_path: `frontend/app/view/term/termsticker.tsx`
- source_hash: `bb5130a4d3aa391a34cac62c6f4069a92a5635062b5de6575896a30c4a2da157`
- disposition: port_p0 → term:zenterm-vt+zenterm-term-view
- depth: how

## What
Experimental overlay "stickers" drawn on top of a terminal: icon, image or gauge elements positioned in character-cell units, optionally clickable to send a command to the shell or create a block. `TermStickers` builds a (currently hardcoded) list and renders `TermSticker` items in an absolutely positioned layer.

## How
- Positions and sizes are given in cell units and converted to pixels using a fixed char width/height config — evidence: `frontend/app/view/term/termsticker.tsx:42`
- Pointer events are opt-in per sticker; non-interactive stickers let clicks pass through to the terminal — evidence: `frontend/app/view/term/termsticker.tsx:72`
- Click actions either inject a command into the PTY (base64 ControllerInput) or create a block from a block definition — evidence: `frontend/app/view/term/termsticker.tsx:86`

## Zenterm mapping
- Dropped. Zenterm draws only its own chrome over the grid (OSC 16162 gutter ticks, search pill, link tooltip); there is no overlay that can inject commands into the PTY.
