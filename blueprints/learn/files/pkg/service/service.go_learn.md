# pkg/service/service.go
- source_path: `pkg/service/service.go`
- source_hash: `2d5bee7e31337caf3f93a75b11f0874b430513cdf46692a28b3d4adef9e48444`
- disposition: redesign_clean → plt:zenterm-srv
- depth: how

## What
Reflection-based RPC dispatcher behind the HTTP `POST /wave/service` endpoint (`pkg/web/web.go:464`, invoked at `pkg/web/web.go:125`). `ServiceMap` names six service singletons (block, object, client, window, workspace, userinput). `CallService` takes `WebCallType{service, method, uicontext, args}`, looks the method up by name, converts JSON args into Go parameter types, calls it, and folds the return values into `WebReturnType{success, error, data, updates}`. `ValidateServiceMap` (run at server start, `cmd/server/main-server.go:472`, and by TS codegen) checks method signatures; `*_Meta` methods supply arg names/descriptions for generated TypeScript clients.
Risks: arbitrary exported method invocation by name over a localhost HTTP port (protected only by an auth key header); reflection errors surface at runtime; see validation gaps below.

## How
- Injected parameters are positional by type, not by arg list: a leading `context.Context` gets the request context, and any `UIContext` parameter is filled from the call envelope (required, else error) — evidence: `pkg/service/service.go:330`, `pkg/service/service.go:334`
- JSON → Go conversion is strict per kind: strings/bools must match exactly, numbers must be JSON float64 then narrowed, maps need string keys, structs/pointers go through mapstructure; `nil` becomes the zero value — evidence: `pkg/service/service.go:203`, `pkg/service/service.go:226`, `pkg/service/service.go:91`
- WaveObj polymorphism is special-cased: interface-typed args/returns (single, slice, map) are decoded/encoded through the otype-tagged JSON map, ORef args are parsed from `otype:oid` strings — evidence: `pkg/service/service.go:98`, `pkg/service/service.go:115`, `pkg/service/service.go:172`
- Return folding by type: an `error` sets `error`; an `UpdatesRtnType` slice becomes `updates`; anything else becomes `data`; `success` is set iff no error — evidence: `pkg/service/service.go:285`, `pkg/service/service.go:289`, `pkg/service/service.go:305`
- Validation forbids interface/chan/func/complex types anywhere in arg or return types (recursively through structs, slices, maps), except the whitelisted WaveObj forms and `WaveObjUpdate` — evidence: `pkg/service/service.go:358`, `pkg/service/service.go:377`
- Gap: validation iterates the method set of the struct element type, while all services use pointer receivers, so the per-method checks likely see zero methods; and the `_Meta` return check uses `&&` where `||` is implied — evidence: `pkg/service/service.go:432`, `pkg/service/service.go:436`, `pkg/service/service.go:421`

## Zenterm mapping
- Replaced by typed `zenterm-rpc` over a `0600` Unix socket with PEERCRED UID check (zero TCP, no HTTP endpoint, no auth-key header); methods are a closed Rust enum with serde types, so "call any exported method by name" and runtime reflection disappear.
- Preserve the response shape idea: every mutating call returns its result plus the list of object updates produced in that call (`UpdatesRtnType`), and context-like injection of the caller's UI context (active window/workspace/tab) as an explicit request field.
- `zenterm-srv` hosts the dispatcher; bounded frame sizes replace unbounded HTTP bodies.
