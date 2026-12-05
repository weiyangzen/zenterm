# cmd/wsh/cmd/wshcmd-jobdebug.go
- source_path: `cmd/wsh/cmd/wshcmd-jobdebug.go`
- source_hash: `b7412396d11355f45d8a0f78547ecb94c184d9c8231b9ec2abf0156f0b6612ab`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
Hidden `wsh jobdebug` command tree, the operator console for the **durable job controller**. RPC setup runs in a persistent pre-run. The verbs are `list [--json]` (all job records joined with the set of currently connected job ids), `delete --jobid`, `deleteall`, `prune` (delete jobs whose manager is no longer `running`), `terminate` (ask a job manager to exit), `disconnect` and `reconnect` (drop or re-establish the controller-to-manager link), `reconnectconn --conn` (reconnect every job on a connection), `getoutput --jobid` (stream the job's `term` blockfile through the stream broker), `start --conn cmd args...` (start a `task` job with an empty env), `attachjob` and `detachjob` (bind a job to a block, or unbind it), and `blockattachment` (show which job a block has). It exposes the job lifecycle state machine to the CLI.

## How
- Job lifecycle verbs mirror the controller's state machine: start, attach/detach to a block, disconnect/reconnect the link, terminate, delete the record — evidence: `cmd/wsh/cmd/wshcmd-jobdebug.go:117`
- Liveness is two-sourced: the stored job record plus the live connected-ids set, reconciled at list time — evidence: `cmd/wsh/cmd/wshcmd-jobdebug.go:169`
- Prune is a reconciliation sweep that deletes records whose manager status is not `running`, best effort per job — evidence: `cmd/wsh/cmd/wshcmd-jobdebug.go:290`
- Job output is a blockfile named `term` keyed by job id, read with the same 64 KiB-window stream reader as `readfile` — evidence: `cmd/wsh/cmd/wshcmd-jobdebug.go:362`
- Jobs started from here get an empty env and no term size (a debug-only shortcut) — evidence: `cmd/wsh/cmd/wshcmd-jobdebug.go:387`
- Bulk reconnect per connection is the recovery path after an SSH drop — evidence: `cmd/wsh/cmd/wshcmd-jobdebug.go:339`

## Zenterm mapping
- Not shipped as a hidden tree. `zt jobs list|attach|detach|kill|prune` is the small user-facing subset over `zenterm-durable-job`, and controller internals (disconnect/reconnect) are debug-feature only.
- Reconciliation on reconnect is automatic in `zenterm-conn` (reconnect all jobs for a connection on link restore), and `prune` runs on startup. Job output reads use the same credit-based stream as `zt term scrollback`.
