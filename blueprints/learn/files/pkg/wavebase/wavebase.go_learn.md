# pkg/wavebase/wavebase.go
- source_path: `pkg/wavebase/wavebase.go`
- source_hash: `80dfbaa65eb777c693e3b6db361ed9eca7c68be5dbfbb830cb0c56e213f41be0`
- disposition: harden_port → plt:zenterm-config
- depth: how

## What
Leaf "base environment" package with no internal deps beyond `utilfn`: owns the env-var contract between Electron and wavesrv (config home, data home, app path, dev flags, JWT and swap-token var names), well-known file names (`wave.lock`, `wave.sock`, `wave-remote.sock`, `db`, `config`, remote `~/.waveterm/...` paths), directory creation helpers, home-dir expansion, locale detection, and OS/arch/version probes used for telemetry and wsh binary selection. Build version and time are injected here by main-server. Side effects: unsets env vars after caching, spawns `defaults`, `locale`, `sw_vers`, `uname`, `powershell` subprocesses (each with a 2s timeout), creates directories. Risks: home expansion traversal check is ineffective, pre-existing dirs are accepted regardless of permissions, remote job sockets use a predictable path under shared `/tmp`.

## How
- Env-var handoff then scrub: config/data home are mandatory (startup fails if absent) and every `WAVETERM_*` var is unset after caching so child shells do not inherit them — evidence: `pkg/wavebase/wavebase.go:90`
- Data/DB/config/presets/caches dirs are created with mode 0700 via a memoised `CacheEnsureDir` (cache keyed by a logical name, guarded by a mutex) — evidence: `pkg/wavebase/wavebase.go:193`
- `TryMkdirs` only creates when missing and checks "is a directory"; an existing dir with group/world bits or owned by another user is accepted unchanged — evidence: `pkg/wavebase/wavebase.go:270`
- Home expansion handles only `~` and `~/` (plus `~\` on Windows); its traversal guard joins an already-absolute path onto home again and uses a separator-less prefix test, so `~/../x` passes — the check is effectively a no-op — evidence: `pkg/wavebase/wavebase.go:158`
- Local IPC endpoint is a fixed `wave.sock` under the data dir; socket mode is decided by the listener code, not here — evidence: `pkg/wavebase/wavebase.go:182`
- Remote job sockets live in `/tmp/waveterm-<uid>/<jobid>.sock` — a predictable shared-tmp path open to pre-creation/squatting by other local users — evidence: `pkg/wavebase/wavebase.go:480`
- Lazy one-shot probes (`sync.Once`) for lang, macOS version, kernel release, system summary, each bounded by a 2s context timeout — evidence: `pkg/wavebase/wavebase.go:304`
- Supported wsh targets are a fixed allowlist of OS-arch pairs — evidence: `pkg/wavebase/wavebase.go:77`

## Zenterm mapping
- `zenterm-config` absorbs the path model (config dir, data dir, caches dir, socket path, lock file) resolved via platform dirs; no env-var handoff because there is no separate Electron parent.
- Harden: create dirs 0700 and verify owner == current uid and no group/world bits on existing dirs (fail closed); UDS lives inside the 0700 data dir and is created 0600 before `listen`.
- Replace the home expansion with lexical normalisation plus a component-wise `starts_with` check (and canonicalise when used for VFS, see `zenterm-vfs`).
- Remote job sockets go under `$XDG_RUNTIME_DIR` or `~/.zenterm/run` (0700), never shared `/tmp`.
