# pkg/service/blockservice/blockservice.go
- source_path: `pkg/service/blockservice/blockservice.go`
- source_hash: `660d8a661ae02fca33c1fc62bdea4b51f9345b662763d38b60b9aaf0ed9b9c20`
- disposition: redesign_clean → plt:zenterm-srv
- depth: how

## What
Block-scoped frontend service. `GetControllerStatus` returns the runtime status of a block's controller (shell/cmd); `SaveTerminalState` stores a serialized terminal snapshot (`full` or `preview`) as blockfile `cache:term:<type>` with file meta `ptyoffset` and `termsize`; `CleanupOrphanedBlocks` enqueues a `cleanuporphaned` layout action for a tab and returns updates. A stale `SendCommand_Meta` describes a method that no longer exists.
Dependencies: `blockcontroller`, `filestore`, `wcore`, `wstore`. Risks: snapshot content is caller-supplied and unbounded in size.

## How
- Terminal snapshot is keyed to the PTY byte offset at capture time plus terminal size, so a restore can replay only output after that offset — evidence: `pkg/service/blockservice/blockservice.go:59`
- State type is whitelisted to `full`/`preview` before composing the blockfile name, preventing arbitrary file names — evidence: `pkg/service/blockservice/blockservice.go:50`
- Block existence is checked first; file creation tolerates "already exists" by ignoring the MakeFile error, then overwrites content and merges meta — evidence: `pkg/service/blockservice/blockservice.go:46`, `pkg/service/blockservice/blockservice.go:54`, `pkg/service/blockservice/blockservice.go:63`
- Orphan cleanup is delegated to the frontend layout owner by queueing an action with a fresh id rather than deleting blocks in Go — evidence: `pkg/service/blockservice/blockservice.go:79`, `pkg/service/blockservice/blockservice.go:83`
- Mutating calls wrap the context with an updates collector and return the collected updates — evidence: `pkg/service/blockservice/blockservice.go:78`, `pkg/service/blockservice/blockservice.go:87`

## Zenterm mapping
- Terminal snapshot + `ptyoffset` + `termsize` semantics move to `zenterm-durable-job`/`zenterm-term-view` (term leaf) with a size cap; storage through `zenterm-store` blockfile API.
- Orphan cleanup becomes a direct `zenterm-layout` reconciliation (tree leaves vs tab blocks) in-process; controller status is a typed `zenterm-rpc` query over the `0600` UDS.
