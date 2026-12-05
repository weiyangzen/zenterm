# pkg/util/shellutil/shellquote_test.go
- source_path: `pkg/util/shellutil/shellquote_test.go`
- source_hash: `239751d0e116e5441e2970f3bd6af54c92d09b81f230e47096cd3e871526e0cd`
- disposition: harden_port → term:zenterm-shell-integration
- depth: what

## What
A single table-driven test (`TestQuote`) that pins the expected output of the quoting helpers for representative inputs: empty string, safe tokens passed through, strings with spaces, quotes, dollar signs, backslashes and backticks, and tilde-prefixed paths for soft quoting. It checks string equality only and does not execute any shell, so it documents the intended escaping rules without proving shell-level round-trip safety.

## Zenterm mapping
- Carry the cases over as golden tests in `zenterm-shell-integration`, and add execution-based round-trip tests (spawn bash, zsh, fish and pwsh, `printf '%s'` the quoted value, compare bytes) plus a proptest fuzzer.
