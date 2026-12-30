//! Quick Connect / Command Palette (`⇧⌘K`) and strict Interactive Auth / TOFU / Red-Alert
//! MITM modal state (`V15` §2.4 & §3.3, `DEC-12`).
use std::collections::BTreeMap;
use uuid::Uuid;
use zenterm_vault::{HostProtocol, VaultSnapshot};
use zenterm_view_api::{ConnectionRef, InteractiveChallenge, InteractiveResponse, view_kind};

/// Action dispatched when an entry in the Command Palette is triggered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaletteAction {
    /// Connect to a saved Vault host by UUID.
    ConnectHost(Uuid),
    /// Quick-connect to a URI (`ssh://`, `telnet://`, `serial://`, `mosh://`, or `user@host`).
    QuickConnect(String),
    /// Open or focus a built-in view (`hosts`, `tunnels`, `snippets`, `files`).
    OpenView(&'static str),
    /// Open a local folder workspace picker.
    OpenFolder,
    /// Open Dual-Pane SFTP mode between Local and the active remote host.
    OpenDualSftp,
    /// Insert a snippet into the active terminal without auto-executing.
    FillSnippet { body: String, execute: bool },
    /// Launch a saved Workspace Template in a new tab.
    OpenTemplate(Uuid),
    /// Save the active tab layout as a named Workspace Template.
    SaveTemplate(String),
    /// Toggle Broadcast Input across all terminal panes in the active tab.
    ToggleBroadcast,
    /// One-click pinned-first Bento grid optimization for visible panes (`CHR-026`).
    OptimizeLayout,
    /// Open right-sidebar Call for Grid drawer (`CHR-026`).
    CallGridDrawer,
}

/// Category tag shown on the left of a palette row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaletteCategory {
    QuickConnect,
    Host,
    Tunnel,
    Snippet,
    Template,
    Command,
}

impl PaletteCategory {
    pub fn badge(self) -> &'static str {
        match self {
            PaletteCategory::QuickConnect => "CONNECT",
            PaletteCategory::Host => "HOST",
            PaletteCategory::Tunnel => "TUNNEL",
            PaletteCategory::Snippet => "SNIPPET",
            PaletteCategory::Template => "TEMPLATE",
            PaletteCategory::Command => "ACTION",
        }
    }
}

/// One scored row in the Command Palette list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaletteItem {
    pub category: PaletteCategory,
    pub title: String,
    pub subtitle: String,
    pub action: PaletteAction,
}

/// Stateful model for the floating Quick Connect & Command Palette (`⇧⌘K`).
#[derive(Clone, Debug, Default)]
pub struct PaletteState {
    pub query: String,
    pub selected: usize,
    pub snapshot: VaultSnapshot,
    pub broadcast_active: bool,
}

impl PaletteState {
    pub fn new(snapshot: VaultSnapshot, broadcast_active: bool) -> Self {
        Self {
            query: String::new(),
            selected: 0,
            snapshot,
            broadcast_active,
        }
    }

    pub fn push_str(&mut self, text: &str) {
        self.query.push_str(text);
        self.selected = 0;
    }

    pub fn pop_char(&mut self) {
        self.query.pop();
        self.selected = 0;
    }

    pub fn clear_query(&mut self) {
        self.query.clear();
        self.selected = 0;
    }

    pub fn move_selection(&mut self, delta: isize) {
        let len = self.items().len();
        if len == 0 {
            self.selected = 0;
            return;
        }
        let next = (self.selected as isize + delta).rem_euclid(len as isize) as usize;
        self.selected = next;
    }

    pub fn selected_action(&self) -> Option<PaletteAction> {
        let items = self.items();
        items
            .get(self.selected)
            .or_else(|| items.first())
            .map(|i| i.action.clone())
    }

