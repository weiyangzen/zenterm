# pkg/suggestion/filewalk.go
- source_path: `pkg/suggestion/filewalk.go`
- source_hash: `2a9dfef18bfc89ce2c4c7f86d7a04545bcfc0d70fac923ef084097462341344c`
- disposition: port_p1 → files:zenterm-files-model
- depth: how

## What
The directory-listing backend for typeahead file suggestions. It lists one directory, up to a cap of entries, and streams the results over a channel. A synthetic `..` entry is appended unless the directory is the filesystem root. Results go into a package-global LRU+TTL cache keyed by (widgetId, dir). Concurrent identical listings are merged with `singleflight`. A background ticker started from `init` evicts expired entries every 60 s. Disposing a widget clears that widget's cache keys. The caller is `fetchFileSuggestions` in `suggestion.go`, which runs locally in wavesrv or on the remote host through wsh (`pkg/wshrpc/wshremote/wshremote.go:98`). Side effects: filesystem reads (`os.Open`, `ReadDir`), a goroutine per request to feed the channel, and the global cache.

## How
- Cache policy: at most 20 entries, 60 s TTL, LRU order kept in a doubly linked list; an expired entry is removed when read — evidence: `pkg/suggestion/filewalk.go:24`, `pkg/suggestion/filewalk.go:73`, `pkg/suggestion/filewalk.go:95`
- The cache key is `widgetId|dir`, so each widget's suggestions stay isolated and can be disposed by prefix match — evidence: `pkg/suggestion/filewalk.go:119`, `pkg/suggestion/filewalk.go:134`
- `singleflight` ensures that keystrokes in quick succession for the same widget and dir run only one real `ReadDir` — evidence: `pkg/suggestion/filewalk.go:151`
- The listing is a single bounded `ReadDir(maxFiles)` call (the caller passes 1000) and is NOT recursive. Despite the file name, there is no tree walk — evidence: `pkg/suggestion/filewalk.go:164`, `pkg/suggestion/suggestion.go:376`
- Non-directories are rejected after `Stat`. A mock `..` entry is added only when the parent of dir differs from dir, that is, when dir is not the root — evidence: `pkg/suggestion/filewalk.go:161`, `pkg/suggestion/filewalk.go:173`
- Results are streamed through a buffered channel (size 50) by a goroutine that stops when the context is cancelled. Cache hits replay through the same path — evidence: `pkg/suggestion/filewalk.go:136`, `pkg/suggestion/filewalk.go:142`, `pkg/suggestion/filewalk.go:189`
- Risks: there is no path containment, so `os.Open` follows symlinks and any absolute path or `../` the user types. Cached listings can be up to 60 s stale after a directory changes — evidence: `pkg/suggestion/filewalk.go:152`, `pkg/suggestion/filewalk.go:25`

## Zenterm mapping
- `zenterm-files-model` owns the suggestion listing, but all reads go through the `zenterm-fs` `VfsProvider` (`read_dir`) so local and SSH/SFTP share one code path. Instead of a long-lived TTL, the cache is invalidated by `watch` events or the hot-CWD bus.
- Hardening: the suggestion request carries the resolved hot-CWD root. Listings outside an allowed root need explicit navigation, `..` is computed canonically, symlinked dirs are shown but not followed without `realpath` containment, and there is no global init-time goroutine (cache lifetime is tied to the view model).
