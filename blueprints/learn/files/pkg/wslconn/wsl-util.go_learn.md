# pkg/wslconn/wsl-util.go
- source_path: `pkg/wslconn/wsl-util.go`
- source_hash: `befdb1865e54e06e796a97b96dc0bf823ec5c7e23fcdae71bc66f7d93b93bf17`
- disposition: harden_port → plt:zenterm-conn
- depth: how

## What
WSL-side helpers that mirror `remote/connutil.go`: `hasBashInstalled`, OS/arch normalization, `GetClientPlatform` (via `uname -sm` over a genconn WSL client), `GetClientPlatformFromOsArchStr`, `CpWshToRemote` and `IsPowershell`. The install runs as four separate distro commands (mkdir, cat to temp, mv, chmod), using bash-wrapped templates when bash exists and plain templates otherwise.

## How
- Bash detection tries `which bash`, then `where.exe bash`. If neither finds it, the install falls back to the default templates. evidence: `pkg/wslconn/wsl-util.go:27`, `pkg/wslconn/wsl-util.go:144`
- Templated step commands use fixed paths placed inside single-quoted `bash -c`, with no quoting of the substituted values. Template execution errors are ignored. evidence: `pkg/wslconn/wsl-util.go:103`, `pkg/wslconn/wsl-util.go:126`
- All step commands are built before running, each with its own cancellable ctx. Steps then run in order: mkdir, cat, mv, chmod. evidence: `pkg/wslconn/wsl-util.go:161`, `pkg/wslconn/wsl-util.go:169`
- Ending the cat step: after `io.Copy` into stdin, the step's ctx is cancelled and the process is force-killed 1s later. A `context.Canceled` wait error counts as success. evidence: `pkg/wslconn/wsl-util.go:192`, `pkg/wslconn/wsl-util.go:198`, `pkg/wslconn/wsl-util.go:205`
- The final binary appears only after `mv` from the temp file, so the install path is never half-written. evidence: `pkg/wslconn/wsl-util.go:209`

## Zenterm mapping
- The `zenterm-conn` WSL bridge shares one platform-detect and exec abstraction with SSH, so there are no duplicated helpers. Pushing a helper binary is not done by default. Distro files are reached through the `zenterm-fs` WSL provider, using `\\wsl$` paths or exec-channel streaming with atomic temp+rename, and stdin is closed cleanly instead of with kill-after-sleep.
