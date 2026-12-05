# frontend/app/asset/magnify-disabled.svg
- source_path: `frontend/app/asset/magnify-disabled.svg`
- source_hash: `95b8dfcdd83402bc87915e4d09c445893ace52674503e7224d73631e14628a84`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: what

## What
Inkscape-authored 16x16 variant of the block "magnify" icon (diagonal arrows) for the un-magnify /
disabled state. A grep over `frontend/` and `emain/` finds no import of this file in this revision, so
it is an orphaned asset from an earlier block-header design.

## Zenterm mapping
- Dropped. Zenterm's `Cmd+M` zoom toggle (`zenterm-window-shell` header + `zenterm-layout` magnify state) draws both states from one icon-atlas glyph with a token-driven tint.
