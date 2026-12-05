# cmd/wsh/cmd/wshcmd-setmeta.go
- source_path: `cmd/wsh/cmd/wshcmd-setmeta.go`
- source_hash: `f3611019ed8992d19525920d98f00676ab82970e84dd7df853c455bb71ae6f94`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
`wsh setmeta [-b ref] [--json file|-] key=value ...` writes metadata on any object (block by default via `this`, or a tab/workspace/client ref). The file also defines the **shared typed-literal parser** that `setconfig` and `createblock` reuse. `parseMetaValue` maps an empty string or `null` to nil (meaning delete), `true`/`false` to bools, a leading `[`/`{`/`"` to JSON, then tries int (any base), then float, and falls back to a string. `parseMetaSets` splits on the first equals sign and treats slashes in the key as a nested path (`a/b/c=1` builds nested maps, replacing non-map intermediates). Optional JSON input (file or stdin) is merged with the CLI pairs, CLI winning and nil deleting, before one `setmeta` RPC (2 s timeout).

## How
- Typed-literal inference order: null/bool, then JSON-ish prefix, then int, then float, then string. Ambiguity resolves toward the narrowest type — evidence: `cmd/wsh/cmd/wshcmd-setmeta.go:62`
- An empty value deletes the key: `key=` and `key=null` both produce nil, which the server treats as remove — evidence: `cmd/wsh/cmd/wshcmd-setmeta.go:63`
- Int parse uses base 0, so `0x10` and `010` are numbers (a surprise for strings like zip codes) — evidence: `cmd/wsh/cmd/wshcmd-setmeta.go:82`
- Slash-separated paths create nested maps and overwrite scalars in the way — evidence: `cmd/wsh/cmd/wshcmd-setmeta.go:142`
- JSON input must be an object (a null top level is rejected), and CLI pairs override it — evidence: `cmd/wsh/cmd/wshcmd-setmeta.go:55`
- An empty update is refused, so no no-op RPC is sent — evidence: `cmd/wsh/cmd/wshcmd-setmeta.go:184`

## Zenterm mapping
- `zt meta set` keeps the `key=value` UX, but values are parsed against the **typed meta schema** in `zenterm-store` (each key has a declared type), so there is no base-0 int guessing. The free-form extension namespace takes JSON only. Nil-deletes and `ns:*` clear semantics are preserved.
- A remote `zt` may set meta only on blocks of its own connection. Security-relevant keys (`controller`, `cmd*`, `connection`) are not settable via `meta set` and require typed verbs.
