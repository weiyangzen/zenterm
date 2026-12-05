# pkg/utilds/versionts.go
- source_path: `pkg/utilds/versionts.go`
- source_hash: `00755c0713d8ff76d412e571bc27bdb9a52664bb6a8f4a540394dd918473830b`
- disposition: port_p1 → plt:zenterm-core
- depth: how

## What
A mutex-protected generator of strictly increasing int64 "version timestamps" that follow wall-clock milliseconds whenever possible. It is embedded in the block controllers (shell, durable shell, tsunami) and the job controller. They stamp each status or state broadcast with it, so the frontend can discard stale updates that arrive out of order. No I/O; it reads the system clock.

## How
- When the clock has moved past the last issued value, the value is the current Unix time in milliseconds — evidence: `pkg/utilds/versionts.go:17`, `pkg/utilds/versionts.go:22`
- When two calls land in the same millisecond, or the wall clock steps backwards, it issues last+1 instead, which guarantees strict monotonicity — evidence: `pkg/utilds/versionts.go:18`
- A single mutex serializes generation, so concurrent goroutines never receive duplicates — evidence: `pkg/utilds/versionts.go:14`
- Consumers embed the struct by value in controller state and stamp every runtime-status event with it — evidence: `pkg/blockcontroller/shellcontroller.go:63`, `pkg/jobcontroller/jobcontroller.go:95`
- Property: the versions also serve as approximate, human-readable timestamps while staying a total order within one generator. They are NOT comparable across processes or generators — evidence: `pkg/utilds/versionts.go:10`

## Zenterm mapping
- `zenterm-core` exposes a lock-free `VersionClock` (an `AtomicI64` with a CAS loop that takes the max of now and last+1). It stamps block and job runtime status published on `zenterm-wps`, and subscribers keep "latest version wins" semantics.
- This is separate from the persistent object `version` (store OID/version counters), which stays a plain per-object integer in `zenterm-store`.
