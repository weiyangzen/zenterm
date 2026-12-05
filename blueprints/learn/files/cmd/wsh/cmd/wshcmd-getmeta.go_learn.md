# cmd/wsh/cmd/wshcmd-getmeta.go
- source_path: `cmd/wsh/cmd/wshcmd-getmeta.go`
- source_hash: `231863470a72ad23ade04ee5588a2c904e3429a68755b1566b6832438f3ff2af`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
`wsh getmeta [-b ref] [-v] [--raw] [--clear-prefix] [key|prefix:*]...` reads the metadata map of any object (block by default via `this`, but also tab/workspace/client refs). With no keys it prints the whole map as indented JSON. A single exact key prints only its value. Several keys or `name:*` prefix patterns print a filtered object: missing exact keys appear as `null`, a prefix pattern also includes the bare base key, and `--clear-prefix` emits the special `prefix:*: true` clearing key, so the output can be fed straight back into `setmeta --json` to replace a whole namespace. `--raw` prints singleton strings unquoted.

## How
- Namespaced meta keys use a colon convention (`term:*`, `cmd:*`). The prefix filter matches on that namespace — evidence: `cmd/wsh/cmd/wshcmd-getmeta.go:42`
- Round-trip design: `--clear-prefix` adds the clear marker that setmeta understands as delete-namespace-first — evidence: `cmd/wsh/cmd/wshcmd-getmeta.go:47`
- Explicit nulls for missing exact keys keep the output shape stable for scripts — evidence: `cmd/wsh/cmd/wshcmd-getmeta.go:67`
- Output shape depends on arity (value vs object) — evidence: `cmd/wsh/cmd/wshcmd-getmeta.go:93`
- Raw mode only applies to string singletons and falls back to JSON otherwise — evidence: `cmd/wsh/cmd/wshcmd-getmeta.go:107`

## Zenterm mapping
- `zt meta get` keeps the namespace-prefix filter and the get-then-set round trip, serialized with `serde_json`. Meta is a typed struct with a free-form extension map in `zenterm-store`. Reads outside the caller's workspace are refused for remote `zt`.
