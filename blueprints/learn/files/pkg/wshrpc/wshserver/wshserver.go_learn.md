# pkg/wshrpc/wshserver/wshserver.go
- source_path: `pkg/wshrpc/wshserver/wshserver.go`
- source_hash: `489d6d91f2fc6be88e83eb48382ffad20767ea1f9fd15dd47b25e44e726012a6`
- disposition: harden_port → plt:zenterm-rpc
- depth: how

## What
wavesrv's implementation of `WshRpcInterface` (the handler behind the default `wavesrv` route). Methods are thin adapters onto domain packages: object meta and rtinfo (`wstore`), block/tab/workspace lifecycle and layout actions (`wcore`), controller input/resync/destroy (`blockcontroller`), URI file ops (`wshfs`), events (`wps`), config (`wconfig`), connections (SSH/WSL `conncontroller`), secrets (`secretstore`), jobs (`jobcontroller`), builder/AI/telemetry, and misc helpers (temp files, path open, vars). No method performs caller authorization: once a link is trusted by the router, every command here is callable. Highest-risk handlers: `SetSecrets`/`GetSecrets`, `SetConfig`/`SetConnectionsConfig`, `JobControllerStartJob`, `ControllerInput` (keystroke injection into any block), file write/delete/move, `ConnConnect`, `PathCommand` with external open, `SetVar`.

## How
- Event commands derive the subscriber identity from the router-stamped rpc source in the context and refuse when absent; publish fills `Sender` only if the caller left it empty (caller may spoof sender) — evidence: `pkg/wshrpc/wshserver/wshserver.go:511`
- Secret read returns plaintext values for any requested names; set treats a nil value as delete; no caller check — evidence: `pkg/wshrpc/wshserver/wshserver.go:1467`
- Config mutation passes the caller's meta map straight to the base-config writer — evidence: `pkg/wshrpc/wshserver/wshserver.go:554`
- Job start forwards caller-provided command, args and env to the job controller — evidence: `pkg/wshrpc/wshserver/wshserver.go:1526`
- Controller input decodes base64 into a buffer sized from the input length, then forwards to any block id the caller names — evidence: `pkg/wshrpc/wshserver/wshserver.go:326`
- Temp-file write reduces the name to its base, rejects `.`/`..`, writes into a fresh `MkdirTemp` dir with mode 0600 — evidence: `pkg/wshrpc/wshserver/wshserver.go:443`
- Meta updates are logged with the full meta map, so any sensitive meta value lands in the log unredacted — evidence: `pkg/wshrpc/wshserver/wshserver.go:179`
- Telemetry activity input is sanitised (key length <= 20, regex charset, value must be 1) before recording — evidence: `pkg/wshrpc/wshserver/wshserver.go:1314`
- Terminal debug read clamps the requested size to the stored data length before ReadAt — evidence: `pkg/wshrpc/wshserver/wshserver.go:852`
- Event-history read passes the caller's `MaxItems` through; bound is enforced by the broker's ring buffer — evidence: `pkg/wshrpc/wshserver/wshserver.go:550`

## Zenterm mapping
- `zenterm-srv` handlers take a `CallCtx` carrying PEERCRED UID + bound route; each handler is registered with a capability, and the dispatcher rejects mismatches before the handler runs.
- Secrets: no bulk value-return RPC; `SetSecret` accepts `SecretString` and logs only the name. Meta/config logging goes through a redacting formatter.
- Controller input is only accepted for blocks owned by the caller's route (or from the root UI peer); event `Sender` is always overwritten with the authenticated route.
- File ops route through the hardened VFS (no `..`/symlink escape); exec commands accept only argv validated against config.