    /// Build the filtered, ranked list of palette items for `self.query`.
    pub fn items(&self) -> Vec<PaletteItem> {
        let q = self.query.trim();
        let q_low = q.to_ascii_lowercase();
        let mut out = Vec::new();

        // 1. Direct Quick Connect whenever query looks like a URI or user@host[:port].
        if !q.is_empty() && parse_quick_connect_uri(q).is_ok() {
            let normalized = normalize_quick_connect(q);
            out.push(PaletteItem {
                category: PaletteCategory::QuickConnect,
                title: format!("Quick Connect → {q}"),
                subtitle: normalized.clone(),
                action: PaletteAction::QuickConnect(normalized),
            });
        }

        // 2. Vault Hosts (favorites & recently connected first).
        let mut hosts: Vec<_> = self.snapshot.active_hosts().collect();
        hosts.sort_by(|a, b| {
            b.favorite
                .cmp(&a.favorite)
                .then_with(|| b.last_connected_ms.cmp(&a.last_connected_ms))
                .then_with(|| a.label.cmp(&b.label))
        });
        for h in hosts {
            let proto = h.protocol.as_str();
            let user = h.username.as_deref().unwrap_or("");
            let tags = h.tags.join(" ");
            let haystack =
                format!("{} {} {} {} {}", h.label, h.hostname, user, proto, tags).to_ascii_lowercase();
            if q_low.is_empty() || fuzzy_matches(&q_low, &haystack) {
                let target = match h.protocol {
                    HostProtocol::Serial => format!("serial://{}", h.hostname),
                    HostProtocol::Telnet => format!("telnet://{}:{}", h.hostname, h.port),
                    HostProtocol::Mosh => format!("mosh://{}:{}", h.hostname, h.port),
                    HostProtocol::Ssh => {
                        if let Some(u) = &h.username {
                            format!("{u}@{}:{}", h.hostname, h.port)
                        } else {
                            format!("{}:{}", h.hostname, h.port)
                        }
                    }
                };
                out.push(PaletteItem {
                    category: PaletteCategory::Host,
                    title: if h.favorite {
                        format!("★ {}", h.label)
                    } else {
                        h.label.clone()
                    },
                    subtitle: format!("[{proto}] {target}"),
                    action: PaletteAction::ConnectHost(h.id),
                });
            }
        }

        // 3. Vault Workspace Templates.
        for tpl in self.snapshot.active_templates() {
            let hay = format!("template {} {}", tpl.label, tpl.panes.len()).to_ascii_lowercase();
            if q_low.is_empty() || fuzzy_matches(&q_low, &hay) {
                out.push(PaletteItem {
                    category: PaletteCategory::Template,
                    title: tpl.label.clone(),
                    subtitle: format!("Open Workspace Template ({} panes)", tpl.panes.len()),
                    action: PaletteAction::OpenTemplate(tpl.id),
                });
            }
        }

        // 4. Vault Snippets.
        for snip in self.snapshot.active_snippets() {
            let hay = format!("snippet {} {} {}", snip.folder, snip.label, snip.body).to_ascii_lowercase();
            if q_low.is_empty() || fuzzy_matches(&q_low, &hay) {
                let rendered = snip.render(&BTreeMap::new());
                out.push(PaletteItem {
                    category: PaletteCategory::Snippet,
                    title: format!("{}/{}", snip.folder, snip.label),
                    subtitle: rendered.lines().next().unwrap_or("").to_string(),
                    action: PaletteAction::FillSnippet {
                        body: rendered,
                        execute: false,
                    },
                });
            }
        }

        // 5. Vault Tunnels.
        for pf in self.snapshot.active_port_forwards() {
            let hay = format!("tunnel {} {}:{}", pf.label, pf.bind_host, pf.bind_port).to_ascii_lowercase();
            if !q_low.is_empty() && fuzzy_matches(&q_low, &hay) {
                out.push(PaletteItem {
                    category: PaletteCategory::Tunnel,
                    title: pf.label.clone(),
                    subtitle: format!("{}:{} ({:?})", pf.bind_host, pf.bind_port, pf.kind),
                    action: PaletteAction::OpenView(view_kind::TUNNELS),
                });
            }
        }

        // 6. Built-in Shell Actions.
        let broadcast_title = if self.broadcast_active {
            "Stop Broadcast Input"
        } else {
            "Start Broadcast Input (All Panes in Tab)"
        };
        let open_folder_subtitle = format!(
            "Add a new Layer-1 workspace from a local directory {}",
            zenterm_view_api::platform::shortcut_hint("(⇧⌘O)", "(Ctrl+Shift+O)")
        );
        let builtins = [
            (
                "Open Hosts Vault",
                "Browse hosts, groups, ~/.ssh/config, identities, known_hosts, .ztvault sync",
                PaletteAction::OpenView(view_kind::HOSTS),
            ),
            (
                "Open Port Forwarding Tunnels",
                "Manage -L local, -R remote, -D dynamic SOCKS5 tunnels",
                PaletteAction::OpenView(view_kind::TUNNELS),
            ),
            (
                "Open Snippets & Multi-Host Runner",
                "Run parameterized snippets across multiple SSH hosts",
                PaletteAction::OpenView(view_kind::SNIPPETS),
            ),
            (
                "Open Dual-Pane SFTP Transfer",
                "Local ↔ Remote or Remote ↔ Remote SFTP with transfer queue",
                PaletteAction::OpenDualSftp,
            ),
            (
                broadcast_title,
                "Mirror typed keystrokes to all terminal panes in this tab",
                PaletteAction::ToggleBroadcast,
            ),
            (
                "Optimize Grid Layout (Pinned First)",
                "Arrange pinned and normal visible panes in optimal Bento grid (minimized stay docked)",
                PaletteAction::OptimizeLayout,
            ),
            (
                "Call for Grid (#N)…",
                "Move a grid by #N from another PAGE/TAB into the current PAGE without restarting",
                PaletteAction::CallGridDrawer,
            ),
            (
                "Open Local Folder Workspace…",
                open_folder_subtitle.as_str(),
                PaletteAction::OpenFolder,
            ),
            (
                "Save Active Tab as Workspace Template",
                "Snapshot current panes & host bindings into the Vault",
                PaletteAction::SaveTemplate(if q.is_empty() {
                    "Saved Workspace".into()
                } else {
                    q.to_string()
                }),
            ),
        ];
        for (title, subtitle, action) in builtins {
            let hay = format!("{title} {subtitle}").to_ascii_lowercase();
            if q_low.is_empty() || fuzzy_matches(&q_low, &hay) {
                out.push(PaletteItem {
                    category: PaletteCategory::Command,
                    title: title.to_string(),
                    subtitle: subtitle.to_string(),
                    action,
                });
            }
        }

        out.truncate(16);
        out
    }
}

