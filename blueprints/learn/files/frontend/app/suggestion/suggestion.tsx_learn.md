# frontend/app/suggestion/suggestion.tsx
- source_path: `frontend/app/suggestion/suggestion.tsx`
- source_hash: `d0f1891ab4df23a843210fd3b910bdee7ca632bdf6abf01d944dc9fd44884cdd`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Generic typeahead popover used to pick a file path (preview view) or URL/bookmark (web view). A text
input sits above a scrollable list; each keystroke calls an injected async `fetchSuggestions(query,
{widgetid, reqnum})`, which in production is an RPC to the Go `pkg/suggestion` fuzzy matcher. Items
render an icon (favicon image, configured icon, mimetype-derived icon via config prefix lookup, or
globe/file default) and title/subtext with matched character positions highlighted.
`BlockHeaderSuggestionControl` anchors the popover under the block header found via a `data-role`
query. Keyboard: Up/Down, PageUp/PageDown (10 rows), Enter select, Tab complete, Escape close;
click-outside closes. Callers supply custom empty/no-data children by component type.
Risks: a hook is called conditionally inside `SuggestionIcon` (file branch); favicon `<img>` loads
arbitrary `iconsrc` URLs; highlight positions index UTF-16 code units.

## How
- Out-of-order response protection: a monotonically increasing request number is sent with each query and stale responses (number mismatch) are dropped — evidence: `frontend/app/suggestion/suggestion.tsx:207`
- Backend state is scoped per widget instance (`useId`) and explicitly released on unmount with a `dispose` request, so the server-side directory cache does not leak — evidence: `frontend/app/suggestion/suggestion.tsx:218`
- Popover positioning uses floating-ui anchored to the block header, hidden (opacity 0) until the offset middleware has computed a position, avoiding a flash at (0,0) — evidence: `frontend/app/suggestion/suggestion.tsx:295`
- Selection is clamped to list bounds and the selected row is kept in view with `scrollIntoView` nearest — evidence: `frontend/app/suggestion/suggestion.tsx:240`
- All handled navigation keys preventDefault and stopPropagation so global keybindings never see them while the popover has focus — evidence: `frontend/app/suggestion/suggestion.tsx:249`
- Mimetype icon fallback walks progressively shorter prefixes of the mimetype until a configured icon matches — evidence: `frontend/app/suggestion/suggestion.tsx:76`
- Enter delegates the close decision to the caller (`onSelect` returns true to close), letting callers keep the popover open on invalid input — evidence: `frontend/app/suggestion/suggestion.tsx:264`

## Zenterm mapping
- The files leaf (`zenterm-files-view`) provides an in-process quick-open/filter list over `zenterm-files-model` with a background incremental fuzzy filter worker (per `ARCHITECTURE_SPEC.md` section 3); request-generation tokens replace reqnum, and dropping the GPUI view drops its task (no explicit dispose RPC).
- URL/bookmark suggestions are dropped (no web view). No remote favicon loads: icons come from the bundled atlas keyed by file type.
- Keyboard handling lives in a GPUI focus-scoped key context, so the popover consumes navigation keys without the stopPropagation discipline.
