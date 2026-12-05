# frontend/app/view/preview/csvview.tsx
- source_path: `frontend/app/view/preview/csvview.tsx`
- source_hash: `869b4b6720a4376699949371e2f6298fc13c3be4159938267791ed20bb54342a`
- disposition: replace_redesign → files:zenterm-files-model+zenterm-file-preview+zenterm-files-view
- depth: how

## What
`CSVView`: parses CSV text with PapaParse and renders a sortable TanStack table with a fixed header and a scrolling body sized to the parent block. Detects header presence heuristically, synthesizes "Column N" names when absent, and coerces numeric-looking strings to numbers for correct sorting. Readonly; the model caps CSV preview at 1 MB.

## How
- Header detection is a heuristic: first row starts with a letter or quote → treat as header — evidence: `frontend/app/view/preview/csvview.tsx:71`
- Header-less data gets generated column names — evidence: `frontend/app/view/preview/csvview.tsx:79`
- Numbers are coerced only when the round-trip string is identical (avoids mangling "007" or "1e3") — evidence: `frontend/app/view/preview/csvview.tsx:94`
- Body height is computed from a hidden probe row times row count, clamped to parent height minus header — evidence: `frontend/app/view/preview/csvview.tsx:120`
- Content is cached per filename in a ref map — evidence: `frontend/app/view/preview/csvview.tsx:61`

## Zenterm mapping
- `zenterm-file-preview`: Rust `csv` crate parse with the same header heuristic and numeric round-trip rule; a virtualized GPUI grid, which lets the 1 MB cap be raised safely.
