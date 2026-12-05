# frontend/app/view/preview/directorypreview.scss
- source_path: `frontend/app/view/preview/directorypreview.scss`
- source_hash: `54836828b3958bf64d276d5ab94d9093b83584c29f257d2cf720d9baf9cb10e2`
- disposition: replace_redesign → files:zenterm-files-model+zenterm-file-preview+zenterm-files-view
- depth: what

## What
Styles for the directory table and the entry-manager popup: full-height container, sticky table head with a shadow pseudo-element shown only when scrolled (`data-scroll-height` attribute), column widths from CSS variables set by TanStack column sizing, col-resize handles, a hidden dummy row for measurement, focused/hover/zebra row states, ellipsis cells, and the floating `.entry-manager-overlay` layout with its button row.

## Zenterm mapping
- Replaced by `zenterm-files-view` GPUI list styling (tokenized focus accent, low-opacity zebra, sticky header hairline) and the inline name-entry component.
