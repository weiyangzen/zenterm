# pkg/remote/sshclient.go
- source_path: `pkg/remote/sshclient.go`
- source_hash: `990f5036d1ecc4bf3ee4347340cbe390a21021f9802cb409fa1d992b151bd5a4`
- disposition: harden_port → plt:zenterm-conn
- depth: why

## What
Stateless SSH client construction on top of `golang.org/x/crypto/ssh`. `ConnectToClient` takes `SSHOpts` (user, host, port), an optional parent client and a jump counter, then does four things in order:
- merges config keywords: `~/.ssh/config` (via kevinburke/ssh_config, with Match ignored), then `connections.json`, then caller flags, then the parsed user/port;
- connects through each `ProxyJump` hop recursively, up to depth 10;
- builds an `ssh.ClientConfig` (`createClientConfig`);
- dials TCP directly, or tunnels through the parent client.

Auth uses three callbacks: publickey (agent signers first, then identity files one at a time with passphrase prompts), keyboard-interactive, and password (from the secretstore, else a prompt). Every prompt goes through `pkg/userinput`.

Host keys are checked by a known_hosts callback built on skeema/knownhosts. Unknown hosts get a TOFU (trust on first use) write; a changed key is a hard failure. Errors are classified into coded families (`hostkey-changed`, `dial-error/dns`, …) for telemetry.

Side effects: appends to known_hosts, may add keys to the agent, and spawns the user's shell to read `SSH_AUTH_SOCK`.

Risks:
- known_hosts writes are 0644 O_APPEND with no lock and no fsync.
- The TOFU prompt shows the raw base64 key, not a SHA256 fingerprint.
- `ClientConfig.Timeout` is never set, so only the ctx bounds a dial.
- There is no agent forwarding at all.

## How
- known_hosts set: user files plus global files, except root, which uses only the global ones. A file that fails with PathError is dropped and the DB is rebuilt. A format error aborts with `knownhosts-format`. No files at all gives `knownhosts-none`. evidence: `pkg/remote/sshclient.go:596`, `pkg/remote/sshclient.go:623`, `pkg/remote/sshclient.go:612`
- Unknown host (KeyError with empty Want): for each readable file, a 60s confirm prompt (`createUnknownKeyVerifier`) shows the key type and the base64 key. Yes appends a normalized known_hosts line. No returns `user-cancelled`. evidence: `pkg/remote/sshclient.go:675`, `pkg/remote/sshclient.go:517`, `pkg/remote/sshclient.go:681`
- Missing known_hosts: if no readable file accepted the key, the unreadable or missing files get a separate "Known Hosts File Missing" prompt. `writeToKnownHosts` does mkdir 0700, opens the file 0644 (O_APPEND|O_CREATE), asks, writes one line and closes. There is no fsync, lock or atomic rename. evidence: `pkg/remote/sshclient.go:694`, `pkg/remote/sshclient.go:487`, `pkg/remote/sshclient.go:492`
- Re-verify after write: the callback does not trust its own write. It rebuilds an x/crypto knownhosts callback over the files and checks the key again. evidence: `pkg/remote/sshclient.go:746`
- Key mismatch fails closed: it builds a "REMOTE HOST IDENTIFICATION HAS CHANGED" message listing the offending keys, but only `log.Print`s it (showing it in the UI is a TODO). It returns `hostkey-changed` and offers no accept path. Revoked keys return `hostkey-revoked`. evidence: `pkg/remote/sshclient.go:711`, `pkg/remote/sshclient.go:738`, `pkg/remote/sshclient.go:668`
- Publickey: each callback call yields exactly one signer. Agent signers are drained first, then identity files. An unparsable key returns a throwaway RSA-2048 "dummy signer" so the retryable method keeps going. Passphrase-protected keys prompt through userinput unless BatchMode is set. AddKeysToAgent adds the decrypted key to the agent. evidence: `pkg/remote/sshclient.go:302`, `pkg/remote/sshclient.go:252`, `pkg/remote/sshclient.go:347`, `pkg/remote/sshclient.go:376`
- Password: `ssh:passwordsecretname` is resolved from the secretstore (a missing secret is a coded error), else the user is prompted. Keyboard-interactive prompts per question and passes the server's echo flag as `PublicText`. Methods are ordered by PreferredAuthentications. BatchMode disables the interactive methods. evidence: `pkg/remote/sshclient.go:783`, `pkg/remote/sshclient.go:445`, `pkg/remote/sshclient.go:808`
- Identity agent and ProxyJump: IdentityAgent comes from ssh_config. If it is empty, Unix runs `<login shell> -c 'echo ${SSH_AUTH_SOCK}'` and Windows uses the OpenSSH named pipe. IdentitiesOnly skips the agent. ProxyJump hops recurse with empty flags and tunnel through `currentClient.DialContext`. evidence: `pkg/remote/sshclient.go:1061`, `pkg/remote/sshclient.go:772`, `pkg/remote/sshclient.go:930`, `pkg/remote/sshclient.go:855`

