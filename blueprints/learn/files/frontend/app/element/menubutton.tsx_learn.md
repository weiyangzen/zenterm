# frontend/app/element/menubutton.tsx
- source_path: `frontend/app/element/menubutton.tsx`
- source_hash: `7f51217d47d5b6a007012255538f4f775dd59c757a2591bc5c90a09a2e690c76`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
`MenuButton`: a compact grey button with text and a chevron that opens a `FlyoutMenu` of items; the button border turns accent-colored while the menu is open. Used for dropdowns in block headers (declared via `HeaderElem` of type `menubutton`).

## How
- Open state mirrored from the flyout's open-change callback to style the trigger — evidence: `frontend/app/element/menubutton.tsx:11`
- Accent border only while open — evidence: `frontend/app/element/menubutton.tsx:14`

## Zenterm mapping
- zenterm-window-shell dropdown button opening a native/GPUI popup menu; open-state accent border via tokens.
