# frontend/app/theme.scss
- source_path: `frontend/app/theme.scss`
- source_hash: `0af40ae873acf5f704f7ad329b67fe3a084e7df7fd473459aaecdd5678dac5e6`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: what

## What
The legacy (pre-Tailwind) design-token sheet: a single `:root` block of CSS custom properties that every
SCSS module reads. Groups: base text/background/border/accent colours and fonts (Inter UI 14 px, Hack
mono 12 px); semantic error/warning/success; block chrome (radius 8 px, header height 30 px, header
font 700 11 px); a hand-numbered z-index ladder for layout layers (magnified/ephemeral nodes, resize
handles, overlays, modals, drag region) with a comment mirroring xterm.css's own z-indexes; modal,
toggle, form, button (green/grey/red/yellow) colours; eight connection-icon colours; sysinfo chart
colours; and the 16-colour ANSI + foreground/background/selection/cursor terminal palette.
Dark theme only; light mode does not exist here. Values are raw sRGB hex/rgba, chosen ad hoc (accent
green `rgb(88,193,66)` is repeated as `--tab-green`, `--link-color`, `--term-bright-green`).
Risks/defects: the modal shadow token embeds a property name inside its value (invalid CSS, silently
ignored); the same palette is duplicated with different numbers in `frontend/tailwindsetup.css`
(e.g. two disagreeing ANSI palettes), so there is no single source of truth.

## How
- Tokens are runtime CSS variables on `:root`, so user theme overrides and window opacity can be swapped without recompiling styles — evidence: `frontend/app/theme.scss:4`
- Global z-order is managed as a manually numbered ladder in one place to keep layout overlays, modals and the drag region from fighting — evidence: `frontend/app/theme.scss:47`
- Terminal palette is declared here as the canonical 16+6 colours "for consistency" with plugins — evidence: `frontend/app/theme.scss:120`
- Defect: modal shadow value is malformed (contains a nested property name) — evidence: `frontend/app/theme.scss:87`

## Zenterm mapping
- Replaced by one versioned `DesignTokens` struct in `platform/crates/zenterm-view-api/` consumed by chrome, term and files leaves (no leaf->leaf coupling); tokens are typed Rust values, so malformed or duplicated tokens fail at compile time instead of silently.
- Palette is redesigned in OKLCH with perceptually uniform lightness for the six workspace accent dots (Sage, Cobalt, Amber, Orchid, Teal, Coral) and ships Dark + Light themes, verified by golden screenshots in `CHR-004`.
- The z-index ladder disappears: GPUI paints in explicit element order/layers, so overlay ordering is structural, not numeric.
- Terminal ANSI palette lives once in the term theme tokens (consumed by `zenterm-term-view`) instead of two diverging copies.
