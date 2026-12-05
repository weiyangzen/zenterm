# cmd/wsh/cmd/wshcmd-test.go
- source_path: `cmd/wsh/cmd/wshcmd-test.go`
- source_hash: `f520a51b09aef2ea56c332d2853ecc103ea9de31f8f834bbf2d704ae7befbc64`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
Hidden `wsh test` developer command. After the standard RPC setup it calls a multi-argument test RPC (string, int, bool) and prints the result. It is a smoke test that positional multi-arg RPC marshalling works end to end through the router. It is not user-facing.

## How
- It uses the shared `preRunSetupRpcClient`, so it exercises the full JWT → socket → authenticate path — evidence: `cmd/wsh/cmd/wshcmd-test.go:15`
- It sends heterogeneous positional args to check that generated-client marshalling handles more than one arg — evidence: `cmd/wsh/cmd/wshcmd-test.go:24`
- Hidden from help output — evidence: `cmd/wsh/cmd/wshcmd-test.go:13`

## Zenterm mapping
- Not ported as a CLI verb. The equivalent coverage is an integration test in `zenterm-rpc` (`tests/`) that spins up an in-process UDS server and round-trips typed requests, so the production binary carries no hidden debug verbs.
