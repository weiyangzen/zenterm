# frontend/app/asset/ (folder)
- folder: `frontend/app/asset`
- depth: why
- disposition: replace_redesign → chrome:zenterm-window-shell

## What
Seven SVG files compiled into React components by vite-plugin-svgr: `logo.svg` (Wave logo: about,
launcher, onboarding), `workspace.svg` (workspace switcher button), `magnify.svg` (block magnify
button with animatable arrow classes), `dots-anim-4.svg` (self-animating "connecting" dots),
`claude-color.svg` (Claude Code indicator in terminal headers), plus two unused leftovers
(`magnify-disabled.svg`, `thunder.svg`). All other icons in the app come from Font Awesome classes.

## How
- Every `.svg` is transformed into a default-exported React component (svgr, `svgo: false`, `titleProp: true`), so assets are used as JSX elements — evidence: `electron.vite.config.ts:180`
- Inline SVG enables CSS targeting of inner parts (e.g. tinting with `fill-warning`, animating arrow classes) — evidence: `frontend/app/block/connectionbutton.tsx:70`
- The animated dots carry their own `<style>` and keyframes inside the SVG — evidence: `frontend/app/asset/dots-anim-4.svg:11`
- Claude icon is chosen at runtime by the term model when Claude Code is active — evidence: `frontend/app/view/term/term-model.ts:408`

## Why
### Bespoke SVGs only where Font Awesome lacks a glyph or animation is needed
- driver: Font Awesome covers most icons; custom SVGs are needed for brand marks (Wave, Claude), the custom magnify animation and a self-contained loading animation.
- alternatives: put everything in a custom icon font, or use FA for all — worse because brand logos and multi-part animated icons do not fit an icon font well.
- tradeoff: two icon systems; unused SVGs accumulate (two orphans) since nothing checks usage.
- significance: zenterm uses one lazily loaded icon atlas, keeping the cold-start budget and making every glyph tintable by `DesignTokens`.
- level: I (likely because only these few icons need inner-part styling or are logos; FA is loaded globally in `index.html:8`)

### Inline React components instead of `<img>` URLs
- driver: inline SVG inherits `currentColor` and can be styled/animated by app CSS (tinting, hover, magnify animation).
- alternatives: `<img src>` URLs — worse because external SVG documents cannot be styled by page CSS.
- tradeoff: each icon adds JS bundle weight and DOM nodes per instance.
- significance: in GPUI the equivalent is a monochrome glyph tinted at draw time, so the styling benefit is kept without per-instance DOM cost.
- level: I (likely because `magnify.svg` exposes `arrow` classes that `element/magnify.scss` animates)

## Zenterm mapping
- Assets are replaced by zenterm's own glyph atlas loaded lazily by `zenterm-window-shell`; no upstream artwork (logo, Claude mark) is reused (clean-room + trademark).
- Loading/connecting animations are GPUI-drawn and honour OS Reduce Motion; magnify/workspace glyphs follow the two-layer chrome design (workspaces are always-visible Layer-1 pills, so no switcher icon).
