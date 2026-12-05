# pkg/remote/connutil.go
- source_path: `pkg/remote/connutil.go`
- source_hash: `c7adc54a7ad6df919309968e741d5ed9b41c21b06677e0d8e2089c602154abb3`
- disposition: harden_port → plt:zenterm-conn
- depth: how

## What
Helpers for SSH connections:
- `ParseOpts` turns a `user@host:port` connection name into `SSHOpts` using a strict regex.
- `GetClientPlatform` runs `uname -sm` through a `genconn.ShellClient` and normalizes the OS/arch; `GetClientPlatformFromOsArchStr` does the same from the bootstrap line.
- `CpWshToRemote` streams the local wsh binary over an ssh exec session into a temp file, then moves it into place and makes it executable.
- Smaller helpers: `IsPowershell`; `NormalizeConfigPattern`, which builds connection-dropdown names from ssh_config User/Port; `ParseProfiles`.

Side effects: remote mkdir and file writes in the user's home.

## How
- Allow-list for connection names: an optional user, a host that starts alphanumeric with only `[A-Za-z0-9.-]`, and an optional numeric port. Shell metacharacters are rejected before the name reaches ssh_config lookup or log lines. evidence: `pkg/remote/connutil.go:29`
- Arch normalization: x86_64/amd64 become x64 and aarch64 becomes arm64, then the pair is checked against the supported wsh build list. Unsupported platforms fail early. evidence: `pkg/remote/connutil.go:47`, `pkg/remote/connutil.go:74`
- Remote install is `mkdir -p; cat > tmp; mv tmp final; chmod a+x`, so the final binary is replaced by rename and never seen half-written. The template paths are inserted unquoted, which is safe only because they are constants. evidence: `pkg/remote/connutil.go:92`, `pkg/remote/connutil.go:114`
- Copy and wait run concurrently: one goroutine copies stdin while `ProcessContextWait` waits. Cancelling the ctx kills the session, and stderr is captured into the error. evidence: `pkg/remote/connutil.go:142`, `pkg/remote/connutil.go:152`
- Dropdown names default to the local username and omit port 22, so they match `SSHOpts.String()` keys. evidence: `pkg/remote/connutil.go:169`, `pkg/remote/connutil.go:185`

## Zenterm mapping
- `zenterm-conn` keeps the same allow-list grammar for host specs, parsed into a typed `HostSpec`. Platform detection runs `uname -sm` over a russh exec channel.
- No remote binary is auto-installed by default. If a helper is ever pushed: SFTP to a temp file, fsync, rename, checksum verify, and hard-quoted paths. All of this is consent-gated.
