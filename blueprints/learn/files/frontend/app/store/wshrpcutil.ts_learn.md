# frontend/app/store/wshrpcutil.ts
- source_path: `frontend/app/store/wshrpcutil.ts`
- source_hash: `3d2f4c7337aeb5bc2fd60c64d80a01378dd4f6aae50856a903356641ed5dfbc0`
- disposition: replace_redesign → app:zenterm-desktop
- depth: how

## What
Tab-renderer RPC bootstrap. `initWshrpc(routeId)` creates the router with a WS upstream proxy, opens the global WS using the tab route id as `stableid`, creates the singleton `TabRpcClient` (`TabClient`), makes it the WPS client, registers its route, and installs reconnect handlers; also re-exports base helpers. `TabRpcClient` is the client passed as first argument to nearly every frontend RPC call.

## How
- Bootstrap order router → socket connect → client registration, so the first `routeannounce` is queued and replayed on open — evidence: `frontend/app/store/wshrpcutil.ts:14`
- The route id doubles as WS `stableid`, binding transport identity to routing identity — evidence: `frontend/app/store/wshrpcutil.ts:19`
- WPS subscriptions are sent through the tab client, tying subscriptions to this route — evidence: `frontend/app/store/wshrpcutil.ts:22`
- Reconnect re-announces routes, then re-subscribes events — evidence: `frontend/app/store/wshrpcutil.ts:24`
- `UpstreamWshRpcProxy` is duplicated from the base module rather than shared — evidence: `frontend/app/store/wshrpcutil.ts:31`

## Zenterm mapping
- Dropped: zenterm-desktop wires views to in-process core handles at startup. For `zt`, zenterm-rpc derives connection identity from PEERCRED UID plus a server-assigned session id, never a client-chosen string.
