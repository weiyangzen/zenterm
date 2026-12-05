# pkg/wshrpc/wshrpctypes_builder.go
- source_path: `pkg/wshrpc/wshrpctypes_builder.go`
- source_hash: `43e470234833bb664989effe2ea6750a8f6a8121e49263594ad383bf56e6c65d`
- disposition: harden_port → plt:zenterm-rpc
- depth: how

## What
RPC slice for the Tsunami "app builder": list apps and files, read/write/rename/delete app files, write Go source (with formatted output returned), bind secrets to an app, start/stop/restart builder processes, query status/output, check Go toolchain, publish an app, and make a draft from a local app. Types describe app manifests (including declared secrets), directory entries, builder status (including secret bindings and completeness). Zenterm drops the builder feature (DEC-03), so only the shape lessons carry over: this is a write-and-execute surface (write source, then build and run it) exposed over the same trusted RPC as everything else.

## How
- Builder is a composed sub-interface embedded into the main interface, so its commands share the global flat namespace and trust level — evidence: `pkg/wshrpc/wshrpctypes_builder.go:11`
- Source files are written as base64 bodies, then a builder process is started — a write-then-exec chain behind no extra authorization — evidence: `pkg/wshrpc/wshrpctypes_builder.go:79`
- Secret bindings map app-declared secret names to stored secret names; status reports binding completeness — evidence: `pkg/wshrpc/wshrpctypes_builder.go:99`
- App manifests declare required secrets with metadata, letting apps request secrets by name — evidence: `pkg/wshrpc/wshrpctypes_builder.go:130`
- Directory listing results carry a truncation flag and total count, i.e. bounded listings — evidence: `pkg/wshrpc/wshrpctypes_builder.go:49`

## Zenterm mapping
- Dropped from `zenterm-rpc` (no builder/Tsunami). Lesson kept: no command that writes executable content and a command that executes it may share one undifferentiated capability; zenterm has no code-build RPC at all.
- Secret-to-consumer binding, if ever needed, is resolved server-side in `zenterm-secrets` and never returns values over RPC.
