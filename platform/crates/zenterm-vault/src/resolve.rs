//! Cycle-safe Host Group inheritance resolver and Jump-Host chain resolver (`V15` §2.1).
use crate::error::VaultError;
use crate::models::{Host, HostGroup, HostOptions, HostProtocol, Identity, ProxySpec, VaultSnapshot};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;
use zenterm_view_api::ConnectionRef;

/// Maximum group nesting depth before failing closed.
pub const MAX_GROUP_DEPTH: usize = 32;
/// Maximum SSH jump-host chain depth (`V15` §2.2).
pub const MAX_JUMP_HOPS: usize = 8;

/// Fully resolved host after applying ancestor [`HostGroup`] defaults.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EffectiveHost {
    pub host: Host,
    pub protocol: HostProtocol,
    pub hostname: String,
    pub port: u16,
    pub username: Option<String>,
    pub identity: Option<Identity>,
    pub identity_id: Option<Uuid>,
    pub jump_host_id: Option<Uuid>,
    pub proxy: Option<ProxySpec>,
    pub keepalive_secs: u16,
    pub timeout_secs: u16,
    pub auto_reconnect: bool,
    /// Security invariant (`DEC-02`, `V15` §1): always defaults `false`.
    pub agent_forwarding: bool,
    pub theme: Option<String>,
    pub startup_snippet_id: Option<Uuid>,
    pub options: HostOptions,
    /// Ancestor chain from root group down to immediate parent group `(group_id, name)`.
    pub group_lineage: Vec<(Uuid, String)>,
}

impl EffectiveHost {
    pub fn connection_ref(&self) -> ConnectionRef {
        self.host.to_connection_ref(self.username.as_deref(), self.port)
    }
}

