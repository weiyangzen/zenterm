# pkg/jobmanager/mainserverconn.go
- source_path: `pkg/jobmanager/mainserverconn.go`
- source_hash: `b08752452c57e5f57883af1cee2edb48652ee98e6c7abb8de7ea0fe1fb459cb4`
- disposition: harden_port → term:zenterm-durable-job
- depth: how

## What
The RPC server object for one connection to the job manager's Unix socket, normally the WaveTerm main server routed through the remote connserver. It implements the job-side handlers: `AuthenticateToJobManagerCommand`, `StartJobCommand`, `JobPrepareConnectCommand`, `JobStartStreamCommand` and `JobInputCommand`. It also has a `routedDataSender` that pushes stream packets to the reader's route with no-response RPCs.
Authentication is mutual. The peer presents a JWT signed by the main server's key that carries `MainServer=true` and the matching JobId. The manager then authenticates itself back to the server's control route with the job auth token. Only then is the connection marked attached.
Risks: `StartJobCommand` checks only peer auth, not self auth, and logs the command args.

## How
- Peer auth: the JWT is validated against the public key handed over at setup. It requires the `MainServer` claim and a JobId equal to this manager's job. A mismatch is rejected. evidence: `pkg/jobmanager/mainserverconn.go:72`, `pkg/jobmanager/mainserverconn.go:81`
- Mutual auth: after peer validation the manager proves itself to the server with the job auth token over the control route. On failure it rolls back the peer-auth flag. evidence: `pkg/jobmanager/mainserverconn.go:88`, `pkg/jobmanager/mainserverconn.go:53`
- Per-command gating: every mutating handler checks `PeerAuthenticated` first, and PrepareConnect also requires `SelfAuthenticated`. evidence: `pkg/jobmanager/mainserverconn.go:100`, `pkg/jobmanager/mainserverconn.go:111`
- Idempotent close: `sync.Once` closes the socket and the input channel exactly once. evidence: `pkg/jobmanager/mainserverconn.go:32`
- Fire-and-forget data path: stream packets are sent with `NoResponse`, and flow control comes from separate ACKs rather than RPC responses. evidence: `pkg/jobmanager/mainserverconn.go:47`

## Zenterm mapping
- `zenterm-durable-job` keeps mutual authentication, but the first gate is kernel peer credentials (UID match on the 0600 socket). The job token is a second factor, compared in constant time and stored as `SecretString`.
- Every command, `StartJob` included, requires the fully authenticated state, and args/env are never logged.
