# frontend/app/element/magnify.scss
- source_path: `frontend/app/element/magnify.scss`
- source_hash: `c49c9bde3174fa3ca76f10a5da9f309fe723ab589703ef09bbe8a136fa0b86b1`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: what

## What
15x15 px magnify icon; the two arrow paths are rotated 180° (pointing inward) by default and animate to 0° (outward) when enabled, with a 300 ms ease-in transition after a 100 ms delay; transform origins are offset to compensate for the SVG's path offset.

## How
- Rotation transition with delay for the toggle animation — evidence: `frontend/app/element/magnify.scss:19`
- Transform origin compensates for SVG path offset (commented) — evidence: `frontend/app/element/magnify.scss:11`

## Zenterm mapping
- Icon animation spec (300 ms) shortened to the shared `120 ms` token in zenterm-view-api; skipped under Reduce Motion.
