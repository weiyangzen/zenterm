# frontend/util/color-validator.ts
- source_path: `frontend/util/color-validator.ts`
- source_hash: `75d49671235c2dd1f3fddd6768c73a2776a3e9604134c94c3b11537f1b5b0a65`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
`validateCssColor(color)` checks a user-supplied colour string (trimmed) with the browser's
`CSS.supports("color", ...)` and, if valid, classifies it as hex/hex3/hex4/hex8, transparent,
currentcolor, a functional notation name (rgb, hsl, oklch, ...), a named keyword, or generic "color";
otherwise it throws. Used by the horizontal and vertical tab components to validate tab flag colours
coming from metadata before applying them as inline styles.

## How
- Validity is delegated to the rendering engine (`CSS.supports`), so the accepted grammar is exactly what Chromium can paint, with no hand-written colour parser — evidence: `frontend/util/color-validator.ts:12`
- Fail-closed when the CSS API is unavailable (e.g. non-DOM test or node context): everything is invalid — evidence: `frontend/util/color-validator.ts:9`
- Classification is a cheap post-validation regex pass; hex variants are distinguished by string length — evidence: `frontend/util/color-validator.ts:18`
- Non-string and blank inputs throw explicitly rather than returning a falsy type — evidence: `frontend/util/color-validator.ts:46`
- Consumer validates metadata-provided flag colours before use as inline style — evidence: `frontend/app/tab/tab.tsx:246`

## Zenterm mapping
- Workspace/tab colours in zenterm are not free-form strings: `zenterm-workspace-model` stores a curated accent token (Sage, Cobalt, Amber, Orchid, Teal, Coral) resolved to OKLCH values via `DesignTokens`, so validation is an enum parse and invalid colours are unrepresentable.
- If custom colours are ever allowed in `zenterm-config`, they are parsed by a Rust colour parser into a typed value at load time (errors reported once), never passed through as strings.
