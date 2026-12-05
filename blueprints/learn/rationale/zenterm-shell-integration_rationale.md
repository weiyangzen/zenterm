# zenterm-shell-integration rationale (LRN-005 transform)

## What

Clean-room rc files for zsh, bash, fish and pwsh emitting OSC 7, OSC 133 and OSC 16162, plus shell detection, quoting and `cd_command`. It absorbs `pkg/util/shellutil/*` and its shellintegration scripts.

Traceability footprint: 16 rows in `blueprints/learn/traceability_index.tsv` name this crate (15 as primary owner).
Modes: `generated_support` 2, `many_to_one` 7, `one_to_many` 7. Dispositions: `clean_port` 1, `harden_port` 13, `port_p0` 1, `replace_redesign` 1.
Main upstream areas (rows): `pkg/util/shellutil` (12), `cmd/wsh/cmd` (1), `frontend/app/asset` (1), `frontend/app/view` (1), `pkg/shellexec` (1).

## How

- Behavior parity: integration chains to the user's real dotfiles (ZDOTDIR, rcfile, init-command) — evidence: `blueprints/learn/files/pkg/util/shellutil/shellutil.go_learn.md`
- Clean-room: the rc scripts are re-authored and emit zenterm's own OSC 16162 verbs (ready, running, exit, meta) — evidence: `.b3/leaf_contract.md:31`
- Security hardening: rc files are written atomically, 0600 inside a 0700 dir — evidence: `.b3/leaf_contract.md:38`
- Security hardening: `quote_arg` and `cd_command` never interpolate unquoted text, which closes busy-PTY cd injection (T-13) — evidence: `blueprints/learn/canon/zenterm_security_threat_model.md:25`
- Traceability: rc rows also name zenterm-cwd as consumer of the cwd signal — evidence: `blueprints/learn/mapping_policy.tsv row pkg/util/shellutil/shellintegration/*`
- Test parity: `vt/` fixtures carry OSC 16162, 133 and 7 streams — evidence: `verify/gates/gate_lrn_diff_fixtures.sh`
- Traceability: every absorbed, hardened or dropped invariant is a row with an `absorb:`/`harden:`/`redesign:`/`drop:`/`test-parity:` tag and a back-link to its 1:1 note — evidence: `blueprints/learn/traceability_index.tsv` (16 rows)

## Why

### Own OSC 16162 wire format
- driver: upstream uses its own OSC verb set tied to its RPC
- alternatives: reuse the upstream format, which is worse because it imports upstream structure and couples to its semantics
- tradeoff: third-party shells need zenterm rc files to emit state
- significance: clean shell-state signals for the gutter and for CdTo gating
- level: V (`.b3/leaf_contract.md:31` OSC 16162 wire format, zenterm's own)

### Quote everything injected into a shell
- driver: cd-to-directory from files writes bytes into an interactive shell
- alternatives: escape selectively, which is worse because one missed metacharacter is command execution
- tradeoff: slightly longer command lines
- significance: removes T-13 injection
- level: V (`blueprints/learn/canon/zenterm_security_threat_model.md:25` T-13)
