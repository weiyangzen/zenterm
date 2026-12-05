# frontend/app/element/copybutton.scss
- source_path: `frontend/app/element/copybutton.scss`
- source_hash: `36b1d46ea5acf5b6da4968c3fe5c017e2ba52c53b5d178e07c755d5662188d06`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: what

## What
Single rule: in the copied state the copy button is fully opaque and its icon uses the success color. Provides the green-check confirmation look for `CopyButton`.

## How
- Copied state forces opacity 1 and success color — evidence: `frontend/app/element/copybutton.scss:5`

## Zenterm mapping
- Success-color token in zenterm-view-api; applied by the GPUI copy button.
