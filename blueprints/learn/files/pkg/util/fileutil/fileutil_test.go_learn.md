# pkg/util/fileutil/fileutil_test.go
- source_path: `pkg/util/fileutil/fileutil_test.go`
- source_hash: `ed27d0ccea0b6dc2f96c3a8f7da0d997cd92934825b750a536179f899ce7a505`
- disposition: port_p1 → plt:zenterm-core
- depth: what

## What
Tests for the atomic-write helper only: a happy-path write to a temp dir verifies content and that the `.tmp` sibling is gone, and a
failure case (target path pre-created as a directory so rename fails) verifies the temp file is cleaned up and an error is returned.
Byte-range parsing, MIME detection, path heuristics and edit application have no tests here.

## Zenterm mapping
- Port both cases to `zenterm-core` (using `tempfile` dirs) and add tests for byte ranges, the exactly-once edit rule and file permission (0600) on config writes.
