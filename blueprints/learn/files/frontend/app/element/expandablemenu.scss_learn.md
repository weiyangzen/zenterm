# frontend/app/element/expandablemenu.scss
- source_path: `frontend/app/element/expandablemenu.scss`
- source_hash: `f690c348f4f97e6c23af0668e06c2b925a9e82a2d713f380bf14c39d49955c2e`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: what

## What
Accordion menu styles: full-width column container; items and group titles as 8/12 px padded flex rows with 4 px radius and ellipsized labels; hover background on group titles; group content shown/hidden by an `open` class, with optional indentation removed in no-indent mode.

## How
- Rows share padding/radius and truncate labels — evidence: `frontend/app/element/expandablemenu.scss:11`
- Group title hover uses the grey button hover background — evidence: `frontend/app/element/expandablemenu.scss:29`

## Zenterm mapping
- Disclosure row tokens (padding, radius, hover) in zenterm-view-api.
