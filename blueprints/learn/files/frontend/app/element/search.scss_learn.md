# frontend/app/element/search.scss
- source_path: `frontend/app/element/search.scss`
- source_hash: `f0a976ef5632cb0af05b0bba3c900773b0e12ff6a9316ca1cf4bd6de2ab56ef8`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: what

## What
Find bar look: horizontal container on the modal background with a 1 px accent border, modal radius and shadow, 50% width clamped to 200–300 px; borderless 14 px input; 12 px secondary-color result count (hideable); button groups separated by a left hairline.

## How
- Accent border marks the active search bar — evidence: `frontend/app/element/search.scss:8`
- Width 50% clamped to 200–300 px — evidence: `frontend/app/element/search.scss:14`

## Zenterm mapping
- Search pill tokens (accent hairline, radius, width clamp, `tabular-nums` count) in zenterm-view-api, used by zenterm-term-view.
