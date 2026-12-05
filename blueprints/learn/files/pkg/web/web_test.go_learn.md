# pkg/web/web_test.go
- source_path: `pkg/web/web_test.go`
- source_hash: `b4d410eba680f7b0540b7aa780eb7f3da34e1d254e203e9b9969e3749d82046f`
- disposition: harden_port → plt:zenterm-rpc
- depth: what

## What
Unit tests for `web.go` handlers using `httptest`, called directly (bypassing `WebFnWrap`, so auth is not exercised). Cases: `/wave/service` rejects a body that only partially decodes (type mismatch in `uicontext`) with 400 and never invokes the service; a service returning an unserializable value yields 500 with no stale `Content-Length` header; `/wave/file` validates `offset` before `zoneid` and returns a single-line 400. Tests register a temporary entry in the global `service.ServiceMap` and clean it up.
Behavior pinned: validate-before-dispatch, error responses carry exactly one line, no partial headers on error.

## Zenterm mapping
- `LRN-006` authors independent fixtures for `zenterm-rpc`: malformed/partial frames rejected before dispatch, oversize frames rejected before allocation, unauthenticated (wrong-UID) peers rejected at accept — the auth path that these upstream tests skip.
