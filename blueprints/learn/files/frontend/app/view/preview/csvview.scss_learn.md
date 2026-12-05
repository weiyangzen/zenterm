# frontend/app/view/preview/csvview.scss
- source_path: `frontend/app/view/preview/csvview.scss`
- source_hash: `47e59db3a89652cd0543e9606a7c149e0d9b4f762410a7020a8dac8b0c8d0407`
- disposition: replace_redesign → files:zenterm-files-model+zenterm-file-preview+zenterm-files-view
- depth: what

## What
Styles for the CSV table: the view starts at opacity 0 and fades in once measured (`.show`), a hidden absolutely-positioned probe table is used for row-height measurement, `thead`/`tbody` are split into block display so the header stays fixed while the body scrolls (with `overscroll-behavior: contain`), rows are flex, cells are bordered with scrollbar-thumb color tokens, and the sort icon is absolutely positioned in header cells.

## Zenterm mapping
- Replaced by GPUI grid styling from shared DesignTokens (hairline dividers, tabular-nums numeric cells); no measure-then-fade hack needed with native layout.
