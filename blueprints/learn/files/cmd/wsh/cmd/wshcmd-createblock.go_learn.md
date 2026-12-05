# cmd/wsh/cmd/wshcmd-createblock.go
- source_path: `cmd/wsh/cmd/wshcmd-createblock.go`
- source_hash: `3a33da6ade66049e4a4b89c93e9bf44c5879d8562f4034687cec59cb893d7ba7`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
Hidden low-level `wsh createblock <view> key=value ... [-m]` command. It builds a block definition whose meta is the parsed `key=value` set plus `view=<viewname>`, and sends `createblock` for the current tab (from `WAVETERM_TABID`) with focus on and optional magnify. It prints the new block id. It is a generic escape hatch underneath the friendly verbs (`term`, `view`, `editor`, `web`).
Risk: arbitrary meta keys reach the server unvalidated, so any view/controller/cmd combination can be created from a shell, including a `cmd` block that runs a command.

## How
- The first argument is the view name and the rest are meta assignments, parsed by the shared `parseMetaSets` — evidence: `cmd/wsh/cmd/wshcmd-createblock.go:41`
- The view key is forced last, so it overrides any `view=` in the assignments — evidence: `cmd/wsh/cmd/wshcmd-createblock.go:45`
- Placement is implicit: the tab comes from the env, and the new block is always focused — evidence: `cmd/wsh/cmd/wshcmd-createblock.go:46`
- Prints with `fmt.Printf`, bypassing the CRLF-aware writer (inconsistent with the other verbs) — evidence: `cmd/wsh/cmd/wshcmd-createblock.go:58`

## Zenterm mapping
- Not exposed as a raw meta escape hatch. `zt` offers only typed verbs (`zt term`, `zt view`, `zt edit`, `zt run`), each mapped to a typed `CreateBlock` variant in `zenterm-rpc`, so creating a block cannot smuggle controller or command keys.
