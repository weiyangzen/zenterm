# pkg/suggestion/suggestion.go
- source_path: `pkg/suggestion/suggestion.go`
- source_hash: `efcaa052866847e37b5729158f83b704dda1b8e2e0cacdb025ef9b71e2e1a7e0`
- disposition: port_p1 → files:zenterm-files-model
- depth: how

## What
The RPC-facing entry point for typeahead suggestions (`FetchSuggestions`, `DisposeSuggestions`), served by both wsh server implementations (`pkg/wshrpc/wshserver/wshserver.go:1447` and `pkg/wshrpc/wshremote/wshremote.go:98`). It handles two kinds:
- **file**: turns (cwd, query) into a base directory, a display prefix and a search term, lists the directory through `filewalk.go`, fuzzy-ranks the entries, and returns the top 50 with full path, display name, MIME type and match positions.
- **bookmark**: validates the configured web bookmarks, then fuzzy-matches the title and URL and attaches favicons.

Dependencies: fzf's `algo.FuzzyMatchV2`, `wconfig` (bookmarks), `faviconcache`, and `fileutil` (MIME detection). Each response echoes the request's `ReqNum` so the UI can discard stale replies.

## How
- Query grammar: a trailing slash means "list this directory" (empty search term); otherwise the part after the last slash is the search term and the part before it is the directory. As a result, `.` and `..` typed alone count as search filters — evidence: `pkg/suggestion/suggestion.go:55`, `pkg/suggestion/suggestion.go:111`, `pkg/suggestion/suggestion.go:119`
- An empty cwd falls back to `~`. Tilde forms (`~`, `~/...`) are expanded, and absolute queries bypass cwd entirely — evidence: `pkg/suggestion/suggestion.go:66`, `pkg/suggestion/suggestion.go:79`, `pkg/suggestion/suggestion.go:90`
- Top-k selection uses a min-heap capped at 50, so memory stays O(k) however large the directory. Ties go to the shorter filename — evidence: `pkg/suggestion/suggestion.go:340`, `pkg/suggestion/suggestion.go:431`, `pkg/suggestion/suggestion.go:348`
- With no search term, entries keep listing order (score = k − index), and reading stops early once k entries are collected — evidence: `pkg/suggestion/suggestion.go:420`, `pkg/suggestion/suggestion.go:441`
- Matching is case-insensitive: both pattern and candidate are lowercased before fzf V2 matching, and non-positive scores are dropped — evidence: `pkg/suggestion/suggestion.go:407`, `pkg/suggestion/suggestion.go:410`
- Match positions are shifted by the length of the display prefix, so highlights line up with the shown `dir/name` string — evidence: `pkg/suggestion/suggestion.go:462`
- Bookmarks are filtered to parseable URIs with both scheme and host, ordered by `display:order` then key, and scored as the max of the title and URL matches. A stable original index breaks ties — evidence: `pkg/suggestion/suggestion.go:155`, `pkg/suggestion/suggestion.go:195`, `pkg/suggestion/suggestion.go:241`, `pkg/suggestion/suggestion.go:288`
- Suggestion ids are a quick hash of the full path or URL, so they stay stable across requests for UI keying — evidence: `pkg/suggestion/suggestion.go:472`, `pkg/suggestion/suggestion.go:309`

## Zenterm mapping
- `zenterm-files-model` keeps the file-suggestion behavior: the same query grammar, top-k heap, case-insensitive fuzzy scoring (via the `nucleo`/`fuzzy-matcher` crate) and prefix-adjusted match positions. The base dir defaults to the resolved hot-CWD (`zenterm-cwd` 5-level chain) instead of a blind `~`.
- Bookmark/favicon suggestions are dropped along with the web block (zero WebView, zero favicon network fetch).
- Hardening: the resolved base dir goes through `zenterm-fs` canonical containment, with no following of symlink escapes. MIME detection is extension/magic-only, with no content execution. Keep the `ReqNum` stale-response discard.
