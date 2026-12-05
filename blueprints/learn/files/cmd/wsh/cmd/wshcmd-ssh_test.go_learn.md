# cmd/wsh/cmd/wshcmd-ssh_test.go
- source_path: `cmd/wsh/cmd/wshcmd-ssh_test.go`
- source_hash: `163c50bf6b30ec6dc34d9815a8865eabae815beda70510c1d0673de61a083598`
- disposition: clean_port → term:zenterm-sh
- depth: what

## What
Table-driven unit test for `applySSHOverrides`. It checks that a target with no overrides is preserved verbatim, that a login override replaces or adds the user, that a port override replaces or adds the port, that both overrides compose, and that an unparsable target (containing a space) returns an error only when an override forces parsing. It pins down the user@host:port rewrite contract of `wsh ssh -l/-p`. No RPC, no I/O.

## Zenterm mapping
- Not copied. `zenterm-conn` gets its own independently authored target-parser tests (LRN-006 fixture policy) for the same contract, plus IPv6 `[::1]:22`, empty-user and invalid-port cases, and a regression case for the `--new` connection override bug noted in `wshcmd-ssh.go`.
