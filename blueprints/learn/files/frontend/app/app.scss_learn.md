# frontend/app/app.scss
- source_path: `frontend/app/app.scss`
- source_hash: `921cbffca0454d5ab55e391c6ed854a95803a2d923e9145f893df3ad219260cb`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: what

## What
Global stylesheet for the renderer root. Pulls in `reset.scss` and `theme.scss`, locks `html`/`body` to a
full-viewport non-scrolling flex row, sets base text colour/font, and paints the body background from
`--main-bg-color` with `--window-opacity` applied via relative-colour syntax (transparent-window
support). Forces GPU compositing on body (`translateZ(0)`, hidden backface). Defines the `is-transparent`
class used during bootstrap, thin 4 px WebKit scrollbars plus OverlayScrollbars variable bindings, a
hide-scrollbar-until-hover utility, a few helpers (flex spacer, fixed font, error colour) and a
`prefers-reduced-motion` class that tries to zero all transitions.
Defect: the reduced-motion block sets `none` on duration/delay properties, which are not valid
time values, so the override likely does not take effect as intended.

## Zenterm mapping
- Absorbed by `zenterm-window-shell`: window background, opacity and macOS vibrancy are native window properties (`NSVisualEffectView`), not a CSS body background.
- Scrollbars are drawn by GPUI components using `DesignTokens` (thin overlay style) in the files/term views.
- Reduce Motion is read from the OS and gates the `120 ms` tab/hover transitions in code, which `CHR-004` can test deterministically.
