# pkg/suggestion (folder)
- folder: `pkg/suggestion`
- depth: how

## What
The backend for the typeahead suggestion service behind the UI's file and URL pickers. `suggestion.go` is the RPC entry point (`FetchSuggestions` / `DisposeSuggestions`). It parses queries, fuzzy-ranks results with fzf's algorithm, and builds file and bookmark suggestions. `filewalk.go` lists one directory per request through a global LRU+TTL cache merged by `singleflight`. Both wsh RPC servers expose the package, so file suggestions run wherever the files are: locally in wavesrv, or on the SSH host via the remote wsh helper.

## How
- One package-level entry point dispatches on suggestion type; unsupported types return an error — evidence: `pkg/suggestion/suggestion.go:139`
- The same function is wired into the local and remote RPC servers, so remote completion needs no SFTP round trips — evidence: `pkg/wshrpc/wshserver/wshserver.go:1447`, `pkg/wshrpc/wshremote/wshremote.go:98`
- Per-widget cache scoping: entries are keyed by widget id, and dispose clears them when the picker closes — evidence: `pkg/suggestion/filewalk.go:134`, `pkg/suggestion/suggestion.go:135`
- Bounded work: one non-recursive `ReadDir` capped at 1000 entries, a top-50 heap, and channel streaming that stops on context cancellation — evidence: `pkg/suggestion/suggestion.go:376`, `pkg/suggestion/suggestion.go:381`, `pkg/suggestion/filewalk.go:142`
- Stale replies are rejected by echoing the request number — evidence: `pkg/suggestion/suggestion.go:486`

## Zenterm mapping
- File suggestions move into `zenterm-files-model`, which reads through the `zenterm-fs` VFS so local and SSH share one path. The default base is the hot-CWD (`zenterm-cwd`) rather than `~`.
- Bookmark suggestions are dropped (no web block, no favicon fetch).
- Security: canonical-path containment and no symlink-escape following on every listing, no global background goroutine, and cache invalidation driven by `watch` events instead of a 60 s TTL.
