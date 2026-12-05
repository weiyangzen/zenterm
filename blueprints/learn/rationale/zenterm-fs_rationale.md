# zenterm-fs rationale (LRN-005 transform)

## What

A safe VFS (`Vfs` trait, `LocalVfs`, `SftpVfs`, `safe_join`) with atomic conflict-checked writes. It absorbs `pkg/remote/fileshare/*`, `pkg/remote/connparse`, `pkg/filebackup` and markdown asset resolution.

Traceability footprint: 22 rows in `blueprints/learn/traceability_index.tsv` name this crate (8 as primary owner).
Modes: `generated_support` 2, `many_to_one` 2, `one_to_many` 18. Dispositions: `harden_port` 12, `port_p1` 2, `replace_redesign` 8.
Main upstream areas (rows): `frontend/util` (5), `pkg/remote/fileshare` (4), `frontend/app/element` (2), `pkg/remote/connparse` (2), `pkg/suggestion` (2), `pkg/wslconn` (2), `frontend/app/monaco` (1), `pkg/blockcontroller` (1).

## How

- Behavior parity: one provider trait covers local, SFTP and WSL, and no remote helper binary is needed for file ops — evidence: `blueprints/learn/files/pkg/remote/fileshare/wshfs/wshfs.go_learn.md`
- Target idioms: connection URIs become a typed `VfsUri` enum, and unknown schemes (S3) are rejected — evidence: `blueprints/learn/files/pkg/remote/connparse/connparse.go_learn.md`
- Security hardening: `safe_join` rejects absolute paths, `..`, NUL and symlink escape — evidence: `.b3/platform_contract.md:256`
- Security hardening: writes are temp, fsync, rename, with `O_NOFOLLOW` and an mtime conflict check; backups are 0600 in a 0700 cache — evidence: `.b3/platform_contract.md:248`
- Behavior fix: POSIX remote paths keep backslashes as name bytes and are never rewritten — evidence: `blueprints/learn/files/pkg/remote/fileshare/fspath/fspath.go_learn.md`
- Test parity: T-08 traversal and symlink fixtures plus independently authored path tests — evidence: `verify/gates/gate_plt_conn_fs.sh`
- Traceability: every absorbed, hardened or dropped invariant is a row with an `absorb:`/`harden:`/`redesign:`/`drop:`/`test-parity:` tag and a back-link to its 1:1 note — evidence: `blueprints/learn/traceability_index.tsv` (22 rows)

## Why

### Containment at the VFS layer
- driver: upstream file RPCs accept arbitrary paths from any route
- alternatives: validate in each caller, which is worse because one forgotten check is an escape
- tradeoff: contained mode needs canonicalization on every op
- significance: removes T-08 in one place
- level: V (`blueprints/learn/canon/zenterm_security_threat_model.md:20` T-08)

### Stream raw bytes instead of base64 frames
- driver: upstream wraps file chunks in base64 inside JSON packets
- alternatives: keep base64 framing, which is worse because of 33% overhead and full buffering
- tradeoff: streams need explicit bounded windows
- significance: large previews stay within memory caps
- level: I (inferred from the fsutil note)