/// Normalize a user Quick Connect string into a canonical [`ConnectionRef`] URI.
pub fn normalize_quick_connect(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.contains("://") || trimmed == "local" {
        trimmed.to_string()
    } else if trimmed.starts_with("/dev/") || zenterm_view_api::platform::is_windows_serial_port(trimmed) {
        format!("serial://{trimmed}?baud=115200")
    } else {
        format!("ssh://{trimmed}")
    }
}

/// Parse a Quick Connect string into a validated [`ConnectionRef`].
pub fn parse_quick_connect_uri(raw: &str) -> Result<ConnectionRef, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains(' ') {
        return Err("empty or whitespace in connection URI".into());
    }
    let normalized = normalize_quick_connect(trimmed);
    normalized.parse::<ConnectionRef>().map_err(|e| e.to_string())
}

/// Simple token + subsequence fuzzy matcher (case-insensitive; caller lowercases).
pub fn fuzzy_matches(query: &str, haystack: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    // Every whitespace-separated token must match either as substring or ordered subsequence.
    query.split_whitespace().all(|tok| {
        if haystack.contains(tok) {
            return true;
        }
        let mut chars = haystack.chars();
        tok.chars().all(|tc| chars.any(|hc| hc == tc))
    })
}

/// State of the strict Interactive Auth / TOFU / Red-Alert MITM Modal (`V15` §2.4, `DEC-12`).
pub struct AuthModalState {
    pub challenge: InteractiveChallenge,
    /// Masked / text input buffers (1 for Password/Passphrase; N for KeyboardInteractive).
    pub inputs: Vec<String>,
    pub active_field: usize,
    pub save_to_keychain: bool,
    responder: Option<Box<dyn FnOnce(InteractiveResponse)>>,
}

