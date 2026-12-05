# frontend/app/asset/magnify.svg
- source_path: `frontend/app/asset/magnify.svg`
- source_hash: `2de3f3823cb2bd1424e576d239527d24bc5bd68078731473c0d79d932bfea9de`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: what

## What
16x16 magnify icon (outward arrows, with `arrow` class hooks) rendered by
`frontend/app/element/magnify.tsx` as the block-header magnify/zoom button; that element's SCSS
animates the arrow classes between the magnified and normal states.

## Zenterm mapping
- Replaced by an icon-atlas glyph in the pane header owned by `zenterm-window-shell`; magnify state comes from `zenterm-layout` (magnified node in the binary tiling tree), toggled by `Cmd+M`.
