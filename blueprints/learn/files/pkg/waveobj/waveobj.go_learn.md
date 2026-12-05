# pkg/waveobj/waveobj.go
- source_path: `pkg/waveobj/waveobj.go`
- source_hash: `780a99d32d7bdb44e4bc0b43bd0ed51410cae68ddea9276d37520ce54a99de35`
- disposition: redesign_clean → plt:zenterm-core
- depth: how

## What
Core identity + generic (de)serialization layer for every persisted "wave object". Defines the reserved JSON keys (`otype`, `oid`, `version`, `meta`), the `ORef` value type (an `otype:oid` reference that marshals as a single string), and a reflection-based type registry (`RegisterType`) that lets generic code read/write OID, Version and Meta on any registered struct without knowing its concrete type. `ToJson`/`FromJson` turn objects into flat JSON maps tagged with `otype` and back, dispatching on `otype` to the registered Go type. Consumers: `pkg/wstore` (DB rows are JSON blobs), RPC/service layer (ORef strings on the wire), frontend WOS cache. No I/O side effects; risk is that all invariants are enforced by runtime panics at registration rather than the type system.

## How
- ORef canonical form is `otype:oid`, emitted as a JSON string (not an object); empty if either half is empty, and empty-string JSON decodes to the empty ORef — evidence: `pkg/waveobj/waveobj.go:36`, `pkg/waveobj/waveobj.go:58`
- Parsing is strict: exactly two colon fields, otype must be lowercase letters only AND in the `ValidOTypes` whitelist, oid must parse as a UUID — evidence: `pkg/waveobj/waveobj.go:80`, `pkg/waveobj/waveobj.go:86`, `pkg/waveobj/waveobj.go:93`
- `GetOType` must be callable on a nil pointer (state-independent) so the registry can derive otype from a zero value — evidence: `pkg/waveobj/waveobj.go:109`, `pkg/waveobj/waveobj.go:130`
- Registration enforces a structural contract per type: pointer kind, string `OID` tagged `oid`, int `Version` tagged `version`, `Meta` of `MetaMapType`; duplicate otype panics — evidence: `pkg/waveobj/waveobj.go:135`, `pkg/waveobj/waveobj.go:150`, `pkg/waveobj/waveobj.go:161`, `pkg/waveobj/waveobj.go:165`
- Registry is a process-global `sync.Map` keyed by otype; accessors silently return zero values for unknown types instead of erroring — evidence: `pkg/waveobj/waveobj.go:119`, `pkg/waveobj/waveobj.go:186`
- Serialization always re-stamps `otype`/`oid`/`version` into the map after struct decoding, so the reserved keys are authoritative regardless of struct tags — evidence: `pkg/waveobj/waveobj.go:253`
- Deserialization requires `otype` in the payload and decodes via json tags into a fresh zero of the registered type; unknown otype is an error — evidence: `pkg/waveobj/waveobj.go:277`, `pkg/waveobj/waveobj.go:283`
- Typed generic helper checks the decoded concrete type and returns a mismatch error rather than panicking — evidence: `pkg/waveobj/waveobj.go:323`

## Zenterm mapping
- `zenterm-core` keeps the `otype:oid` reference grammar (UUID oid, closed otype enum) as `EntityRef { kind: EntityKind, id: Uuid }` with `Display`/`FromStr`; the reflection registry is replaced by a Rust trait (`Entity { const KIND; fn id(); fn version(); fn meta() }`) so the OID/Version/Meta contract is compile-time, not a startup panic.
- Serde with an internally tagged `otype` field replaces mapstructure; reserved keys stay `otype`/`oid`/`version`/`meta` for fixture parity with `LRN-006`.
- Hardening: unknown/invalid refs must be explicit errors everywhere (no silent zero-value fallbacks as in the Get*/Set* accessors).