impl AuthModalState {
    pub fn new(
        challenge: InteractiveChallenge,
        responder: impl FnOnce(InteractiveResponse) + 'static,
    ) -> Self {
        let field_count = match &challenge {
            InteractiveChallenge::Password { .. } | InteractiveChallenge::Passphrase { .. } => 1,
            InteractiveChallenge::KeyboardInteractive { prompts, .. } => prompts.len(),
            InteractiveChallenge::HostKeyTofu { .. } | InteractiveChallenge::HostKeyMismatch { .. } => 0,
        };
        Self {
            challenge,
            inputs: vec![String::new(); field_count],
            active_field: 0,
            save_to_keychain: false,
            responder: Some(Box::new(responder)),
        }
    }

    /// `true` strictly for `HostKeyMismatch` — renders red-alert MITM warning with ZERO accept bypass.
    pub fn is_mitm_alert(&self) -> bool {
        matches!(self.challenge, InteractiveChallenge::HostKeyMismatch { .. })
    }

    /// Whether an affirmative "accept / submit" action is permitted.
    /// Security invariant (`DEC-12`): ALWAYS `false` for `HostKeyMismatch`!
    pub fn can_accept(&self) -> bool {
        !self.is_mitm_alert()
    }

    /// Display text for field `idx` (masks non-echo secrets as `••••`).
    pub fn masked_display(&self, idx: usize) -> String {
        let raw = self.inputs.get(idx).map(String::as_str).unwrap_or("");
        let echo = match &self.challenge {
            InteractiveChallenge::KeyboardInteractive { prompts, .. } => {
                prompts.get(idx).is_some_and(|p| p.echo)
            }
            _ => false,
        };
        if echo {
            raw.to_string()
        } else {
            "•".repeat(raw.chars().count())
        }
    }

    pub fn push_str(&mut self, text: &str) {
        if let Some(buf) = self.inputs.get_mut(self.active_field) {
            buf.push_str(text);
        }
    }

    pub fn pop_char(&mut self) {
        if let Some(buf) = self.inputs.get_mut(self.active_field) {
            buf.pop();
        }
    }

    pub fn clear_active(&mut self) {
        if let Some(buf) = self.inputs.get_mut(self.active_field) {
            buf.clear();
        }
    }

    pub fn next_field(&mut self) {
        if !self.inputs.is_empty() {
            self.active_field = (self.active_field + 1) % self.inputs.len();
        }
    }

    /// Resolve the modal with an explicit user submission.
    /// Security invariant (`DEC-12`): `HostKeyMismatch` ALWAYS returns `Reject`.
    pub fn submit(mut self) -> InteractiveResponse {
        let resp = match &self.challenge {
            InteractiveChallenge::HostKeyMismatch { .. } => InteractiveResponse::Reject,
            InteractiveChallenge::HostKeyTofu { .. } => InteractiveResponse::AcceptTofu,
            InteractiveChallenge::Password { .. } | InteractiveChallenge::Passphrase { .. } => {
                InteractiveResponse::Secret(self.inputs.first().cloned().unwrap_or_default())
            }
            InteractiveChallenge::KeyboardInteractive { .. } => {
                InteractiveResponse::KeyboardResponses(self.inputs.clone())
            }
        };
        if let Some(cb) = self.responder.take() {
            cb(resp.clone());
        }
        resp
    }

    /// Cancel / disconnect the authentication challenge.
    pub fn cancel(mut self) -> InteractiveResponse {
        let resp = InteractiveResponse::Reject;
        if let Some(cb) = self.responder.take() {
            cb(resp.clone());
        }
        resp
    }
}

