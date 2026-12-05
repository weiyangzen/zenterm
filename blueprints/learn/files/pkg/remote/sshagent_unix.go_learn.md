# pkg/remote/sshagent_unix.go
- source_path: `pkg/remote/sshagent_unix.go`
- source_hash: `ec682c04aded1cf2f5c451d85766ef136bd6b26ee63e92113ca9e866503918a9`
- disposition: harden_port → plt:zenterm-conn
- depth: how

## What
The non-Windows implementation of `dialIdentityAgent(agentPath)`. It opens a Unix-domain stream connection to the ssh-agent socket, whose path comes from ssh_config `IdentityAgent` or from `SSH_AUTH_SOCK` (resolved in sshclient.go). The connection is wrapped in an `agent.ExtendedAgent` and used only to list signers for local authentication and to add keys (AddKeysToAgent). It is never forwarded to the remote.

## How
- Platform split by build tag: `!windows` here, a named pipe in the Windows file, and the same unexported function name in both, so sshclient.go stays platform-free. evidence: `pkg/remote/sshagent_unix.go:1`, `pkg/remote/sshagent_unix.go:8`
- Plain `net.Dial("unix")`: no timeout, no check of the socket owner, and no peer credential check. evidence: `pkg/remote/sshagent_unix.go:9`
- Failure is not fatal. The caller logs the error and continues with identity files only, and skips the agent entirely when IdentitiesOnly is set. evidence: `pkg/remote/sshclient.go:773`, `pkg/remote/sshclient.go:772`

## Zenterm mapping
- `zenterm-conn` uses the russh-keys agent client over a tokio `UnixStream`. Before connecting it lstats the socket and requires the owner uid to be ours (or uses peer credentials), with a short connect timeout.
- Agent forwarding is OFF by default (there is no `auth-agent-req@openssh.com` unless the user opts in per host). No agent identity or socket path is logged beyond debug.
