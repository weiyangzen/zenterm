# frontend/app/element/typingindicator.scss
- source_path: `frontend/app/element/typingindicator.scss`
- source_hash: `00a049d2a5aea0f7b6384173f9056253f2a8319b1f38ccc86b01d9a3cecd3522`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: what

## What
Three 11 px success-colored dots laid out horizontally, each blinking (opacity 0.1 → 1 → 0.1) on a 1.5 s infinite loop with 0.2 s staggered delays.

## How
- Staggered blink keyframes — evidence: `frontend/app/element/typingindicator.scss:36`

## Zenterm mapping
- Dropped with the AI UI.
