# pkg/blocklogger
- folder: `pkg/blocklogger`

## What
A single file, `blocklogger.go`: a context-scoped logger that writes diagnostic lines (connection debug, shell start decisions, wsh install progress) into a specific block's terminal through a bounded async queue and the `ControllerAppendOutputCommand` RPC. It is imported by blockcontroller, shellexec, jobcontroller and the connection code, so connection problems are visible in the pane where they happen.

## How
- Leaf package: it depends only on wshrpc and wshclient, so any layer can import it without cycles. evidence: `pkg/blocklogger/blocklogger.go:13`
- The block target travels in `context.Context`, so call chains need no extra parameters. evidence: `pkg/blocklogger/blocklogger.go:46`
- Bounded, lossy and ordered: a 1000-slot channel, drop-on-full, a single sender. evidence: `pkg/blocklogger/blocklogger.go:61`
- The server side appends to the block term file through the controller helper (`HandleAppendBlockFile`), so log lines are persisted like PTY output. evidence: `pkg/wshrpc/wshserver/wshserver.go:342`

## Why
### Pane-visible logs via RPC instead of a direct call into blockcontroller
- driver: connection and shell code needs to show progress in the affected pane, but importing blockcontroller from conncontroller or shellexec would create import cycles.
- alternatives: a direct call to `blockcontroller.HandleAppendBlockFile`. Worse because of the cycle (blockcontroller imports both of those packages).
- tradeoff: an RPC hop and base64 for every log line. Messages are dropped under load.
- significance: lower layers report upward through messages, never through imports, which keeps the folder at the bottom of the dependency graph.
- level: I (likely because the only imports are wshrpc and wshclient `pkg/blocklogger/blocklogger.go:13` while the handler lives in wshserver and calls blockcontroller)

## Zenterm mapping
- Absorbed into `zenterm-pty` and `zenterm-durable-job` as a `tracing` layer that routes events with a `block_id` field into a bounded pane-overlay channel. It goes through the zero-secret redaction filter, so no tokens or env values ever reach scrollback.
