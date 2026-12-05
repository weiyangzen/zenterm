# frontend/app/element/menubutton.scss
- source_path: `frontend/app/element/menubutton.scss`
- source_hash: `c516df5781584722ee096939607f50e52e184fbab421ed0c6effcc85e006af8b`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: what

## What
Layout rules so a menu button fills its anchor width and truncates long labels with an ellipsis while keeping the chevron visible.

## How
- Label is shrinkable with ellipsis overflow — evidence: `frontend/app/element/menubutton.scss:9`

## Zenterm mapping
- GPUI text truncation on the dropdown label; no stylesheet.
