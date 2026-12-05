# frontend/app/suggestion/ (folder)
- folder: `frontend/app/suggestion`
- depth: why
- disposition: replace_redesign → chrome:zenterm-window-shell (behaviour moves to `targets/files`)

## What
Holds `suggestion.tsx`, the reusable typeahead popover (`SuggestionControl`,
`BlockHeaderSuggestionControl`, and empty-state helpers). It is a presentation shell: matching happens
in the Go backend (`pkg/suggestion`, fuzzy file/bookmark search) behind an injected
`fetchSuggestions` function. Used by the preview view (open file path) and the web view (URL/bookmark).

## How
- Fetching is injected (`SuggestionsFnType`), keeping the widget backend-agnostic — evidence: `frontend/types/custom.d.ts:444`
- Stale responses are discarded by request number; backend state is keyed by widget id and released with a dispose request on unmount — evidence: `frontend/app/suggestion/suggestion.tsx:207`
- Popover anchors to the block header via floating-ui and hides until positioned — evidence: `frontend/app/suggestion/suggestion.tsx:295`
- Navigation keys are consumed locally (preventDefault + stopPropagation) so global bindings do not fire — evidence: `frontend/app/suggestion/suggestion.tsx:249`

## Why
### Matching on the backend, rendering on the frontend
- driver: file suggestions need directory listing on local or remote (SSH/WSL) hosts, which only the backend can do; fuzzy ranking near the data avoids shipping whole directories over the WebSocket.
- alternatives: list directories to the renderer and fuzzy-match in JS — worse for remote connections (latency, payload size) and duplicates logic per view.
- tradeoff: per-keystroke RPC round-trips and server-side per-widget caches that need explicit disposal.
- significance: zenterm keeps "match near the data" but in-process: `zenterm-files-model` runs an incremental fuzzy filter on a background worker over the already-loaded virtualized listing, with no RPC.
- level: I (likely because the request carries `widgetid` and `dispose`, implying backend-side caching per widget, `frontend/app/suggestion/suggestion.tsx:218`)

### A shared folder for one generic widget
- driver: two unrelated views (preview, web) need the same typeahead, so it sits outside either view folder.
- alternatives: put it in `element/` — worse because it is coupled to global atoms (config mimetypes) and backend semantics, unlike pure primitives.
- tradeoff: a one-file folder; still reaches into global atoms directly instead of through `WaveEnv`.
- significance: in zenterm, web view is dropped so the widget becomes a files-leaf concern; shared UI primitives go to `zenterm-view-api` only when two leaves truly need them.
- level: I (likely because importers are `view/preview/preview.tsx` and `view/webview/webview.tsx` only)

## Zenterm mapping
- Quick-open / path filter is part of `zenterm-files-view` (keyboard-first, GPUI key context), fed by `zenterm-files-model` and the hot-CWD bus; URL suggestions and favicon loading are dropped with the web view.
