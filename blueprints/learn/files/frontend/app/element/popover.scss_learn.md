# frontend/app/element/popover.scss
- source_path: `frontend/app/element/popover.scss`
- source_hash: `ba3df57ad323f3105b89d1121f0bde4ff4255de99234c5b2c4ce7d9fc7d88354`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: what

## What
Popover panel look: minimum 100x150 px, absolute with a hard-coded z-index 1000 (TODO to move into theme), 2 px padding, 4 px radius, 15%-white hairline border, dark #212121 background, soft 24 px shadow.

## How
- Hard-coded z-index flagged as TODO for the theme — evidence: `frontend/app/element/popover.scss:8`
- Hairline 15%-alpha border on a dark surface — evidence: `frontend/app/element/popover.scss:13`

## Zenterm mapping
- Popover surface, hairline and shadow become zenterm-view-api tokens (layering handled by GPUI deferred draw order, no z-index).
