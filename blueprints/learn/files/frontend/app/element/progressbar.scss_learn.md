# frontend/app/element/progressbar.scss
- source_path: `frontend/app/element/progressbar.scss`
- source_hash: `ec9085a1f166aee795058c4bd5ba1e96c0f9bc7503bfd719ae2ff15af1884de6`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: what

## What
Progress bar look: 10 px tall rounded track (9 px radius) with a 15%-alpha text-color border on the main background, accent-colored fill animating width over 0.3 s, and a fixed 40 px right-aligned 12 px label.

## How
- Fill width transitions smoothly — evidence: `frontend/app/element/progressbar.scss:24`

## Zenterm mapping
- Track/fill colors and radius become design tokens; width animation honors Reduce Motion.
