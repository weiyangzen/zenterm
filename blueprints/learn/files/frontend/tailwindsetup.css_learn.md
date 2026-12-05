# frontend/tailwindsetup.css
- source_path: `frontend/tailwindsetup.css`
- source_hash: `a85c6078b039103e559e5449c94e736f3091300623df8587d7bf770d0fba7504`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: what

## What
Tailwind v4 entry stylesheet. Imports Tailwind, adds an extra `@source` so classes used inside the
streamdown markdown package are generated, and declares the `@theme` token set that Tailwind turns into
utilities: background/foreground/muted colours, a 50-900 green accent ramp centred on `rgb(88,193,66)`,
error/warning/success, panel/hover/border/modal colours, font families (Inter, Hack, system markdown),
text sizes, radius 8 px, a second "default dark" ANSI palette, named container widths and the window
drag z-index. Also defines a `nohover` custom variant (paired with the `body.nohover` hack in
`wave.ts` to suppress ghost hover after tab remount), the `--zoomfactor` variables updated from
Electron zoom, sysinfo chart tooltip and Monaco scrollbar overrides, an ellipsis helper and a float-up
keyframe. It overlaps heavily with `frontend/app/theme.scss`: the same base colours are restated by
value, while the ANSI palette differs from theme.scss's `--term-*` set, so two token systems coexist
during a migration from SCSS to Tailwind.

## Zenterm mapping
- Collapsed into the single `DesignTokens` contract in `zenterm-view-api`; the accent ramp is regenerated in OKLCH (uniform lightness steps) instead of hand-picked sRGB values, with Dark and Light variants.
- Zoom is a native GPUI scale factor (Retina DPI handled by `zenterm-window-shell`), not CSS variables; the `nohover` hack is unnecessary because there is no WebContents swap that could leave stale hover state.
- No Monaco or markdown-package CSS hooks: preview rendering is pure-Rust in `zenterm-file-preview`.
