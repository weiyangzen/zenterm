# frontend/app/reset.scss
- source_path: `frontend/app/reset.scss`
- source_hash: `3554c89a1f654165a7160e9ca69530eeabc154014cea336abb588b971b75a311`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: what

## What
A CSS reset placed in `@layer base` (a Tailwind-preflight-style normaliser). It forces border-box
sizing and zero margins/padding/borders on all elements, normalises headings, lists, media elements
(block display, middle alignment), `hr`, bold/small/sub/sup, form controls and placeholders (50 %
currentColor via `color-mix`), textarea resize, and WebKit date-time pseudo-elements. Imported only from
`app.scss`. It exists so that browser default styles do not leak into the app chrome and so that
Tailwind utilities and the older SCSS modules compose predictably.

## Zenterm mapping
- Dropped entirely: GPUI has no user-agent stylesheet, so there is nothing to reset. Element defaults (no margin, explicit sizing) are the native behaviour of the GPUI element builder.
- The only intent worth keeping is "predictable zero-default layout", which `zenterm-view-api::DesignTokens` spacing constants express explicitly.
