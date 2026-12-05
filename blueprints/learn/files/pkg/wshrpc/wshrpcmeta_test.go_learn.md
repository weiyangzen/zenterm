# pkg/wshrpc/wshrpcmeta_test.go
- source_path: `pkg/wshrpc/wshrpcmeta_test.go`
- source_hash: `e9f64eba3b2928c51732a23f4f3d60fb26f7eed32417d65034305f0a0951a9e2`
- disposition: harden_port → plt:zenterm-rpc
- depth: what

## What
Unit tests for the reflection registry in `wshrpcmeta.go`. One test builds a private three-method test interface and checks that a two-argument method yields command name `twoarg` with two ordered data types (string, int). A second test checks that the real `WshRpcInterface` exposes `testmultiarg` mapped to method `TestMultiArgCommand` with three argument types. Together they pin the naming convention (strip `Command`, lowercase) and the multi-argument support that drives the `MultiArg` wire envelope. No I/O, no side effects; upstream tests are audit-only per route decision and are not ported.

## Zenterm mapping
- `zenterm-rpc` fixtures (authored independently in LRN-006) should assert: command names are stable lowercase identifiers, multi-field requests round-trip through the framed codec, and an unknown command name is rejected at decode time.
- Because zenterm uses a compile-time enum, the equivalent of this test is a serde round-trip + exhaustive-match test rather than a reflection test.
