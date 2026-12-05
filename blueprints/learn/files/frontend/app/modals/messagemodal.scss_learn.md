# frontend/app/modals/messagemodal.scss
- source_path: `frontend/app/modals/messagemodal.scss`
- source_hash: `be2cea63229348036c0fc288ab0bd487531be9836272a3ed6b8ad9e41bb3ab48`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: what

## What
Two rules for the message dialog: minimum width 400 px and 10 px footer padding. Purely presentational.

## How
- Minimum dialog width fixed at 400 px — evidence: `frontend/app/modals/messagemodal.scss:5`

## Zenterm mapping
- Native alert sizing in zenterm-window-shell; no stylesheet.
