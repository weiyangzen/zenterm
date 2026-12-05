# frontend/app/element/iconbutton.scss
- source_path: `frontend/app/element/iconbutton.scss`
- source_hash: `182fb3ebb1825e1279c24eac5746174939846b4d89559b0eeb75ab69446aaa18`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: what

## What
Icon button look: unstyled native button at 70% opacity rising to 100% on hover; children ignore pointer events; disabled at 45%; no-action cursor; a "bulb" variant with its own color and hover glyph swap; toggle variant with 3 px radius, highlight hover background and a 1 px accent border when active.

## How
- Resting 70% → hover 100% opacity hierarchy for header icons — evidence: `frontend/app/element/iconbutton.scss:4`
- Active toggles marked with an accent border — evidence: `frontend/app/element/iconbutton.scss:43`

## Zenterm mapping
- Opacity hierarchy (resting/hover/disabled) and active-toggle accent border become zenterm-view-api tokens; combined with the `60%` inactive-header dimming so icons in inactive panes stay legible but recessive.
