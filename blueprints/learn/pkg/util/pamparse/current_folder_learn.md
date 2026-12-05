# pkg/util/pamparse
- folder: `pkg/util/pamparse`
- depth: how

## What
PAM environment file parsing. `pamparse.go` parses `/etc/environment` and `pam_env.conf`-style files and resolves home/shell from
`/etc/passwd`; `pamparse_test.go` pins quoting, comment, override and placeholder behavior with fixtures. Consumed by `shellexec`.

## How
- Two line grammars, conf format falling back to the simple one — evidence: `pkg/util/pamparse/pamparse.go:63`
- OVERRIDE and DEFAULT are joined with `:` — evidence: `pkg/util/pamparse/pamparse.go:146`
- `@{HOME}`/`@{SHELL}` substitution only — evidence: `pkg/util/pamparse/pamparse.go:116`
- Tests pin `#` truncation inside quotes — evidence: `pkg/util/pamparse/pamparse_test.go:52`

## Zenterm mapping
- `zenterm-core` local-shell env builder with uid-based passwd lookup and no logging of values.
