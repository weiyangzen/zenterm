# pkg/util/procinfo/procinfo_windows.go
- source_path: `pkg/util/procinfo/procinfo_windows.go`
- source_hash: `86120029505c6d056edab15a9ef4ef684c936660e5eff9a47bd9e6d758e56960`
- disposition: harden_port → term:zenterm-pty
- depth: how

## What
The Windows `GetProcInfo`. `MakeGlobalSnapshot` enumerates every process once with `CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS)`, collecting pid → (ppid, exe name, thread count). `GetProcInfo` looks up the pid in the snapshot, then opens the process with `PROCESS_QUERY_LIMITED_INFORMATION` to read CPU times (`GetProcessTimes`, FILETIME 100 ns units) and RSS (`GetProcessMemoryInfo` from psapi via a lazy proc). Status and uid are left unset.
Risks: unsafe sizeof for Win32 struct sizes, and the snapshot is a point-in-time view.

## How
- The snapshot is required: a missing or wrong-typed snapshot is an error, and a pid absent from it maps to `ErrNotFound`. evidence: `pkg/util/procinfo/procinfo_windows.go:86`, `pkg/util/procinfo/procinfo_windows.go:92`
- Least privilege: `PROCESS_QUERY_LIMITED_INFORMATION` instead of full query rights, which works for more processes without elevation. evidence: `pkg/util/procinfo/procinfo_windows.go:106`
- Struct sizing: Win32 calls need `dwSize`/`cb` set, so the entry size is assigned before the snapshot walk and the counters size before the memory query. evidence: `pkg/util/procinfo/procinfo_windows.go:56`, `pkg/util/procinfo/procinfo_windows.go:126`
- One-pass enumeration amortises the cost when the process viewer lists many pids. evidence: `pkg/util/procinfo/procinfo_windows.go:46`

## Zenterm mapping
- Windows is Tier-2 for zenterm. If ported, this lives in `zenterm-pty`'s unsafe shim using the `windows` crate. The Windows cwd fallback (reading another process's PEB) is deliberately not implemented, so cwd on Windows depends on OSC 7 from the pwsh integration.
