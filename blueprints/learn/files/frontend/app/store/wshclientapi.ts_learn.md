# frontend/app/store/wshclientapi.ts
- source_path: `frontend/app/store/wshclientapi.ts`
- source_hash: `087dd28350c97994cf294484b915ebf5f1191c69fdc9419d930625bd8ac6e461`
- disposition: replace_redesign → app:zenterm-desktop
- depth: how

## What
Generated (by `cmd/generate/main-generatets.go`) typed facade `RpcApiType` / singleton `RpcApi` over the full wsh command set: 169 call-style and 7 response-stream commands (activity, file ops, conn/ssh control, controller input, event pub/sub, secrets get/set, job manager, WSL, AI, etc.). Each method takes a `WshClient`, data and `RpcOpts`, and either delegates to `wshRpcCall`/`wshRpcStream` or to an injected mock client. No logic beyond dispatch; types come from the generated global `.d.ts`. Security significance: the renderer can invoke every server command, including `getsecrets`/`setsecrets` and `controllerinput`, so renderer compromise equals full backend compromise.

## How
- Single source of truth: the TS facade is generated from the Go command declarations, keeping wire names and types in lock-step — evidence: `frontend/app/store/wshclientapi.ts:4`
- Mock seam: a `MockRpcClient` can be installed and intercepts every call/stream before the real client (used for previews/tests) — evidence: `frontend/app/store/wshclientapi.ts:17`
- Call vs stream split is encoded in the return type (Promise vs AsyncGenerator) and in the generated comment tag — evidence: `frontend/app/store/wshclientapi.ts:346`
- Secret read surface is directly exposed to UI code — evidence: `frontend/app/store/wshclientapi.ts:454`
- Raw terminal input injection is a generic RPC callable from any renderer client — evidence: `frontend/app/store/wshclientapi.ts:171`
- One shared module-level instance — evidence: `frontend/app/store/wshclientapi.ts:1079`

## Zenterm mapping
- zenterm-rpc defines commands once as Rust types (serde) shared by daemon and `zt`; no codegen bridge to a JS layer is needed, and the GPUI UI calls service traits directly.
- Capability split: secrets are only reachable through zenterm-secrets (OS Keychain, `SecretString`) from trusted in-process code; the UDS command set exposed to `zt` excludes secret readback entirely.
- Keep a mock seam as a trait object (`dyn RpcBackend`) for UI golden-screenshot tests.
