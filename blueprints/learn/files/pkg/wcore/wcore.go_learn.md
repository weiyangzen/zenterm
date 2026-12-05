# pkg/wcore/wcore.go
- source_path: `pkg/wcore/wcore.go`
- source_hash: `31db2690a6ca826152149b56ea214ebfca34e8a56d411ded0c8967e7830eab9d`
- disposition: redesign_clean → plt:zenterm-store+chrome:zenterm-workspace-model
- depth: how

## What
Package entry of the "core coordinator" that sits above `wstore` (persistence) and `wps` (pubsub) and below the service/RPC layers. Entry points: `EnsureInitialData` (startup bootstrap of the singleton Client, the first window, and a "Starter workspace" on first launch), `CreateClient`, `GetClientData`, `SendWaveObjUpdate` (re-reads an object and publishes a `waveobj:update` event scoped to its ORef), `ResolveBlockIdFromPrefix` (8-char block-id prefix lookup inside one tab, used by AI tools), `GoSendNoTelemetryUpdate` (cloud ping), and `InitMainServer` (singleton MainServer row holding a generated Ed25519 JWT keypair, base64 in the DB, loaded into `wavejwt`).
Side effects: DB inserts/updates, event publication, a network call to wcloud, and logging of the JWT public key PEM. Risks: the JWT private key is stored in plaintext in the object DB; the telemetry call is network egress; startup bootstrap runs without a transaction.

## How
- Startup bootstrap is idempotent and self-healing: missing Client row → create; empty `TempOID`/`InstallId` → backfill fresh UUIDs and persist — evidence: `pkg/wcore/wcore.go:36`, `pkg/wcore/wcore.go:45`, `pkg/wcore/wcore.go:53`
- Deliberately non-transactional because it runs only at startup (single writer); bounded by a 2s context timeout — evidence: `pkg/wcore/wcore.go:33`
- Exactly one existing window gets `CheckAndFixWindow` (repairs a workspace with zero tabs); several windows are trusted as-is; zero windows creates one, seeding a named/iconed/colored starter workspace only on first launch — evidence: `pkg/wcore/wcore.go:63`, `pkg/wcore/wcore.go:73`, `pkg/wcore/wcore.go:81`
- The first-launch starter workspace is created with `isInitialLaunch=true`, so its first tab gets no layout; the starter layout is applied later (after ToS) by `BootstrapStarterLayout` — evidence: `pkg/wcore/wcore.go:75`
- Object-change notification is "re-read, then publish the full object" keyed by the ORef string scope, so subscribers never see partial diffs — evidence: `pkg/wcore/wcore.go:112`, `pkg/wcore/wcore.go:117`
- The singleton MainServer row lazily generates and persists the keypair once, then decodes and installs it in process memory on every start — evidence: `pkg/wcore/wcore.go:182`, `pkg/wcore/wcore.go:208`
- Background goroutines are wrapped with the panic handler so a telemetry failure never crashes the server — evidence: `pkg/wcore/wcore.go:150`

## Zenterm mapping
- `zenterm-store` keeps the idempotent "ensure singleton client + at least one window/workspace/tab" startup invariant and the full-object update event; the first-launch starter becomes a Layer-1 workspace bound to a folder (`root_path`) with one Layer-2 `Main` tab (no web/sysinfo widgets).
- Dropped: wcloud telemetry ping (`DEC-03`) and the JWT keypair in the object DB (zenterm-rpc authenticates by `0600` UDS + PEERCRED, no bearer tokens); any residual secret goes to `zenterm-secrets` (OS Keychain), never SQLite.
- `ResolveBlockIdFromPrefix` is an AI-tool helper and is dropped together with `aiusechat`.
