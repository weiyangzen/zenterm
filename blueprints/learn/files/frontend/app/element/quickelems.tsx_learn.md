# frontend/app/element/quickelems.tsx
- source_path: `frontend/app/element/quickelems.tsx`
- source_hash: `07701751cf60c1f173d759dabb14d5d8e7a460a336741d2dd0f041119a03c3bf`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Two tiny layout helpers: `CenteredDiv` (centers children in the full parent box) and `CenteredLoadingDiv` (centered "loading..." text). Used for empty/loading/no-view states inside blocks.

## How
- Loading placeholder is a specialization of the centered container — evidence: `frontend/app/element/quickelems.tsx:7`

## Zenterm mapping
- GPUI `div().size_full().flex().items_center().justify_center()` placeholders in zenterm-window-shell; loading text replaced by a subtle native spinner or nothing (cold start target `<= 100 ms`).
