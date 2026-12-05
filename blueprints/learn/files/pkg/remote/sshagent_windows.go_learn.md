# pkg/remote/sshagent_windows.go
- source_path: `pkg/remote/sshagent_windows.go`
- source_hash: `6971c634a55d49189c689fd13c5b30f4218d3948f5145a8a202e194f3385a0bc`
- disposition: harden_port → plt:zenterm-conn
- depth: how

## What
The Windows implementation of `dialIdentityAgent`. It connects to the OpenSSH-for-Windows agent named pipe through `go-winio`, with a 500ms timeout. The pipe path defaults to `\\.\pipe\openssh-ssh-agent` when ssh_config has no `IdentityAgent` (set in sshclient.go). Like the Unix version, it is used only for local auth signers.

## How
- The build tag `windows` mirrors the Unix file, so there is one call site in sshclient.go. evidence: `pkg/remote/sshagent_windows.go:1`
- Bounded dial: `winio.DialPipe` with a 500ms timeout, so a missing agent pipe cannot stall connection setup. evidence: `pkg/remote/sshagent_windows.go:14`
- The default pipe is filled in only when ssh_config gives no IdentityAgent; Unix instead probes `SSH_AUTH_SOCK`. evidence: `pkg/remote/sshclient.go:1063`

## Zenterm mapping
- On Windows hosts, `zenterm-conn` uses a tokio named-pipe client with a bounded connect timeout. The WSL2 bridge never forwards the Windows agent into the distro by default.
