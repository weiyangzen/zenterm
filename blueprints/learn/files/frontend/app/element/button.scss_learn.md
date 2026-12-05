# frontend/app/element/button.scss
- source_path: `frontend/app/element/button.scss`
- source_hash: `ef5eb3d4c4e0b3333fd6dfa65107aeb8dadea706337d0cf761f2eed6d504d0ee`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: what

## What
Visual spec for `.wave-button`: flex row, 8/20 px padding, 6 px radius, 14 px text, 0.3 s transitions; color matrix for solid / outlined / ghost × green (accent) / grey / red / yellow with hover states from theme variables; ghost uses tighter 8 px padding and no border; disabled at 50% opacity without pointer events; keyboard focus shows a 1 px success-colored outline offset 2 px.

## How
- Disabled = 50% opacity and non-interactive — evidence: `frontend/app/element/button.scss:151`
- Visible focus ring only for keyboard focus — evidence: `frontend/app/element/button.scss:157`

## Zenterm mapping
- Encoded as zenterm-view-api button tokens (radius 6 px, padding, tone colors, disabled opacity, focus outline); hover transitions use the shared `120 ms` ease-out and respect Reduce Motion.
