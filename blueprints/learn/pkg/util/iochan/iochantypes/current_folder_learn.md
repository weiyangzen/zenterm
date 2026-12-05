# pkg/util/iochan/iochantypes
- folder: `pkg/util/iochan/iochantypes`
- depth: how

## What
Leaf types package with one file (`iochantypes.go`) defining the data/checksum stream packet. Exists so `wshrpc` request/response
types can name the packet while `iochan` (which imports `wshrpc`) holds the behavior.

## How
- Packet = optional data + optional checksum; checksum present marks end of stream — evidence: `pkg/util/iochan/iochantypes/iochantypes.go:5`
- The implementation package depends on `wshrpc`, hence the split — evidence: `pkg/util/iochan/iochan.go:18`

## Zenterm mapping
- Collapses into a Rust `enum` frame type in `zenterm-core`'s protocol module; no separate crate.
