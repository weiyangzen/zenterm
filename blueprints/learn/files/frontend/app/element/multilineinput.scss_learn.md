# frontend/app/element/multilineinput.scss
- source_path: `frontend/app/element/multilineinput.scss`
- source_hash: `870400cb54c770ae9c433139a8338b0851740d7674ac56f622f991081d4cab24`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: what

## What
Auto-growing textarea look: flex-grow, transparent background, no manual resize, vertical scroll on overflow, 1.5 line height, 1 px form border with 4 px radius, 5 px padding, 26 px minimum height, no focus outline.

## How
- Manual resize disabled; height controlled by script — evidence: `frontend/app/element/multilineinput.scss:9`

## Zenterm mapping
- Text area tokens in zenterm-view-api; no stylesheet.