/// Resolve `host_id` against `snapshot`, inheriting defaults from root ancestor group
/// down to the host's immediate group, with host-level fields taking precedence.
pub fn resolve_host(snapshot: &VaultSnapshot, host_id: Uuid) -> Result<EffectiveHost, VaultError> {
    let host = snapshot
        .hosts
        .iter()
        .find(|h| h.id == host_id && !h.meta.is_deleted())
        .ok_or(VaultError::NotFound {
            kind: "host",
            id: host_id,
        })?;

    let groups_by_id: HashMap<Uuid, &HostGroup> = snapshot
        .host_groups
        .iter()
        .filter(|g| !g.meta.is_deleted())
        .map(|g| (g.id, g))
        .collect();

    // Collect parent chain from immediate group upward with cycle guard.
    let mut chain: Vec<&HostGroup> = Vec::new();
    let mut visited: HashSet<Uuid> = HashSet::new();
    let mut cursor = host.group_id;
    while let Some(gid) = cursor {
        if !visited.insert(gid) {
            return Err(VaultError::CycleDetected {
                kind: "host_group",
                id: gid,
            });
        }
        if chain.len() >= MAX_GROUP_DEPTH {
            return Err(VaultError::DepthExceeded {
                kind: "host_group",
                max: MAX_GROUP_DEPTH,
            });
        }
        if let Some(group) = groups_by_id.get(&gid).copied() {
            chain.push(group);
            cursor = group.parent_id;
        } else {
            break;
        }
    }
    // Reverse to apply root -> leaf order.
    chain.reverse();

    let mut username: Option<String> = None;
    let mut port: Option<u16> = None;
    let mut identity_id: Option<Uuid> = None;
    let mut jump_host_id: Option<Uuid> = None;
    let mut proxy: Option<ProxySpec> = None;
    let mut keepalive_secs: Option<u16> = None;
    let mut auto_reconnect: Option<bool> = None;
    let mut agent_forwarding: Option<bool> = None;
    let mut theme: Option<String> = None;
    let mut startup_snippet_id: Option<Uuid> = None;
    let mut group_lineage = Vec::with_capacity(chain.len());

    for g in &chain {
        group_lineage.push((g.id, g.name.clone()));
        let d = &g.defaults;
        if d.username.is_some() {
            username = d.username.clone();
        }
        if d.port.is_some() {
            port = d.port;
        }
        if d.identity_id.is_some() {
            identity_id = d.identity_id;
        }
        if d.jump_host_id.is_some() {
            jump_host_id = d.jump_host_id;
        }
        if d.proxy.is_some() {
            proxy = d.proxy.clone();
        }
        if d.keepalive_secs.is_some() {
            keepalive_secs = d.keepalive_secs;
        }
        if d.auto_reconnect.is_some() {
            auto_reconnect = d.auto_reconnect;
        }
        if d.agent_forwarding.is_some() {
            agent_forwarding = d.agent_forwarding;
        }
        if d.theme.is_some() {
            theme = d.theme.clone();
        }
        if d.startup_snippet_id.is_some() {
            startup_snippet_id = d.startup_snippet_id;
        }
    }

    // Host overrides win over group defaults.
    if host.username.is_some() {
        username = host.username.clone();
    }
    // Port: host.port overrides unless left at 0 (inherit).
    let effective_port = if host.port != 0 {
        host.port
    } else {
        port.unwrap_or_else(|| host.protocol.default_port())
    };
    if host.identity_id.is_some() {
        identity_id = host.identity_id;
    }
    if host.jump_host_id.is_some() {
        jump_host_id = host.jump_host_id;
    }
    if host.proxy.is_some() {
        proxy = host.proxy.clone();
    }
    if host.options.keepalive_secs.is_some() {
        keepalive_secs = host.options.keepalive_secs;
    }
    if host.options.auto_reconnect.is_some() {
        auto_reconnect = host.options.auto_reconnect;
    }
    if host.options.agent_forwarding.is_some() {
        agent_forwarding = host.options.agent_forwarding;
    }
    if host.options.theme.is_some() {
        theme = host.options.theme.clone();
    }
    if host.options.startup_snippet_id.is_some() {
        startup_snippet_id = host.options.startup_snippet_id;
    }

    let identity = identity_id.and_then(|iid| {
        snapshot
            .identities
            .iter()
            .find(|i| i.id == iid && !i.meta.is_deleted())
            .cloned()
    });
    if username.is_none() {
        username = identity.as_ref().and_then(|i| i.username.clone());
    }

    Ok(EffectiveHost {
        host: host.clone(),
        protocol: host.protocol,
        hostname: host.hostname.clone(),
        port: effective_port,
        username,
        identity,
        identity_id,
        jump_host_id,
        proxy,
        keepalive_secs: keepalive_secs.unwrap_or(30),
        timeout_secs: host.options.timeout_secs.unwrap_or(15),
        auto_reconnect: auto_reconnect.unwrap_or(true),
        agent_forwarding: agent_forwarding.unwrap_or(false),
        theme,
        startup_snippet_id,
        options: host.options.clone(),
        group_lineage,
    })
}

/// Resolve the full ordered SSH hop chain `[bastion_0, ..., bastion_n, target]` for `host_id`
/// with cycle detection and max-depth enforcement (`MAX_JUMP_HOPS`).
pub fn resolve_jump_chain(snapshot: &VaultSnapshot, host_id: Uuid) -> Result<Vec<EffectiveHost>, VaultError> {
    let mut hops = Vec::new();
    let mut visited = HashSet::new();
    let mut cursor = Some(host_id);
    while let Some(id) = cursor {
        if !visited.insert(id) {
            return Err(VaultError::CycleDetected {
                kind: "jump_host",
                id,
            });
        }
        if hops.len() >= MAX_JUMP_HOPS {
            return Err(VaultError::DepthExceeded {
                kind: "jump_host",
                max: MAX_JUMP_HOPS,
            });
        }
        let eff = resolve_host(snapshot, id)?;
        cursor = eff.jump_host_id;
        hops.push(eff);
    }
    hops.reverse();
    Ok(hops)
}
