# pkg/util/utilfn/partial_test.go
- source_path: `pkg/util/utilfn/partial_test.go`
- source_hash: `437aa0a371edd2d276c02db9f2994eb1433466e5d1339badaca74efb71181a73`
- disposition: port_p1 → plt:zenterm-core
- depth: what

## What
Table-driven white-box test of the JSON repair routine: for each truncated input (open bracket/brace, unclosed strings, trailing
commas, keys missing colon or value, nested incomplete structures, already-complete documents) it asserts the exact repaired string
and that the result is valid JSON. A case for a truncated literal value is commented out, documenting that partial `true/false/null`
tokens are not supported.

## Zenterm mapping
- Port the table as golden tests if zenterm implements partial-JSON parsing in `zenterm-core`; add the truncated-literal case as an explicit expected error.
