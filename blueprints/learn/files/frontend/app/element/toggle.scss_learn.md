# frontend/app/element/toggle.scss
- source_path: `frontend/app/element/toggle.scss`
- source_hash: `80090183fdf09701d71a9ba4f15fc1e8d45f5161d3107f8a9976890ea74d5042`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: what

## What
Switch styling: 32x20 px pill track with a 16 px round thumb, hidden native checkbox, theme-driven track/thumb/checked colors, 0.5 s slide of 11 px when checked, pointer cursor on label.

## How
- Checked state moves the thumb and recolors the track — evidence: `frontend/app/element/toggle.scss:48`

## Zenterm mapping
- Switch dimensions/colors as tokens; slide shortened to `120 ms` and disabled under Reduce Motion.
