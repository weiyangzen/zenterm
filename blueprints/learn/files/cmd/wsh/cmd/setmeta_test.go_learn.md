# cmd/wsh/cmd/setmeta_test.go
- source_path: `cmd/wsh/cmd/setmeta_test.go`
- source_hash: `b5e42f43c6d73950c767672525815e5ff4c7745987425f335412d2e0001d949e`
- disposition: clean_port → term:zenterm-sh
- depth: what

## What
Table-driven unit tests for the `setmeta` parser. `TestParseMetaSets` covers basic typed values (string, int, float, bool, null), JSON object and array values, slash-nested paths and deep nesting, later assignments overriding earlier nested values, overriding with null, a path segment replacing an existing scalar with a map, and error cases (missing equals sign, malformed JSON). `TestParseMetaValue` checks the scalar inference table directly. These tests record the literal-typing contract that `setmeta`, `setconfig` and `createblock` share. No RPC.

## Zenterm mapping
- Not copied. `zenterm-sh` has its own independently authored parser tests (LRN-006 policy) that target the schema-typed parser, including the cases where it intentionally differs from upstream (no base-0 int inference, so `010` stays a string for string-typed keys).