## Why
### Delegate host-key verification to the user's known_hosts, adding a GUI TOFU prompt
- driver: reproduce OpenSSH `StrictHostKeyChecking=ask` in a GUI without a TTY, and keep one trust store shared with the `ssh` CLI.
- alternatives: `ssh.InsecureIgnoreHostKey`, which is worse because it allows silent MITM. A private Wave trust DB is worse because it would diverge from OpenSSH's.
- tradeoff: the prompt shows a base64 blob, not `SHA256:`, so users cannot compare it with `ssh-keygen -lf`. It prompts once per candidate file. Appends are non-atomic and the file is 0644.
- significance: the trust decision is persisted and then re-verified (line 746), not just remembered in memory. Removing the re-verify would let a failed write still connect.
- level: V (`pkg/remote/sshclient.go:524` prompt text "the key will be permanently added … to protect from future man-in-the-middle attacks")

### A changed host key is a hard failure that the user fixes outside the app
- driver: MITM detection must not be defeatable with one click.
- alternatives: an "update key and continue" button. Worse because users click through warnings, which turns MITM detection into a formality.
- tradeoff: a legitimate rekey needs a manual known_hosts edit. The detailed warning only reaches the log (the UI bus is a TODO at lines 739-742), so the user sees only a terse error.
- significance: fail-closed on mismatch is the invariant zenterm keeps and strengthens. Any later "accept anyway" path breaks it.
- level: V (`pkg/remote/sshclient.go:731` "please update your known_hosts files to remove the lines with the offending before trying to connect again")

### One identity file per publickey callback, padded with dummy signers
- driver: allow a passphrase prompt between keys. x/crypto stops all publickey attempts if the callback returns an error.
- alternatives: load all signers up front. Worse because it prompts for every passphrase before the server picks a key, and one bad file aborts the rest.
- tradeoff: it generates an RSA-2048 key per bad file (CPU cost), and every attempt counts against the server's MaxAuthTries.
- significance: auth becomes a lazy iterator that can pause for user input. Zenterm's async russh auth loop expresses this naturally.
- level: V (`pkg/remote/sshclient.go:265` "workaround to only process one identity file at a time, even if they have passphrases")

### Keyword cascade ssh_config → connections.json → flags → parsed opts
- driver: `~/.ssh/config` stays the source of truth, with Wave-specific overrides layered on top.
- alternatives: shelling out to the `ssh` binary, which is worse because the GUI cannot intercept prompts or host-key decisions. A Wave-only config is worse because the user has to duplicate it.
- tradeoff: only a subset of keywords is supported: `Match` is ignored (line 92), `ForwardAgent` is not modelled, and identity files are appended in reverse precedence.
- significance: proxies deliberately get no caller flags (line 941), so jump-host auth comes only from ssh_config.
- level: V (`pkg/remote/sshclient.go:914` comment "cascade order: ssh config -> (optional) internal config -> specified flag keywords -> parsed keywords")

### The agent is used only for local authentication and is never forwarded
- driver: auth convenience (agent signers, AddKeysToAgent) without exposing the agent to remote hosts.
- alternatives: honour `ForwardAgent yes`. As a default this is worse, because a compromised remote root could use the forwarded socket.
- tradeoff: users who need a forwarded agent on the remote side, e.g. for VCS pushes, do not get it.
- significance: this matches zenterm's default of forwarding OFF. Zenterm makes the opt-in explicit instead of absent.
- level: I (likely because the `ConnKeywords` merge at `pkg/remote/sshclient.go:1154` has no ForwardAgent field, and no agent-forwarding request appears anywhere in `pkg/`)

## Zenterm mapping
- `zenterm-conn` (russh) `check_server_key` parses `~/.ssh/known_hosts` plus the global files (hashed hosts, `@revoked`/`@cert-authority`) and compares SHA-256 fingerprints. A mismatch or revoked key fails closed with no accept path, and the full warning appears in the UI instead of only the log. TOFU happens only when the host is absent from every file: the prompt shows `SHA256:` and the key type, and the line is written under a lock via temp + fsync + rename at 0600.
- Auth is an async iterator: agent identities, then IdentityFiles, then keyboard-interactive/password. Passphrases and passwords are `secrecy::SecretString` and are zeroized. Passwords come from the OS Keychain (`zenterm-secrets`). No secret or key material is logged, and there is no dummy-signer hack.
- Agent: `SSH_AUTH_SOCK` is read from the process env, never by spawning a shell, and the socket's owner uid is checked. Forwarding is OFF by default and is an explicit per-host opt-in with a warning.
- Connect and auth timeouts are explicit; upstream relies on ctx only. ProxyJump is chained through russh `direct-tcpip` channels with the same depth cap of 10, and every hop is host-key-verified.
