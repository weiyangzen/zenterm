# frontend/app/modals/modal.scss
- source_path: `frontend/app/modals/modal.scss`
- source_hash: `a50c86e36c73593c07f759d9b00691b305295c9a59cda203e26c7d255b4a9cf3`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: what

## What
Styles for the base modal: full-viewport fixed wrapper centering the dialog; backdrop starting 36 px from the top (leaving the tab bar visible) with a 70% dark overlay; dialog card with 8 px radius, half-pixel border, modal background token and soft 32 px shadow; absolute top-right close button; content padding 20 px; footer right-aligned with a 10%-white hairline top border and 8 px gap between buttons.

## How
- Backdrop deliberately leaves the top 36 px (tab bar/drag region) uncovered — evidence: `frontend/app/modals/modal.scss:17`
- Hairline footer divider at 10% white — evidence: `frontend/app/modals/modal.scss:65`

## Zenterm mapping
- Visual cues (rounded card, hairline divider, soft shadow, chrome left uncovered) become zenterm-view-api design tokens; native sheets keep the Layer-1/Layer-2 tab bars visible by construction.
