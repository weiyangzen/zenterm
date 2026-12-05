# frontend/app/element/button.tsx
- source_path: `frontend/app/element/button.tsx`
- source_hash: `c926475fa4805c42418b37ee826574f5a568f040255adf004e6564b6e7ca055e`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
`Button`: the app-wide button primitive (memoized, ref-forwarding, polymorphic via `as`). It normalizes CSS classes to a variant system: a category (`solid` default, `outlined`, `ghost`) and a color (`green` default, `grey`, `red`, `yellow`), and removes disabled buttons from the tab order. Used by modals, overlays, headers and settings UIs.

## How
- Default variant injection: if no category class is present it adds `solid`, if no color it adds `green` — evidence: `frontend/app/element/button.tsx:22`
- Variant detection is a substring regex on the class string (so unrelated class names containing "grey"/"outline" also match) — evidence: `frontend/app/element/button.tsx:27`
- Disabled buttons get `tabIndex -1` — evidence: `frontend/app/element/button.tsx:34`
- Imperative ref exposes the inner DOM button — evidence: `frontend/app/element/button.tsx:19`

## Zenterm mapping
- zenterm-window-shell `Button` GPUI component with a typed `ButtonStyle { Solid, Outlined, Ghost } × Tone { Accent, Neutral, Danger, Warning }` resolved from zenterm-view-api design tokens — no string matching.
