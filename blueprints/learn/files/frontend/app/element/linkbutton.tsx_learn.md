# frontend/app/element/linkbutton.tsx
- source_path: `frontend/app/element/linkbutton.tsx`
- source_hash: `238819d14c7d90b1838cae0369bfd372ff42f54dcd54df850b4fd56358fefa51`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
`LinkButton`: an anchor styled as a grey solid button (`button grey solid link-button`), passing through `href`, `target`, `rel`, `onClick`, etc., with children wrapped in an inner span. Used for external links rendered as buttons.

## How
- All anchor attributes forwarded unchanged; no URL validation here — evidence: `frontend/app/element/linkbutton.tsx:25`

## Zenterm mapping
- zenterm-window-shell link-styled button that opens URLs only through the shared allowlisted opener (`https`/`http`/`mailto`; `file` requires confirm).
