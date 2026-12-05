# pkg/util/pamparse/pamparse_test.go
- source_path: `pkg/util/pamparse/pamparse_test.go`
- source_hash: `4f0d2379305ce19c4acc61cfd28519025baef9eae20d3072267b2e0bf4fa9e55`
- disposition: port_p1 → plt:zenterm-core
- depth: what

## What
Black-box tests writing fixture files to a temp dir. The `/etc/environment` case pins the lenient quoting rules (unbalanced quotes
are trimmed only at the start, mixed quote kinds are accepted), `export` prefix support, spaces kept in unquoted values, commented
lines skipped, no `$VAR` expansion, and `#` truncation even inside quotes. The conf-file case pins DEFAULT-only, DEFAULT+OVERRIDE
(colon-joined override-first), `@{HOME}` substitution with explicit opts, escaped spaces preserved, and fallback to `KEY=VALUE` lines.

## Zenterm mapping
- Port these fixtures as `zenterm-core` golden tests so env construction for local shells stays compatible with common PAM files; add a passwd-not-found case.
