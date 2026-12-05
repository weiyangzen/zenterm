# pkg/waveobj/objrtinfo.go
- source_path: `pkg/waveobj/objrtinfo.go`
- source_hash: `5fe03d0560632071a555ce161ed81ea65ebedc430d3c6a8dfd7a60b5c1cec8e8`
- disposition: redesign_clean → plt:zenterm-core
- depth: how

## What
Declares `ObjRTInfo`, a typed, never-persisted runtime info record attached (by ORef) to objects such as blocks: shell-integration state (`shell:hascurcwd`, `shell:state`, `shell:type`, `shell:version`, `shell:uname`, `shell:integration`, `shell:omz`, `shell:comp`, `shell:inputempty`, `shell:lastcmd`, `shell:lastcmdexitcode`), plus tsunami, builder and waveai fields. Stored in memory by `pkg/wstore/wstore_rtinfo.go`; written by block controllers / shell integration, read by AI tools and UI. Separating it from `Meta` keeps volatile, high-frequency state out of the DB and out of the version counter.

## How
- Keys use the same `namespace:field` naming as meta keys, and the JSON tag (not Go name) is the external key used by the generic setter — evidence: `pkg/waveobj/objrtinfo.go:10`
- All fields are `omitempty`, so absence and zero are indistinguishable on the wire (e.g. exit code 0 vs unknown) — evidence: `pkg/waveobj/objrtinfo.go:20`
- `shell:hascurcwd` is the flag that tells consumers OSC 7 cwd reporting is live (polling can stop) — evidence: `pkg/waveobj/objrtinfo.go:10`
- Out-of-scope product areas (tsunami, builder, waveai) share the same struct, coupling unrelated features into one type — evidence: `pkg/waveobj/objrtinfo.go:7`, `pkg/waveobj/objrtinfo.go:22`, `pkg/waveobj/objrtinfo.go:26`

## Zenterm mapping
- `zenterm-core` keeps a separate non-persisted `RuntimeInfo` keyed by `EntityRef`, limited to shell-integration fields; it feeds `zenterm-cwd` (`shell:hascurcwd == true` disables process-cwd polling per ARCHITECTURE_SPEC 3).
- Use `Option<T>` fields so "exit code 0" and "unknown" differ; drop tsunami/builder/waveai fields (`DEC-03`).
- `shell:lastcmd` may contain secrets: treat as sensitive (never logged) under the zero-secret log audit.