impl Drop for AuthModalState {
    fn drop(&mut self) {
        if let Some(cb) = self.responder.take() {
            cb(InteractiveResponse::Reject);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;
    use zenterm_vault::{Host, Snippet, Vault};
    use zenterm_view_api::KeyboardPrompt;

    #[test]
    fn quick_connect_and_fuzzy_palette_matching() {
        let v = Vault::new_personal("Default");
        let mut h = Host::new_ssh(v.id, "Prod EU Edge", "10.20.30.40");
        h.username = Some("deploy".into());
        h.tags = vec!["eu".into(), "prod".into()];
        let snip = Snippet::new(v.id, "ops", "Disk Usage", "df -h");
        let snap = VaultSnapshot {
            vaults: vec![v],
            hosts: vec![h.clone()],
            snippets: vec![snip],
            ..Default::default()
        };

        let mut pal = PaletteState::new(snap, false);
        pal.push_str("ops@10.0.0.9:2222");
        let items = pal.items();
        assert_eq!(items[0].category, PaletteCategory::QuickConnect);
        assert_eq!(
            items[0].action,
            PaletteAction::QuickConnect("ssh://ops@10.0.0.9:2222".into())
        );

        pal.query.clear();
        pal.push_str("eu edge");
        assert!(
            pal.items()
                .iter()
                .any(|i| i.action == PaletteAction::ConnectHost(h.id))
        );

        assert_eq!(
            parse_quick_connect_uri("telnet://192.168.1.1:23").unwrap(),
            ConnectionRef::Telnet {
                host: "192.168.1.1".into(),
                port: 23,
            }
        );
        assert_eq!(
            parse_quick_connect_uri("/dev/ttyUSB0").unwrap(),
            ConnectionRef::Serial {
                port: "/dev/ttyUSB0".into(),
                baud: 115_200,
            }
        );
        assert_eq!(normalize_quick_connect("compute-1"), "ssh://compute-1");
        assert_eq!(normalize_quick_connect("COM3"), "serial://COM3?baud=115200");
    }

    #[test]
    fn mitm_modal_is_strictly_fail_closed_with_zero_accept_bypass() {
        let seen = Rc::new(RefCell::new(None));
        let seen_cb = Rc::clone(&seen);
        let modal = AuthModalState::new(
            InteractiveChallenge::HostKeyMismatch {
                host: "prod.example.com".into(),
                port: 22,
                expected: "SHA256:expected".into(),
                presented: "SHA256:attacker".into(),
            },
            move |r| *seen_cb.borrow_mut() = Some(r),
        );
        assert!(modal.is_mitm_alert());
        assert!(!modal.can_accept(), "MITM mismatch must have ZERO 1-click accept");
        let res = modal.submit();
        assert_eq!(res, InteractiveResponse::Reject);
        assert_eq!(*seen.borrow(), Some(InteractiveResponse::Reject));
    }

    #[test]
    fn tofu_and_masked_2fa_modals_resolve_safely() {
        let mut pw = AuthModalState::new(
            InteractiveChallenge::Password {
                host: "ops@box".into(),
                prompt: "Password:".into(),
            },
            |_| {},
        );
        pw.push_str("s3cr3t");
        assert_eq!(pw.masked_display(0), "••••••");
        assert!(!pw.masked_display(0).contains("s3cr3t"));
        pw.save_to_keychain = true;
        assert_eq!(pw.submit(), InteractiveResponse::Secret("s3cr3t".into()));

        let mut kbd = AuthModalState::new(
            InteractiveChallenge::KeyboardInteractive {
                name: "2FA".into(),
                instructions: "Enter OTP".into(),
                prompts: vec![
                    KeyboardPrompt {
                        prompt: "User:".into(),
                        echo: true,
                    },
                    KeyboardPrompt {
                        prompt: "OTP:".into(),
                        echo: false,
                    },
                ],
            },
            |_| {},
        );
        kbd.push_str("ops");
        kbd.next_field();
        kbd.push_str("123456");
        assert_eq!(kbd.masked_display(0), "ops");
        assert_eq!(kbd.masked_display(1), "••••••");
        assert_eq!(
            kbd.submit(),
            InteractiveResponse::KeyboardResponses(vec!["ops".into(), "123456".into()])
        );
    }
}
