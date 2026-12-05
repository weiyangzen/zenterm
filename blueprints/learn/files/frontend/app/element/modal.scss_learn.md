# frontend/app/element/modal.scss
- source_path: `frontend/app/element/modal.scss`
- source_hash: `34ebaf05100712641ac8308355206f58ba4135f47a1d760faf30446ed73a7817`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: what

## What
Styles for the element-level `WaveModal`: overlay covering the viewport with a 70% dark background; dialog 80% wide, 25vh from the top, 10 px radius, main background and border tokens; header with title/description and bottom border; padded scrollable content; footer row for actions.

## How
- Overlay is absolute (not fixed) with its own z-index token — evidence: `frontend/app/element/modal.scss:5`
- Dialog positioned at 25vh with 80% width — evidence: `frontend/app/element/modal.scss:18`

## Zenterm mapping
- Superseded by native dialog tokens in zenterm-view-api.
