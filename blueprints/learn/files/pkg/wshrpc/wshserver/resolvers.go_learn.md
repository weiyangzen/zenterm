# pkg/wshrpc/wshserver/resolvers.go
- source_path: `pkg/wshrpc/wshserver/resolvers.go`
- source_hash: `8ca14b120ccfe9fffa67820f3f68b69b1f11e9d6163ff147be158234ceb83237`
- disposition: harden_port → plt:zenterm-rpc
- depth: how

## What
Resolves human-friendly object identifiers typed into `wsh` (e.g. `this`, `tab`, `ws`, `client`, `temp`, `tab:3`, a block number `2`, a view instance `term:2`, a full ORef `block:<uuid>`, a full or 8-hex short uuid, or an explicit `discriminator@value`) into concrete ORefs. Context for relative ids (`this`, block numbers, views) is the `BlockId` field in the request plus layout state from `wstore`. Called by `ResolveIdsCommand` in `wshserver.go`, which collects per-id results and only surfaces an error when a single id was requested.

## How
- Parsing is an ordered cascade: explicit `@` discriminator, then keywords, ORef, `tab:N`, view pattern, integer, full uuid, 8-hex short uuid — first match wins — evidence: `pkg/wshrpc/wshserver/resolvers.go:37`
- Input forms are constrained by anchored regexes (tab num up to 3 digits, short uuid 8 hex, view lowercase letters) — evidence: `pkg/wshrpc/wshserver/resolvers.go:31`
- Relative resolution trusts the request's `BlockId` field rather than the caller's authenticated route, so a caller can resolve relative to any block it names — evidence: `pkg/wshrpc/wshserver/resolvers.go:83`
- Tab numbers are 1-indexed and bounds-checked against the workspace's tab list — evidence: `pkg/wshrpc/wshserver/resolvers.go:157`
- Block numbers index the layout's leaf order (1-indexed) with explicit empty and out-of-range errors — evidence: `pkg/wshrpc/wshserver/resolvers.go:191`
- View instances count leaves whose `view` meta matches, returning the Nth — evidence: `pkg/wshrpc/wshserver/resolvers.go:243`
- Short/full uuids resolve via a DB prefix lookup — evidence: `pkg/wshrpc/wshserver/resolvers.go:254`
- Batch semantics: errors are swallowed per id unless exactly one id was asked — evidence: `pkg/wshrpc/wshserver/wshserver.go:219`

## Zenterm mapping
- `zenterm-rpc`/`zenterm-cwd` keep the friendly-id grammar for `zen` CLI parity but resolve `this`/relative forms from the route bound at authentication (the block that spawned the shell), ignoring any client-claimed block id.
- Grammar implemented as a small total parser with unit fixtures per form; ambiguous short-uuid prefixes return an explicit ambiguity error.
