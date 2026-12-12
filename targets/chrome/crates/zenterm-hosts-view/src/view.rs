//! Tokenized GPUI Views for Hosts, Groups, Identities, Ed25519 Keygen, Known Hosts,
//! BYO `.ztvault` Sync, Port Forwarding Tunnels, Snippets + Multi-Host Runner, and
//! Workspace Templates (`V15` §2.4 & §3.3, `CHR-014`, `CHR-015`, `CHR-016`).
use crate::model::{
    GroupDraft, HostDraft, HostsModel, HostsSection, IdentityDraft, KeygenDraft, SnippetDraft, TunnelDraft,
};
use gpui::{
    AnyElement, App, ClipboardItem, Context, Div, FocusHandle, Focusable, FontWeight, Hsla,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Task, Window, div, prelude::FluentBuilder, px,
};
use std::rc::Rc;
use std::time::Duration;
use uuid::Uuid;
use zenterm_secrets::SecretString;
use zenterm_vault::{AuthKind, HostProtocol, PortForwardKind};
use zenterm_view_api::host::{BlockView, HostRequest, ShellHostApi};
use zenterm_view_api::{BlockCommand, BlockHeader, BlockId, BlockSpec, DesignTokens, HostError, Placement};

/// Resolved colors derived strictly from [`DesignTokens`] (zero hardcoded theme colors).
#[derive(Clone)]
struct Palette {
    canvas: Hsla,
    header: Hsla,
    card: Hsla,
    selected: Hsla,
    hairline: Hsla,
    accent: Hsla,
    text: Hsla,
    secondary: Hsla,
    muted: Hsla,
    success: Hsla,
    warning: Hsla,
    error: Hsla,
    ui_font: SharedString,
    mono_font: SharedString,
}

impl Palette {
    fn from_tokens(t: &DesignTokens) -> Self {
        Self {
            canvas: t.surface.canvas.into(),
            header: t.surface.pane_header.into(),
            card: t.surface.l2_strip.into(),
            selected: t.surface.selected.into(),
            hairline: t.hairline.into(),
            accent: t.focus_ring.into(),
            text: t.text.primary.into(),
            secondary: t.text.secondary.into(),
            muted: t.text.muted.into(),
            success: t.semantic.success.into(),
            warning: t.semantic.warning.into(),
            error: t.semantic.error.into(),
            ui_font: SharedString::from(t.typography.ui_family.clone()),
            mono_font: SharedString::from(t.typography.mono_family.clone()),
        }
    }
}

/// Which editable input control currently holds caret focus inside [`HostsView`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InputTarget {
    Search,
    HostLabel,
    HostHostname,
    HostPort,
    HostUsername,
    HostTags,
    GroupName,
    GroupDefaultUser,
    GroupDefaultPort,
    TunnelLabel,
    TunnelBindHost,
    TunnelBindPort,
    TunnelTargetHost,
    TunnelTargetPort,
    SnippetFolder,
    SnippetLabel,
    SnippetBody,
    SnippetVar(String),
    IdentLabel,
    IdentUsername,
    IdentKeyPath,
    IdentSecret,
    KeygenLabel,
    KeygenComment,
    KeygenPassphrase,
    TemplateName,
    SyncPath,
    SyncPassphrase,
}

/// Interactive GPUI panel serving `hosts`, `tunnels`, and `snippets` view kinds.
pub struct HostsView {
    pub model: HostsModel,
    host: Rc<dyn ShellHostApi>,
    _spec: BlockSpec,
    focus: FocusHandle,
    active_input: Option<InputTarget>,
    host_port_text: String,
    visible: bool,
    _poll: Task<()>,
}

impl Focusable for HostsView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl HostsView {
    pub fn new(
        spec: BlockSpec,
        host: Rc<dyn ShellHostApi>,
        model: HostsModel,
        cx: &mut Context<Self>,
    ) -> Self {
        let poll = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let ok = this.update(cx, |v, cx| {
                    if v.visible
                        && v.model.section == HostsSection::Tunnels
                        && !v.model.active_tunnels.is_empty()
                    {
                        v.model.refresh_active_tunnels();
                        cx.notify();
                    }
                });
                if ok.is_err() {
                    break;
                }
            }
        });
        Self {
            model,
            host,
            _spec: spec,
            focus: cx.focus_handle(),
            active_input: None,
            host_port_text: "22".into(),
            visible: true,
            _poll: poll,
        }
    }

    /// Gate the 1 s active-tunnel poll when hidden in an inactive tab or off-screen (`CHR-018`).
    pub fn set_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        if self.visible == visible {
            return;
        }
        self.visible = visible;
        if visible && self.model.section == HostsSection::Tunnels && !self.model.active_tunnels.is_empty() {
            self.model.refresh_active_tunnels();
            cx.notify();
        }
    }

    fn sync_host_port_from_text(&mut self) {
        if let Some(d) = &mut self.model.host_draft
            && let Ok(p) = self.host_port_text.trim().parse::<u16>()
        {
            d.port = p;
        }
    }

    fn submit_host_draft(&mut self) {
        self.sync_host_port_from_text();
        if let Some(d) = self.model.host_draft.clone() {
            if let Err(e) = self.model.save_host_draft(d) {
                self.model.last_status = Some(e);
            } else {
                self.active_input = None;
            }
        }
    }

    fn submit_group_draft(&mut self) {
        if let Some(gd) = self.model.group_draft.clone() {
            if let Err(e) = self.model.save_group_draft(gd) {
                self.model.last_status = Some(e);
            } else {
                self.active_input = None;
            }
        }
    }

    fn submit_tunnel_draft(&mut self) {
        if let Some(d) = self.model.tunnel_draft.clone() {
            if let Err(e) = self.model.save_tunnel_draft(d) {
                self.model.last_status = Some(e);
            } else {
                self.active_input = None;
            }
        }
    }

    fn submit_snippet_draft(&mut self) {
        if let Some(d) = self.model.snippet_draft.clone() {
            if let Err(e) = self.model.save_snippet_draft(d) {
                self.model.last_status = Some(e);
            } else {
                self.active_input = None;
            }
        }
    }

    fn submit_identity_draft(&mut self) {
        if let Some(d) = self.model.identity_draft.clone() {
            if let Err(e) = self.model.save_identity_draft(d) {
                self.model.last_status = Some(e);
            } else {
                self.active_input = None;
            }
        }
    }

    fn submit_keygen_draft(&mut self) {
        if let Some(kd) = self.model.keygen_draft.clone() {
            let pass = (!kd.passphrase.is_empty()).then_some(kd.passphrase.as_str());
            match self.model.generate_ed25519_identity(&kd.label, &kd.comment, pass) {
                Ok((_, pub_key, fp)) => {
                    if let Some(d) = &mut self.model.keygen_draft {
                        d.generated_public_key = Some(pub_key);
                        d.generated_fingerprint = Some(fp);
                        d.passphrase.clear();
                    }
                    self.active_input = None;
                }
                Err(e) => {
                    self.model.last_status = Some(e);
                }
            }
        }
    }

    fn submit_template_save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = if self.model.template_name.trim().is_empty() {
            "Saved Layout".to_owned()
        } else {
            self.model.template_name.trim().to_owned()
        };
        let _ = self
            .host
            .request(HostRequest::SaveWorkspaceTemplate { name }, window, cx);
        self.model.refresh();
        self.active_input = None;
    }

    fn submit_sync_export(&mut self) {
        let sd = self.model.sync_draft.clone();
        if sd.passphrase.is_empty() {
            self.model.last_status = Some("Passphrase required".into());
        } else {
            let pbuf = std::path::PathBuf::from(sd.path);
            let pw = SecretString::from(sd.passphrase);
            if let Err(e) = self
                .model
                .export_ztvault_file(&pbuf, &pw, sd.include_secrets, None)
            {
                self.model.last_status = Some(e);
            } else {
                self.active_input = None;
            }
        }
    }

    fn submit_active_form(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(target) = self.active_input.clone() else {
            return false;
        };
        match target {
            InputTarget::Search | InputTarget::SnippetVar(_) => {
                self.active_input = None;
                true
            }
            InputTarget::HostLabel
            | InputTarget::HostHostname
            | InputTarget::HostPort
            | InputTarget::HostUsername
            | InputTarget::HostTags => {
                self.submit_host_draft();
                true
            }
            InputTarget::GroupName | InputTarget::GroupDefaultUser | InputTarget::GroupDefaultPort => {
                self.submit_group_draft();
                true
            }
            InputTarget::TunnelLabel
            | InputTarget::TunnelBindHost
            | InputTarget::TunnelBindPort
            | InputTarget::TunnelTargetHost
            | InputTarget::TunnelTargetPort => {
                self.submit_tunnel_draft();
                true
            }
            InputTarget::SnippetFolder | InputTarget::SnippetLabel => {
                self.submit_snippet_draft();
                true
            }
            InputTarget::SnippetBody => false,
            InputTarget::IdentLabel
            | InputTarget::IdentUsername
            | InputTarget::IdentKeyPath
            | InputTarget::IdentSecret => {
                self.submit_identity_draft();
                true
            }
            InputTarget::KeygenLabel | InputTarget::KeygenComment | InputTarget::KeygenPassphrase => {
                self.submit_keygen_draft();
                true
            }
            InputTarget::TemplateName => {
                self.submit_template_save(window, cx);
                true
            }
            InputTarget::SyncPath | InputTarget::SyncPassphrase => {
                self.submit_sync_export();
                true
            }
        }
    }

    fn trigger_tunnel_toggle(&mut self, rid: Uuid, cx: &mut Context<Self>) {
        if self.model.pending_tunnels.contains(&rid) {
            return;
        }
        let bridges = self.model.tunnels_bridge();
        let active = self.model.is_tunnel_active(rid);
        let rule = if active {
            None
        } else {
            self.model.find_tunnel_rule(rid)
        };
        if !active && rule.is_none() {
            return;
        }
        self.model.pending_tunnels.insert(rid);
        self.model.last_status = Some(if active {
            "Stopping tunnel…".into()
        } else {
            "Starting tunnel…".into()
        });
        cx.notify();
        cx.spawn(async move |this, cx| {
            let res: Result<(), String> = cx
                .background_executor()
                .spawn(async move {
                    if let Some(r) = rule {
                        bridges.start_rule(&r).map(|_| ())
                    } else {
                        bridges.stop_rule(&rid.to_string())
                    }
                })
                .await;
            let _ = this.update(cx, |v, cx| {
                v.model.pending_tunnels.remove(&rid);
                v.model.refresh_active_tunnels();
                match res {
                    Ok(()) => {
                        v.model.last_status = Some(if active {
                            "Tunnel stopped".into()
                        } else {
                            "Tunnel active".into()
                        });
                    }
                    Err(e) => {
                        v.model.last_status = Some(e);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn trigger_snippet_batch(&mut self, sid: Uuid, cx: &mut Context<Self>) {
        if self.model.batch_running {
            return;
        }
        if self.model.batch_selected_hosts.is_empty() {
            self.model.last_status = Some("Select at least one Multi-Host target above".into());
            cx.notify();
            return;
        }
        let Some((label, rendered)) = self.model.render_snippet(sid) else {
            return;
        };
        let hosts = self.model.batch_selected_hosts.clone();
        let batch = self.model.batch_bridge();
        self.model.batch_running = true;
        self.model.last_status = Some(format!("Running snippet \"{label}\" on {} hosts…", hosts.len()));
        cx.notify();
        cx.spawn(async move |this, cx| {
            let results = cx
                .background_executor()
                .spawn(async move { batch.run_on_hosts(&hosts, &rendered) })
                .await;
            let _ = this.update(cx, |v, cx| {
                v.model.apply_batch_results(&label, results);
                cx.notify();
            });
        })
        .detach();
    }

    fn empty_card(id: &'static str, msg: &'static str, p: &Palette) -> gpui::Stateful<Div> {
        div()
            .id(id)
            .p(px(14.0))
            .rounded(px(6.0))
            .bg(p.card)
            .border_1()
            .border_color(p.hairline)
            .text_size(px(12.0))
            .text_color(p.secondary)
            .child(msg)
    }

    fn active_field_mut(&mut self) -> Option<&mut String> {
        let target = self.active_input.clone()?;
        match target {
            InputTarget::Search => Some(&mut self.model.search),
            InputTarget::HostLabel => self.model.host_draft.as_mut().map(|d| &mut d.label),
            InputTarget::HostHostname => self.model.host_draft.as_mut().map(|d| &mut d.hostname),
            InputTarget::HostPort => Some(&mut self.host_port_text),
            InputTarget::HostUsername => self.model.host_draft.as_mut().map(|d| &mut d.username),
            InputTarget::HostTags => self.model.host_draft.as_mut().map(|d| &mut d.tags_csv),
            InputTarget::GroupName => self.model.group_draft.as_mut().map(|d| &mut d.name),
            InputTarget::GroupDefaultUser => self.model.group_draft.as_mut().map(|d| &mut d.default_user),
            InputTarget::GroupDefaultPort => self.model.group_draft.as_mut().map(|d| &mut d.default_port),
            InputTarget::TunnelLabel => self.model.tunnel_draft.as_mut().map(|d| &mut d.label),
            InputTarget::TunnelBindHost => self.model.tunnel_draft.as_mut().map(|d| &mut d.bind_host),
            InputTarget::TunnelBindPort => self.model.tunnel_draft.as_mut().map(|d| &mut d.bind_port),
            InputTarget::TunnelTargetHost => self.model.tunnel_draft.as_mut().map(|d| &mut d.target_host),
            InputTarget::TunnelTargetPort => self.model.tunnel_draft.as_mut().map(|d| &mut d.target_port),
            InputTarget::SnippetFolder => self.model.snippet_draft.as_mut().map(|d| &mut d.folder),
            InputTarget::SnippetLabel => self.model.snippet_draft.as_mut().map(|d| &mut d.label),
            InputTarget::SnippetBody => self.model.snippet_draft.as_mut().map(|d| &mut d.body),
            InputTarget::SnippetVar(k) => Some(self.model.snippet_var_values.entry(k).or_default()),
            InputTarget::IdentLabel => self.model.identity_draft.as_mut().map(|d| &mut d.label),
            InputTarget::IdentUsername => self.model.identity_draft.as_mut().map(|d| &mut d.username),
            InputTarget::IdentKeyPath => self.model.identity_draft.as_mut().map(|d| &mut d.key_path),
            InputTarget::IdentSecret => self.model.identity_draft.as_mut().map(|d| &mut d.secret),
            InputTarget::KeygenLabel => self.model.keygen_draft.as_mut().map(|d| &mut d.label),
            InputTarget::KeygenComment => self.model.keygen_draft.as_mut().map(|d| &mut d.comment),
            InputTarget::KeygenPassphrase => self.model.keygen_draft.as_mut().map(|d| &mut d.passphrase),
            InputTarget::TemplateName => Some(&mut self.model.template_name),
            InputTarget::SyncPath => Some(&mut self.model.sync_draft.path),
            InputTarget::SyncPassphrase => Some(&mut self.model.sync_draft.passphrase),
        }
    }

    fn next_tab_target(&self) -> Option<InputTarget> {
        let ring: Vec<InputTarget> = match self.active_input.as_ref()? {
            InputTarget::HostLabel
            | InputTarget::HostHostname
            | InputTarget::HostPort
            | InputTarget::HostUsername
            | InputTarget::HostTags => vec![
                InputTarget::HostLabel,
                InputTarget::HostHostname,
                InputTarget::HostPort,
                InputTarget::HostUsername,
                InputTarget::HostTags,
            ],
            InputTarget::GroupName | InputTarget::GroupDefaultUser | InputTarget::GroupDefaultPort => vec![
                InputTarget::GroupName,
                InputTarget::GroupDefaultUser,
                InputTarget::GroupDefaultPort,
            ],
            InputTarget::TunnelLabel
            | InputTarget::TunnelBindHost
            | InputTarget::TunnelBindPort
            | InputTarget::TunnelTargetHost
            | InputTarget::TunnelTargetPort => vec![
                InputTarget::TunnelLabel,
                InputTarget::TunnelBindHost,
                InputTarget::TunnelBindPort,
                InputTarget::TunnelTargetHost,
                InputTarget::TunnelTargetPort,
            ],
            InputTarget::SnippetFolder | InputTarget::SnippetLabel | InputTarget::SnippetBody => {
                vec![
                    InputTarget::SnippetFolder,
                    InputTarget::SnippetLabel,
                    InputTarget::SnippetBody,
                ]
            }
            InputTarget::IdentLabel
            | InputTarget::IdentUsername
            | InputTarget::IdentKeyPath
            | InputTarget::IdentSecret => vec![
                InputTarget::IdentLabel,
                InputTarget::IdentUsername,
                InputTarget::IdentKeyPath,
                InputTarget::IdentSecret,
            ],
            InputTarget::KeygenLabel | InputTarget::KeygenComment | InputTarget::KeygenPassphrase => vec![
                InputTarget::KeygenLabel,
                InputTarget::KeygenComment,
                InputTarget::KeygenPassphrase,
            ],
            InputTarget::SyncPath | InputTarget::SyncPassphrase => {
                vec![InputTarget::SyncPath, InputTarget::SyncPassphrase]
            }
            _ => return None,
        };
        let cur = self.active_input.as_ref()?;
        let pos = ring.iter().position(|t| t == cur)?;
        Some(ring[(pos + 1) % ring.len()].clone())
    }

    pub(crate) fn on_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_input.is_none() {
            return;
        }
        let k = &ev.keystroke;
        let mods = &k.modifiers;
        let primary =
            zenterm_view_api::platform::is_primary_edit_modifier(mods.control, mods.alt, mods.platform);
        let is_port = matches!(
            self.active_input,
            Some(
                InputTarget::HostPort
                    | InputTarget::GroupDefaultPort
                    | InputTarget::TunnelBindPort
                    | InputTarget::TunnelTargetPort
            )
        );
        let is_secret = matches!(
            self.active_input,
            Some(InputTarget::IdentSecret | InputTarget::KeygenPassphrase | InputTarget::SyncPassphrase)
        );
        match k.key.as_str() {
            "escape" => {
                self.active_input = None;
                cx.stop_propagation();
                cx.notify();
            }
            "tab" => {
                if let Some(next) = self.next_tab_target() {
                    self.active_input = Some(next);
                    cx.stop_propagation();
                    cx.notify();
                }
            }
            "backspace" => {
                if let Some(buf) = self.active_field_mut() {
                    if primary {
                        buf.clear();
                    } else {
                        buf.pop();
                    }
                    self.sync_host_port_from_text();
                    cx.stop_propagation();
                    cx.notify();
                }
            }
            "enter" | "return" => {
                if self.active_input == Some(InputTarget::SnippetBody) {
                    if let Some(buf) = self.active_field_mut() {
                        buf.push('\n');
                        cx.stop_propagation();
                        cx.notify();
                    }
                } else if self.submit_active_form(window, cx) {
                    cx.stop_propagation();
                    cx.notify();
                }
            }
            key if zenterm_view_api::platform::is_input_paste(
                key,
                mods.control,
                mods.alt,
                mods.shift,
                mods.platform,
            ) =>
            {
                if let Some(item) = cx.read_from_clipboard()
                    && let Some(text) = item.text()
                    && let Some(buf) = self.active_field_mut()
                {
                    let clean: String = text
                        .chars()
                        .filter(|c| !c.is_control() && (!is_port || c.is_ascii_digit()))
                        .collect();
                    buf.push_str(&clean);
                    self.sync_host_port_from_text();
                    cx.stop_propagation();
                    cx.notify();
                }
            }
            key if primary && key.eq_ignore_ascii_case("c") => {
                if !is_secret
                    && let Some(buf) = self.active_field_mut()
                    && !buf.is_empty()
                {
                    cx.write_to_clipboard(ClipboardItem::new_string(buf.clone()));
                }
                cx.stop_propagation();
            }
            key if primary && key.eq_ignore_ascii_case("a") => {
                cx.stop_propagation();
            }
            _ => {
                if zenterm_view_api::platform::is_text_input_char_modifier(
                    mods.control,
                    mods.alt,
                    mods.platform,
                ) && let Some(ch) = &k.key_char
                {
                    let clean: String = ch
                        .chars()
                        .filter(|c| !c.is_control() && (!is_port || c.is_ascii_digit()))
                        .collect();
                    if !clean.is_empty()
                        && let Some(buf) = self.active_field_mut()
                    {
                        buf.push_str(&clean);
                        self.sync_host_port_from_text();
                        cx.stop_propagation();
                        cx.notify();
                    }
                }
            }
        }
    }

    fn section_pill(
        &self,
        id: &'static str,
        label: &'static str,
        section: HostsSection,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active = self.model.section == section;
        div()
            .id(id)
            .px(px(10.0))
            .py(px(4.0))
            .rounded(px(6.0))
            .cursor_pointer()
            .text_size(px(12.0))
            .font_weight(if active {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            })
            .bg(if active { p.selected } else { p.header })
            .text_color(if active { p.text } else { p.secondary })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.model.section = section;
                this.active_input = None;
                this.model.refresh();
                cx.notify();
            }))
            .child(label)
            .into_any_element()
    }

    fn action_btn(
        id: impl Into<gpui::ElementId>,
        label: impl Into<SharedString>,
        p: &Palette,
        primary: bool,
    ) -> gpui::Stateful<Div> {
        div()
            .id(id)
            .px(px(8.0))
            .py(px(3.0))
            .rounded(px(4.0))
            .cursor_pointer()
            .text_size(px(11.0))
            .font_weight(FontWeight::MEDIUM)
            .bg(if primary { p.accent } else { p.selected })
            .text_color(if primary { gpui::white() } else { p.text })
            .child(label.into())
    }

    #[allow(clippy::too_many_arguments)]
    fn render_field(
        &self,
        id: impl Into<gpui::ElementId>,
        label: &str,
        value: &str,
        placeholder: &str,
        masked: bool,
        target: InputTarget,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let active = self.active_input.as_ref() == Some(&target);
        let display = if value.is_empty() {
            placeholder.to_string()
        } else if masked {
            "•".repeat(value.chars().count())
        } else {
            value.to_string()
        };
        div()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .when(!label.is_empty(), |d| {
                d.child(
                    div()
                        .text_size(px(10.0))
                        .text_color(p.muted)
                        .child(SharedString::from(label.to_owned())),
                )
            })
            .child(
                div()
                    .id(id)
                    .px(px(8.0))
                    .py(px(5.0))
                    .min_h(px(26.0))
                    .rounded(px(4.0))
                    .bg(p.canvas)
                    .border_1()
                    .border_color(if active { p.accent } else { p.hairline })
                    .cursor_text()
                    .flex()
                    .items_center()
                    .justify_between()
                    .font_family(p.mono_font.clone())
                    .text_size(px(11.0))
                    .text_color(if value.is_empty() { p.muted } else { p.text })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            window.focus(&this.focus);
                            this.active_input = Some(target.clone());
                            cx.notify();
                        }),
                    )
                    .child(SharedString::from(display))
                    .when(active, |d| d.child(div().w(px(1.5)).h(px(13.0)).bg(p.accent))),
            )
    }

    fn render_toggle(
        &self,
        id: impl Into<gpui::ElementId>,
        label: &str,
        checked: bool,
        p: &Palette,
    ) -> gpui::Stateful<Div> {
        div()
            .id(id)
            .px(px(7.0))
            .py(px(3.0))
            .rounded(px(4.0))
            .border_1()
            .border_color(if checked { p.accent } else { p.hairline })
            .bg(if checked { p.selected } else { p.canvas })
            .cursor_pointer()
            .text_size(px(11.0))
            .text_color(if checked { p.text } else { p.secondary })
            .child(SharedString::from(format!(
                "{} {label}",
                if checked { "[x]" } else { "[ ]" }
            )))
    }

    fn render_host_editor(&self, draft: &HostDraft, p: &Palette, cx: &mut Context<Self>) -> Div {
        let is_edit = draft.editing_id.is_some();
        let groups: Vec<_> = self.model.snapshot.active_groups().cloned().collect();
        let idents: Vec<_> = self.model.snapshot.active_identities().cloned().collect();
        let jump_candidates: Vec<_> = self
            .model
            .snapshot
            .active_hosts()
            .filter(|h| h.protocol == HostProtocol::Ssh && Some(h.id) != draft.editing_id)
            .cloned()
            .collect();

        let cur_group_name = draft
            .group_id
            .and_then(|gid| groups.iter().find(|g| g.id == gid))
            .map(|g| g.name.clone())
            .unwrap_or_else(|| "None".into());
        let cur_ident_name = draft
            .identity_id
            .and_then(|iid| idents.iter().find(|i| i.id == iid))
            .map(|i| i.label.clone())
            .unwrap_or_else(|| "Agent / Auto".into());
        let cur_jump_name = draft
            .jump_host_id
            .and_then(|jid| jump_candidates.iter().find(|h| h.id == jid))
            .map(|h| h.label.clone())
            .unwrap_or_else(|| "Direct (No Jump)".into());

        let mut box_el = div()
            .p(px(12.0))
            .rounded(px(6.0))
            .bg(p.card)
            .border_1()
            .border_color(p.accent)
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(if is_edit { "Edit Host" } else { "New Host" }),
                    )
                    .child(
                        div().flex().gap(px(4.0)).children(
                            [
                                (HostProtocol::Ssh, "SSH"),
                                (HostProtocol::Serial, "Serial"),
                                (HostProtocol::Telnet, "Telnet"),
                                (HostProtocol::Mosh, "Mosh"),
                            ]
                            .into_iter()
                            .map(|(proto, tag)| {
                                let active = draft.protocol == proto;
                                div()
                                    .id(SharedString::from(format!("host-proto-{tag}")))
                                    .px(px(8.0))
                                    .py(px(3.0))
                                    .rounded(px(4.0))
                                    .cursor_pointer()
                                    .text_size(px(11.0))
                                    .bg(if active && proto == HostProtocol::Telnet {
                                        p.error
                                    } else if active {
                                        p.accent
                                    } else {
                                        p.selected
                                    })
                                    .text_color(if active { gpui::white() } else { p.text })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(d) = &mut this.model.host_draft {
                                            d.protocol = proto;
                                            let def = proto.default_port();
                                            d.port = def;
                                            this.host_port_text = def.to_string();
                                        }
                                        cx.notify();
                                    }))
                                    .child(tag)
                            }),
                        ),
                    ),
            );

        if draft.protocol == HostProtocol::Telnet {
            box_el = box_el.child(
                div()
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(4.0))
                    .bg(p.error)
                    .text_color(gpui::white())
                    .text_size(px(11.0))
                    .child("WARNING: Telnet transmits credentials and session traffic in cleartext."),
            );
        }

        if draft.protocol == HostProtocol::Serial && !self.model.serial_ports.is_empty() {
            let mut ports_row = div().flex().flex_wrap().items_center().gap(px(4.0)).child(
                div()
                    .text_size(px(10.0))
                    .text_color(p.muted)
                    .child("Detected Ports:"),
            );
            for (idx, port_name) in self.model.serial_ports.iter().enumerate() {
                let pname = port_name.clone();
                ports_row = ports_row.child(
                    Self::action_btn(
                        SharedString::from(format!("serial-port-pick-{idx}")),
                        pname.clone(),
                        p,
                        draft.hostname == pname,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(d) = &mut this.model.host_draft {
                            d.hostname = pname.clone();
                            if d.label.is_empty() {
                                d.label = pname.clone();
                            }
                        }
                        cx.notify();
                    })),
                );
            }
            box_el = box_el.child(ports_row);
        }

        box_el = box_el
            .child(
                div()
                    .flex()
                    .gap(px(8.0))
                    .child(div().flex_1().child(self.render_field(
                        "host-ed-label",
                        "Label",
                        &draft.label,
                        "prod-api-01",
                        false,
                        InputTarget::HostLabel,
                        p,
                        cx,
                    )))
                    .child(div().flex_1().child(self.render_field(
                        "host-ed-hostname",
                        if draft.protocol == HostProtocol::Serial {
                            "Serial Device Path"
                        } else {
                            "Hostname / IP"
                        },
                        &draft.hostname,
                        if draft.protocol == HostProtocol::Serial {
                            if cfg!(target_os = "macos") {
                                "/dev/cu.usbserial"
                            } else if cfg!(windows) {
                                "COM3"
                            } else {
                                "/dev/ttyUSB0"
                            }
                        } else {
                            "10.0.1.10"
                        },
                        false,
                        InputTarget::HostHostname,
                        p,
                        cx,
                    ))),
            )
            .child(
                div()
                    .flex()
                    .gap(px(8.0))
                    .child(div().flex_1().child(self.render_field(
                        "host-ed-user",
                        "Username",
                        &draft.username,
                        "deploy (or inherit group)",
                        false,
                        InputTarget::HostUsername,
                        p,
                        cx,
                    )))
                    .child(div().w(px(90.0)).child(self.render_field(
                        "host-ed-port",
                        "Port",
                        &self.host_port_text,
                        "22",
                        false,
                        InputTarget::HostPort,
                        p,
                        cx,
                    )))
                    .child(div().flex_1().child(self.render_field(
                        "host-ed-tags",
                        "Tags (comma-separated)",
                        &draft.tags_csv,
                        "prod, eu",
                        false,
                        InputTarget::HostTags,
                        p,
                        cx,
                    ))),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(6.0))
                    .child(
                        Self::action_btn(
                            "host-ed-group-cycle",
                            format!("Group: {cur_group_name}"),
                            p,
                            false,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let gids: Vec<_> = this.model.snapshot.active_groups().map(|g| g.id).collect();
                            if let Some(d) = &mut this.model.host_draft {
                                d.group_id = match d.group_id {
                                    None => gids.first().copied(),
                                    Some(cur) => gids
                                        .iter()
                                        .position(|id| *id == cur)
                                        .and_then(|pos| gids.get(pos + 1).copied()),
                                };
                            }
                            cx.notify();
                        })),
                    )
                    .child(
                        Self::action_btn(
                            "host-ed-ident-cycle",
                            format!("Identity: {cur_ident_name}"),
                            p,
                            false,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let iids: Vec<_> =
                                this.model.snapshot.active_identities().map(|i| i.id).collect();
                            if let Some(d) = &mut this.model.host_draft {
                                d.identity_id = match d.identity_id {
                                    None => iids.first().copied(),
                                    Some(cur) => iids
                                        .iter()
                                        .position(|id| *id == cur)
                                        .and_then(|pos| iids.get(pos + 1).copied()),
                                };
                            }
                            cx.notify();
                        })),
                    )
                    .when(draft.protocol == HostProtocol::Ssh, |d| {
                        d.child(
                            Self::action_btn(
                                "host-ed-jump-cycle",
                                format!("Jump Host: {cur_jump_name}"),
                                p,
                                false,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let edit_id = this.model.host_draft.as_ref().and_then(|x| x.editing_id);
                                let hids: Vec<_> = this
                                    .model
                                    .snapshot
                                    .active_hosts()
                                    .filter(|h| h.protocol == HostProtocol::Ssh && Some(h.id) != edit_id)
                                    .map(|h| h.id)
                                    .collect();
                                if let Some(d) = &mut this.model.host_draft {
                                    d.jump_host_id = match d.jump_host_id {
                                        None => hids.first().copied(),
                                        Some(cur) => hids
                                            .iter()
                                            .position(|id| *id == cur)
                                            .and_then(|pos| hids.get(pos + 1).copied()),
                                    };
                                }
                                cx.notify();
                            })),
                        )
                    })
                    .when(draft.protocol == HostProtocol::Serial, |d| {
                        d.child(
                            Self::action_btn(
                                "host-ed-baud-cycle",
                                format!("Baud: {}", draft.serial_baud),
                                p,
                                false,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                const BAUDS: &[u32] = &[9600, 19200, 38400, 57600, 115200, 921600];
                                if let Some(d) = &mut this.model.host_draft {
                                    let idx = BAUDS
                                        .iter()
                                        .position(|b| *b == d.serial_baud)
                                        .map_or(0, |i| (i + 1) % BAUDS.len());
                                    d.serial_baud = BAUDS[idx];
                                }
                                cx.notify();
                            })),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(6.0))
                    .child(
                        self.render_toggle("host-tog-fav", "★ Favorite", draft.favorite, p)
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(d) = &mut this.model.host_draft {
                                    d.favorite = !d.favorite;
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        self.render_toggle("host-tog-reconn", "Auto-Reconnect", draft.auto_reconnect, p)
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(d) = &mut this.model.host_draft {
                                    d.auto_reconnect = !d.auto_reconnect;
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        self.render_toggle(
                            "host-tog-log",
                            "Session Logging (0600)",
                            draft.session_logging,
                            p,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(d) = &mut this.model.host_draft {
                                d.session_logging = !d.session_logging;
                            }
                            cx.notify();
                        })),
                    )
                    .when(draft.protocol == HostProtocol::Ssh, |d| {
                        d.child(
                            self.render_toggle("host-tog-sysssh", "System ssh(1)", draft.use_system_ssh, p)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(d) = &mut this.model.host_draft {
                                        d.use_system_ssh = !d.use_system_ssh;
                                    }
                                    cx.notify();
                                })),
                        )
                        .child(
                            self.render_toggle(
                                "host-tog-agentfwd",
                                "Agent Forwarding",
                                draft.agent_forwarding,
                                p,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(d) = &mut this.model.host_draft {
                                    d.agent_forwarding = !d.agent_forwarding;
                                }
                                cx.notify();
                            })),
                        )
                    })
                    .when(draft.protocol == HostProtocol::Serial, |d| {
                        d.child(
                            self.render_toggle("host-tog-echo", "Local Echo", draft.serial_local_echo, p)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(d) = &mut this.model.host_draft {
                                        d.serial_local_echo = !d.serial_local_echo;
                                    }
                                    cx.notify();
                                })),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(div().flex().gap(px(6.0)).when_some(draft.editing_id, |d, eid| {
                        d.child(
                            Self::action_btn("host-ed-delete", "Delete Host", p, false)
                                .bg(p.error)
                                .text_color(gpui::white())
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let _ = this.model.delete_host(eid);
                                    this.model.host_draft = None;
                                    this.active_input = None;
                                    cx.notify();
                                })),
                        )
                    }))
                    .child(
                        div()
                            .flex()
                            .gap(px(6.0))
                            .child(Self::action_btn("host-ed-cancel", "Cancel", p, false).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.model.host_draft = None;
                                    this.active_input = None;
                                    cx.notify();
                                }),
                            ))
                            .child(Self::action_btn("host-ed-save", "Save Host", p, true).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.submit_host_draft();
                                    cx.notify();
                                }),
                            )),
                    ),
            );

        box_el
    }

    fn render_hosts_section(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let groups: Vec<_> = self.model.snapshot.active_groups().cloned().collect();
        let tags = self.model.all_tags();
        let hosts = self.model.filtered_hosts();

        let mut sidebar = div()
            .id("hosts-sidebar-scroll")
            .w(px(195.0))
            .flex_shrink_0()
            .h_full()
            .overflow_y_scroll()
            .border_r_1()
            .border_color(p.hairline)
            .p(px(8.0))
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                div()
                    .id("grp-all")
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(4.0))
                    .cursor_pointer()
                    .bg(
                        if self.model.selected_group.is_none()
                            && !self.model.favorites_only
                            && self.model.selected_tag.is_none()
                        {
                            p.selected
                        } else {
                            p.canvas
                        },
                    )
                    .text_size(px(12.0))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.model.selected_group = None;
                        this.model.favorites_only = false;
                        this.model.selected_tag = None;
                        cx.notify();
                    }))
                    .child("All Hosts"),
            )
            .child(
                div()
                    .id("grp-fav")
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(4.0))
                    .cursor_pointer()
                    .bg(if self.model.favorites_only {
                        p.selected
                    } else {
                        p.canvas
                    })
                    .text_size(px(12.0))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.model.favorites_only = !this.model.favorites_only;
                        cx.notify();
                    }))
                    .child("★ Favorites"),
            )
            .child(
                div()
                    .mt(px(6.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(10.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.muted)
                            .child("GROUPS"),
                    )
                    .child(
                        Self::action_btn("btn-new-group", "+ Group", p, false).on_click(cx.listener(
                            |this, _, window, cx| {
                                window.focus(&this.focus);
                                this.model.group_draft = Some(GroupDraft::default());
                                this.active_input = Some(InputTarget::GroupName);
                                cx.notify();
                            },
                        )),
                    ),
            );

        if let Some(gd) = &self.model.group_draft {
            sidebar =
                sidebar.child(
                    div()
                        .p(px(6.0))
                        .rounded(px(4.0))
                        .bg(p.card)
                        .border_1()
                        .border_color(p.accent)
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(self.render_field(
                            "grp-ed-name",
                            "Name",
                            &gd.name,
                            "Production",
                            false,
                            InputTarget::GroupName,
                            p,
                            cx,
                        ))
                        .child(self.render_field(
                            "grp-ed-user",
                            "Default User",
                            &gd.default_user,
                            "deploy",
                            false,
                            InputTarget::GroupDefaultUser,
                            p,
                            cx,
                        ))
                        .child(self.render_field(
                            "grp-ed-port",
                            "Default Port",
                            &gd.default_port,
                            "22",
                            false,
                            InputTarget::GroupDefaultPort,
                            p,
                            cx,
                        ))
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap(px(4.0))
                                .child(Self::action_btn("grp-ed-cancel", "×", p, false).on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.model.group_draft = None;
                                        this.active_input = None;
                                        cx.notify();
                                    }),
                                ))
                                .child(Self::action_btn("grp-ed-save", "Save", p, true).on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.submit_group_draft();
                                        cx.notify();
                                    }),
                                )),
                        ),
                );
        }

        for g in &groups {
            let gid = g.id;
            let active = self.model.selected_group == Some(gid);
            sidebar = sidebar.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(4.0))
                    .px(px(6.0))
                    .py(px(4.0))
                    .rounded(px(4.0))
                    .bg(if active { p.selected } else { p.canvas })
                    .child(
                        div()
                            .id(SharedString::from(format!("grp-sel-{gid}")))
                            .flex_1()
                            .truncate()
                            .cursor_pointer()
                            .text_size(px(12.0))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.model.selected_group = if this.model.selected_group == Some(gid) {
                                    None
                                } else {
                                    Some(gid)
                                };
                                cx.notify();
                            }))
                            .child(SharedString::from(g.name.clone())),
                    )
                    .child(
                        Self::action_btn(SharedString::from(format!("grp-grid-{gid}")), "⊞", p, false)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if let Some((rows, cols, specs, title)) =
                                    this.model.build_group_bento_grid(gid)
                                {
                                    let _ = this.host.request(
                                        HostRequest::OpenGrid {
                                            rows,
                                            cols,
                                            specs,
                                            new_tab: true,
                                            tab_title: Some(title),
                                        },
                                        window,
                                        cx,
                                    );
                                }
                            })),
                    )
                    .child(
                        Self::action_btn(SharedString::from(format!("grp-del-{gid}")), "×", p, false)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let _ = this.model.delete_group(gid);
                                cx.notify();
                            })),
                    ),
            );
        }

        if !tags.is_empty() {
            sidebar = sidebar.child(
                div()
                    .mt(px(6.0))
                    .text_size(px(10.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.muted)
                    .child("TAGS"),
            );
            let mut tag_wrap = div().flex().flex_wrap().gap(px(4.0));
            for (idx, tag) in tags.into_iter().enumerate() {
                let active = self.model.selected_tag.as_deref() == Some(tag.as_str());
                let t_click = tag.clone();
                tag_wrap = tag_wrap.child(
                    Self::action_btn(
                        SharedString::from(format!("tag-filt-{idx}")),
                        format!("#{tag}"),
                        p,
                        active,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.model.selected_tag =
                            if this.model.selected_tag.as_deref() == Some(t_click.as_str()) {
                                None
                            } else {
                                Some(t_click.clone())
                            };
                        cx.notify();
                    })),
                );
            }
            sidebar = sidebar.child(tag_wrap);
        }

        let mut cards = div()
            .id("hosts-list-scroll")
            .flex_1()
            .h_full()
            .overflow_y_scroll()
            .p(px(12.0))
            .flex()
            .flex_col()
            .gap(px(8.0));

        cards = cards.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(SharedString::from(format!("Vault Hosts ({})", hosts.len()))),
                )
                .child(div().w(px(220.0)).child(self.render_field(
                    "hosts-search-input",
                    "",
                    &self.model.search,
                    "Search label, host, user, tag…",
                    false,
                    InputTarget::Search,
                    p,
                    cx,
                )))
                .child(
                    Self::action_btn("btn-new-host", "+ New Host", p, true).on_click(cx.listener(
                        |this, _, window, cx| {
                            window.focus(&this.focus);
                            let d = HostDraft {
                                group_id: this.model.selected_group,
                                ..HostDraft::default()
                            };
                            this.host_port_text = d.port.to_string();
                            this.model.host_draft = Some(d);
                            this.active_input = Some(InputTarget::HostLabel);
                            cx.notify();
                        },
                    )),
                ),
        );

        if let Some(draft) = &self.model.host_draft {
            cards = cards.child(self.render_host_editor(draft, p, cx));
        }

        if hosts.is_empty() {
            cards = cards.child(Self::empty_card(
                "hosts-empty",
                "No saved Vault hosts matching filter — click + New Host to add one.",
                p,
            ));
        }

        for eff in hosts {
            let hid = eff.host.id;
            let hid_str = hid.to_string();
            let raw_host = eff.host.clone();
            let proto = eff.protocol.as_str().to_uppercase();
            let endpoint = format!(
                "{}@{}:{}",
                eff.username.as_deref().unwrap_or("root"),
                eff.hostname,
                eff.port
            );
            let is_cleartext = eff.protocol == HostProtocol::Telnet;
            let group_badge = eff.group_lineage.last().map(|(_, name)| format!("in {name}"));
            cards = cards.child(
                div()
                    .p(px(10.0))
                    .rounded(px(6.0))
                    .bg(p.card)
                    .border_1()
                    .border_color(if is_cleartext { p.error } else { p.hairline })
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("host-star-{hid}")))
                                            .cursor_pointer()
                                            .text_color(if eff.host.favorite { p.warning } else { p.muted })
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                let _ = this.model.toggle_host_favorite(hid);
                                                cx.notify();
                                            }))
                                            .child(if eff.host.favorite { "★" } else { "☆" }),
                                    )
                                    .child(
                                        div()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_size(px(13.0))
                                            .child(SharedString::from(eff.host.label.clone())),
                                    )
                                    .child(
                                        div()
                                            .px(px(5.0))
                                            .py(px(1.0))
                                            .rounded(px(3.0))
                                            .bg(if is_cleartext { p.error } else { p.selected })
                                            .text_size(px(10.0))
                                            .text_color(if is_cleartext {
                                                gpui::white()
                                            } else {
                                                p.secondary
                                            })
                                            .child(SharedString::from(proto)),
                                    )
                                    .when_some(group_badge, |d, gb| {
                                        d.child(
                                            div()
                                                .text_size(px(10.0))
                                                .text_color(p.muted)
                                                .child(SharedString::from(gb)),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .font_family(p.mono_font.clone())
                                    .text_color(p.secondary)
                                    .child(SharedString::from(endpoint)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                Self::action_btn(
                                    SharedString::from(format!("host-edit-{hid}")),
                                    "Edit",
                                    p,
                                    false,
                                )
                                .on_click(cx.listener(
                                    move |this, _, window, cx| {
                                        window.focus(&this.focus);
                                        let d = HostDraft::from_host(&raw_host);
                                        this.host_port_text = d.port.to_string();
                                        this.model.host_draft = Some(d);
                                        this.active_input = Some(InputTarget::HostLabel);
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                Self::action_btn(
                                    SharedString::from(format!("host-del-{hid}")),
                                    "Del",
                                    p,
                                    false,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        let _ = this.model.delete_host(hid);
                                        cx.notify();
                                    },
                                )),
                            )
                            .when(eff.protocol == HostProtocol::Ssh, |d| {
                                d.child(
                                    Self::action_btn(
                                        SharedString::from(format!("host-sftp-{hid}")),
                                        "SFTP",
                                        p,
                                        false,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, window, cx| {
                                            if let Some((left, right)) =
                                                this.model.build_dual_sftp_targets(hid)
                                            {
                                                let _ = this.host.request(
                                                    HostRequest::OpenDualSftp { left, right },
                                                    window,
                                                    cx,
                                                );
                                            }
                                        },
                                    )),
                                )
                            })
                            .child(
                                Self::action_btn(
                                    SharedString::from(format!("host-split-{hid}")),
                                    "Split",
                                    p,
                                    false,
                                )
                                .on_click({
                                    let hid_split = hid_str.clone();
                                    cx.listener(move |this, _, window, cx| {
                                        let _ = this.host.request(
                                            HostRequest::ConnectHost {
                                                host_id: hid_split.clone(),
                                                placement: Placement::SplitRight,
                                            },
                                            window,
                                            cx,
                                        );
                                    })
                                }),
                            )
                            .child(
                                Self::action_btn(
                                    SharedString::from(format!("host-conn-{hid}")),
                                    "Connect",
                                    p,
                                    true,
                                )
                                .on_click(cx.listener(
                                    move |this, _, window, cx| {
                                        let _ = this.host.request(
                                            HostRequest::ConnectHost {
                                                host_id: hid_str.clone(),
                                                placement: Placement::NewTab,
                                            },
                                            window,
                                            cx,
                                        );
                                    },
                                )),
                            ),
                    ),
            );
        }

        // Live read-only ~/.ssh/config discovered section (`DEC-12`, all entries scrollable `R5`,
        // alias-preserving `Y2`).
        if !self.model.discovered.is_empty() {
            cards = cards.child(
                div()
                    .mt(px(8.0))
                    .text_size(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.secondary)
                    .child(SharedString::from(format!(
                        "~/.ssh/config (Live Read-Only · {})",
                        self.model.discovered.len()
                    ))),
            );
            for (idx, d) in self.model.discovered.iter().enumerate() {
                let summary = format!("ssh://{}@{}:{}", d.user, d.hostname, d.port);
                let connect_uri = if !d.alias.is_empty()
                    && !d.alias.contains(char::is_whitespace)
                    && !d.alias.contains('*')
                    && !d.alias.contains('?')
                {
                    format!("ssh://{}", d.alias)
                } else {
                    summary.clone()
                };
                cards = cards.child(
                    div()
                        .p(px(8.0))
                        .rounded(px(6.0))
                        .bg(p.card)
                        .border_1()
                        .border_color(p.hairline)
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(12.0))
                                .child(SharedString::from(format!("{} · {}", d.alias, summary))),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(6.0))
                                .child(
                                    Self::action_btn(
                                        SharedString::from(format!("sshcfg-imp-{idx}")),
                                        "Import",
                                        p,
                                        false,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            let _ = this.model.import_discovered_host(idx);
                                            cx.notify();
                                        },
                                    )),
                                )
                                .child(
                                    Self::action_btn(
                                        SharedString::from(format!("sshcfg-conn-{idx}")),
                                        "Connect",
                                        p,
                                        true,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, window, cx| {
                                            let _ = this.host.request(
                                                HostRequest::QuickConnect {
                                                    uri: connect_uri.clone(),
                                                    placement: Placement::NewTab,
                                                },
                                                window,
                                                cx,
                                            );
                                        },
                                    )),
                                ),
                        ),
                );
            }
        }

        div()
            .flex()
            .flex_row()
            .flex_1()
            .min_h_0()
            .child(sidebar)
            .child(cards)
            .into_any_element()
    }

    fn render_tunnels_section(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let rules: Vec<_> = self.model.snapshot.active_port_forwards().cloned().collect();
        let ssh_hosts: Vec<_> = self
            .model
            .snapshot
            .active_hosts()
            .filter(|h| h.protocol == HostProtocol::Ssh)
            .cloned()
            .collect();
        let mut body = div()
            .id("tunnels-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(12.0))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_size(px(13.0)).font_weight(FontWeight::SEMIBOLD).child(
                        SharedString::from(format!("Port Forwarding Rules ({})", rules.len())),
                    ))
                    .child(
                        Self::action_btn("btn-new-tunnel", "+ New Tunnel", p, true).on_click(cx.listener(
                            |this, _, window, cx| {
                                window.focus(&this.focus);
                                let td = TunnelDraft {
                                    host_id: this
                                        .model
                                        .snapshot
                                        .active_hosts()
                                        .find(|h| h.protocol == HostProtocol::Ssh)
                                        .map(|h| h.id),
                                    ..TunnelDraft::default()
                                };
                                this.model.tunnel_draft = Some(td);
                                this.active_input = Some(InputTarget::TunnelLabel);
                                cx.notify();
                            },
                        )),
                    ),
            );

        if let Some(td) = &self.model.tunnel_draft {
            let host_label = td
                .host_id
                .and_then(|id| ssh_hosts.iter().find(|h| h.id == id))
                .map(|h| h.label.clone())
                .unwrap_or_else(|| "Select SSH Host".into());
            body = body.child(
                div()
                    .p(px(10.0))
                    .rounded(px(6.0))
                    .bg(p.card)
                    .border_1()
                    .border_color(p.accent)
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                Self::action_btn("tun-host-cycle", format!("Host: {host_label}"), p, false)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let ids: Vec<_> = this
                                            .model
                                            .snapshot
                                            .active_hosts()
                                            .filter(|h| h.protocol == HostProtocol::Ssh)
                                            .map(|h| h.id)
                                            .collect();
                                        if let Some(d) = &mut this.model.tunnel_draft
                                            && !ids.is_empty()
                                        {
                                            let next = match d.host_id {
                                                None => 0,
                                                Some(c) => ids
                                                    .iter()
                                                    .position(|x| *x == c)
                                                    .map_or(0, |i| (i + 1) % ids.len()),
                                            };
                                            d.host_id = Some(ids[next]);
                                        }
                                        cx.notify();
                                    })),
                            )
                            .children(
                                [
                                    (PortForwardKind::Local, "-L Local"),
                                    (PortForwardKind::Remote, "-R Remote"),
                                    (PortForwardKind::Dynamic, "-D SOCKS5"),
                                ]
                                .into_iter()
                                .map(|(k, tag)| {
                                    Self::action_btn(
                                        SharedString::from(format!("tun-kind-{}", k.as_str())),
                                        tag,
                                        p,
                                        td.kind == k,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            if let Some(d) = &mut this.model.tunnel_draft {
                                                d.kind = k;
                                            }
                                            cx.notify();
                                        },
                                    ))
                                }),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(6.0))
                            .child(div().flex_1().child(self.render_field(
                                "tun-ed-label",
                                "Label",
                                &td.label,
                                "DB Tunnel",
                                false,
                                InputTarget::TunnelLabel,
                                p,
                                cx,
                            )))
                            .child(div().flex_1().child(self.render_field(
                                "tun-ed-bhost",
                                "Bind Host",
                                &td.bind_host,
                                "127.0.0.1",
                                false,
                                InputTarget::TunnelBindHost,
                                p,
                                cx,
                            )))
                            .child(div().w(px(80.0)).child(self.render_field(
                                "tun-ed-bport",
                                "Bind Port",
                                &td.bind_port,
                                "5432",
                                false,
                                InputTarget::TunnelBindPort,
                                p,
                                cx,
                            )))
                            .when(td.kind != PortForwardKind::Dynamic, |d| {
                                d.child(div().flex_1().child(self.render_field(
                                    "tun-ed-thost",
                                    "Target Host",
                                    &td.target_host,
                                    "127.0.0.1",
                                    false,
                                    InputTarget::TunnelTargetHost,
                                    p,
                                    cx,
                                )))
                                .child(div().w(px(80.0)).child(
                                    self.render_field(
                                        "tun-ed-tport",
                                        "Target Port",
                                        &td.target_port,
                                        "5432",
                                        false,
                                        InputTarget::TunnelTargetPort,
                                        p,
                                        cx,
                                    ),
                                ))
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(6.0))
                            .child(Self::action_btn("tun-ed-cancel", "Cancel", p, false).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.model.tunnel_draft = None;
                                    this.active_input = None;
                                    cx.notify();
                                }),
                            ))
                            .child(Self::action_btn("tun-ed-save", "Save Tunnel", p, true).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.submit_tunnel_draft();
                                    cx.notify();
                                }),
                            )),
                    ),
            );
        }

        if rules.is_empty() {
            body = body.child(Self::empty_card(
                "tunnels-empty",
                "No tunnels configured — click + New Tunnel to create a -L / -R / -D forward.",
                p,
            ));
        }

        for rule in rules {
            let rid = rule.id;
            let pending = self.model.pending_tunnels.contains(&rid);
            let active = self
                .model
                .active_tunnels
                .iter()
                .find(|t| t.id == rid.to_string())
                .cloned();
            let detail = HostsModel::format_tunnel_rule(&rule);
            let metrics = active.as_ref().map(|a| {
                format!(
                    "ACTIVE · {} conns · TX {}B / RX {}B",
                    a.active_conns, a.bytes_tx, a.bytes_rx
                )
            });
            body = body.child(
                div()
                    .p(px(10.0))
                    .rounded(px(6.0))
                    .bg(p.card)
                    .border_1()
                    .border_color(if active.is_some() { p.success } else { p.hairline })
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(SharedString::from(rule.label.clone())),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .font_family(p.mono_font.clone())
                                    .text_color(p.secondary)
                                    .child(SharedString::from(detail)),
                            )
                            .when_some(metrics, |d, m| {
                                d.child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(p.success)
                                        .child(SharedString::from(m)),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(6.0))
                            .child(
                                Self::action_btn(
                                    SharedString::from(format!("tun-del-{rid}")),
                                    "Delete",
                                    p,
                                    false,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        let _ = this.model.delete_tunnel(rid);
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                Self::action_btn(
                                    SharedString::from(format!("tun-tog-{rid}")),
                                    if pending {
                                        "Working…"
                                    } else if active.is_some() {
                                        "Stop"
                                    } else {
                                        "Start"
                                    },
                                    p,
                                    !pending && active.is_none(),
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.trigger_tunnel_toggle(rid, cx);
                                    },
                                )),
                            ),
                    ),
            );
        }
        body.into_any_element()
    }

    fn render_snippets_section(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let snips: Vec<_> = self.model.snapshot.active_snippets().cloned().collect();
        let ssh_hosts: Vec<_> = self
            .model
            .snapshot
            .active_hosts()
            .filter(|h| h.protocol == HostProtocol::Ssh)
            .cloned()
            .collect();
        let vars = self.model.all_snippet_variables();
        let batch_count = self.model.batch_selected_hosts.len();

        let mut body = div()
            .id("snippets-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(12.0))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(SharedString::from(format!("Snippets Library ({})", snips.len()))),
                    )
                    .child(
                        Self::action_btn("btn-new-snip", "+ New Snippet", p, true).on_click(cx.listener(
                            |this, _, window, cx| {
                                window.focus(&this.focus);
                                this.model.snippet_draft = Some(SnippetDraft {
                                    folder: "ops".into(),
                                    ..SnippetDraft::default()
                                });
                                this.active_input = Some(InputTarget::SnippetLabel);
                                cx.notify();
                            },
                        )),
                    ),
            );

        if let Some(sd) = &self.model.snippet_draft {
            body = body.child(
                div()
                    .p(px(10.0))
                    .rounded(px(6.0))
                    .bg(p.card)
                    .border_1()
                    .border_color(p.accent)
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex()
                            .gap(px(6.0))
                            .child(div().w(px(140.0)).child(self.render_field(
                                "snip-ed-folder",
                                "Folder",
                                &sd.folder,
                                "ops",
                                false,
                                InputTarget::SnippetFolder,
                                p,
                                cx,
                            )))
                            .child(div().flex_1().child(self.render_field(
                                "snip-ed-label",
                                "Label",
                                &sd.label,
                                "Check Disk",
                                false,
                                InputTarget::SnippetLabel,
                                p,
                                cx,
                            ))),
                    )
                    .child(self.render_field(
                        "snip-ed-body",
                        "Command Template (supports {{var}})",
                        &sd.body,
                        "df -h {{path}}",
                        false,
                        InputTarget::SnippetBody,
                        p,
                        cx,
                    ))
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(6.0))
                            .child(Self::action_btn("snip-ed-cancel", "Cancel", p, false).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.model.snippet_draft = None;
                                    this.active_input = None;
                                    cx.notify();
                                }),
                            ))
                            .child(
                                Self::action_btn("snip-ed-save", "Save Snippet", p, true).on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.submit_snippet_draft();
                                        cx.notify();
                                    }),
                                ),
                            ),
                    ),
            );
        }

        // Multi-Host target selection bar (`R3`)
        if !ssh_hosts.is_empty() {
            let mut host_picker = div()
                .p(px(8.0))
                .rounded(px(6.0))
                .bg(p.card)
                .border_1()
                .border_color(p.hairline)
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.secondary)
                        .child(SharedString::from(format!("Multi-Host Targets ({batch_count}):"))),
                );
            for h in &ssh_hosts {
                let hid = h.id;
                let checked = self.model.batch_selected_hosts.contains(&hid);
                host_picker = host_picker.child(
                    self.render_toggle(
                        SharedString::from(format!("batch-host-{hid}")),
                        &h.label,
                        checked,
                        p,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.model.toggle_batch_host(hid);
                        cx.notify();
                    })),
                );
            }
            host_picker = host_picker
                .child(
                    Self::action_btn("batch-sel-all", "All", p, false).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.model.batch_selected_hosts = this
                                .model
                                .snapshot
                                .active_hosts()
                                .filter(|h| h.protocol == HostProtocol::Ssh)
                                .map(|h| h.id)
                                .collect();
                            cx.notify();
                        },
                    )),
                )
                .child(
                    Self::action_btn("batch-sel-none", "Clear", p, false).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.model.batch_selected_hosts.clear();
                            cx.notify();
                        },
                    )),
                );
            body = body.child(host_picker);
        }

        // Live `{{var}}` variable values editor (`R3`)
        if !vars.is_empty() {
            let mut var_row = div()
                .p(px(8.0))
                .rounded(px(6.0))
                .bg(p.card)
                .border_1()
                .border_color(p.hairline)
                .flex()
                .flex_wrap()
                .gap(px(8.0));
            for vname in vars {
                let val = self
                    .model
                    .snippet_var_values
                    .get(&vname)
                    .cloned()
                    .unwrap_or_default();
                let placeholder = vname.clone();
                let title = format!("{{{{{vname}}}}}");
                var_row = var_row.child(div().w(px(160.0)).child(self.render_field(
                    SharedString::from(format!("snip-var-{vname}")),
                    &title,
                    &val,
                    &placeholder,
                    false,
                    InputTarget::SnippetVar(vname),
                    p,
                    cx,
                )));
            }
            body = body.child(var_row);
        }

        if snips.is_empty() {
            body = body.child(Self::empty_card(
                "snippets-empty",
                "No snippets saved — click + New Snippet to store reusable commands and {{vars}}.",
                p,
            ));
        }

        for snip in snips {
            let sid = snip.id;
            let raw_snip = snip.clone();
            let rendered = snip.render(&self.model.snippet_var_values);
            let rendered_run = rendered.clone();
            body = body.child(
                div()
                    .p(px(10.0))
                    .rounded(px(6.0))
                    .bg(p.card)
                    .border_1()
                    .border_color(p.hairline)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(SharedString::from(format!("[{}] {}", snip.folder, snip.label))),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .font_family(p.mono_font.clone())
                                    .text_color(p.secondary)
                                    .child(SharedString::from(snip.body.clone())),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(6.0))
                            .child(
                                Self::action_btn(
                                    SharedString::from(format!("snip-edit-{sid}")),
                                    "Edit",
                                    p,
                                    false,
                                )
                                .on_click(cx.listener(
                                    move |this, _, window, cx| {
                                        window.focus(&this.focus);
                                        this.model.snippet_draft = Some(SnippetDraft {
                                            editing_id: Some(raw_snip.id),
                                            folder: raw_snip.folder.clone(),
                                            label: raw_snip.label.clone(),
                                            body: raw_snip.body.clone(),
                                        });
                                        this.active_input = Some(InputTarget::SnippetBody);
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                Self::action_btn(
                                    SharedString::from(format!("snip-del-{sid}")),
                                    "Del",
                                    p,
                                    false,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        let _ = this.model.delete_snippet(sid);
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                Self::action_btn(
                                    SharedString::from(format!("snip-ins-{sid}")),
                                    "Insert",
                                    p,
                                    false,
                                )
                                .on_click(cx.listener(
                                    move |this, _, window, cx| {
                                        if let Some(target) = this.host.hot_cwd(cx).block_id {
                                            let _ = this.host.request(
                                                HostRequest::SendToBlock {
                                                    block_id: target,
                                                    cmd: BlockCommand::FillSnippet {
                                                        text: rendered.clone(),
                                                        execute: false,
                                                    },
                                                },
                                                window,
                                                cx,
                                            );
                                        }
                                    },
                                )),
                            )
                            .child(
                                Self::action_btn(
                                    SharedString::from(format!("snip-run-{sid}")),
                                    "Run",
                                    p,
                                    true,
                                )
                                .on_click(cx.listener(
                                    move |this, _, window, cx| {
                                        if let Some(target) = this.host.hot_cwd(cx).block_id {
                                            let _ = this.host.request(
                                                HostRequest::SendToBlock {
                                                    block_id: target,
                                                    cmd: BlockCommand::FillSnippet {
                                                        text: rendered_run.clone(),
                                                        execute: true,
                                                    },
                                                },
                                                window,
                                                cx,
                                            );
                                        }
                                    },
                                )),
                            )
                            .child(
                                Self::action_btn(
                                    SharedString::from(format!("snip-batch-{sid}")),
                                    if self.model.batch_running {
                                        "Running…".to_owned()
                                    } else {
                                        format!("Multi-Host ({batch_count})")
                                    },
                                    p,
                                    false,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.trigger_snippet_batch(sid, cx);
                                    },
                                )),
                            ),
                    ),
            );
        }

        if !self.model.batch_report.is_empty() {
            let report_copy: String = self
                .model
                .batch_report
                .iter()
                .map(|r| {
                    format!(
                        "[{}] exit={:?} {}ms\n{}{}",
                        r.host_label, r.exit_code, r.duration_ms, r.stdout, r.stderr
                    )
                })
                .collect::<Vec<_>>()
                .join("\n---\n");
            body = body.child(
                div()
                    .mt(px(8.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Multi-Host Execution Report"),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(6.0))
                            .child(
                                Self::action_btn("batch-rep-copy", "Copy Output", p, false).on_click(
                                    cx.listener(move |this, _, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(report_copy.clone()));
                                        this.model.last_status =
                                            Some("Copied multi-host output to clipboard".into());
                                        cx.notify();
                                    }),
                                ),
                            )
                            .child(Self::action_btn("batch-rep-clear", "Clear", p, false).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.model.batch_report.clear();
                                    cx.notify();
                                }),
                            )),
                    ),
            );
            for r in &self.model.batch_report {
                let ok = r.exit_code == Some(0) && r.error.is_none();
                let summary = if let Some(e) = &r.error {
                    format!("ERR: {e}")
                } else {
                    format!(
                        "exit {:?} · {}ms · {}",
                        r.exit_code,
                        r.duration_ms,
                        r.stdout.trim()
                    )
                };
                body = body.child(
                    div()
                        .p(px(8.0))
                        .rounded(px(4.0))
                        .bg(p.card)
                        .border_l_2()
                        .border_color(if ok { p.success } else { p.warning })
                        .text_size(px(11.0))
                        .font_family(p.mono_font.clone())
                        .child(SharedString::from(format!("{} — {}", r.host_label, summary))),
                );
            }
        }
        body.into_any_element()
    }

    fn render_secondary_section(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        match self.model.section {
            HostsSection::Identities => {
                let ids: Vec<_> = self.model.snapshot.active_identities().cloned().collect();
                let mut body = div()
                    .id("ident-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(px(12.0))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(div().text_size(px(13.0)).font_weight(FontWeight::SEMIBOLD).child(
                                SharedString::from(format!("Identities & OS Keychain ({})", ids.len())),
                            ))
                            .child(
                                div()
                                    .flex()
                                    .gap(px(6.0))
                                    .child(
                                        Self::action_btn("btn-keygen", "⚡ Generate Ed25519 Key", p, false)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                window.focus(&this.focus);
                                                this.model.keygen_draft = Some(KeygenDraft {
                                                    label: "ed25519-key".into(),
                                                    comment: "zenterm".into(),
                                                    ..KeygenDraft::default()
                                                });
                                                this.active_input = Some(InputTarget::KeygenLabel);
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Self::action_btn("btn-new-ident", "+ New Identity", p, true)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                window.focus(&this.focus);
                                                this.model.identity_draft = Some(IdentityDraft::default());
                                                this.active_input = Some(InputTarget::IdentLabel);
                                                cx.notify();
                                            })),
                                    ),
                            ),
                    );

                if let Some(kd) = &self.model.keygen_draft {
                    let pub_copy = kd.generated_public_key.clone();
                    body = body.child(
                        div()
                            .p(px(10.0))
                            .rounded(px(6.0))
                            .bg(p.card)
                            .border_1()
                            .border_color(p.accent)
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Generate OpenSSH Ed25519 Keypair (Stored in OS Keychain)"),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap(px(6.0))
                                    .child(div().flex_1().child(self.render_field(
                                        "kg-label",
                                        "Identity Label",
                                        &kd.label,
                                        "prod-ed25519",
                                        false,
                                        InputTarget::KeygenLabel,
                                        p,
                                        cx,
                                    )))
                                    .child(div().flex_1().child(self.render_field(
                                        "kg-comment",
                                        "Comment",
                                        &kd.comment,
                                        "user@host",
                                        false,
                                        InputTarget::KeygenComment,
                                        p,
                                        cx,
                                    )))
                                    .child(div().flex_1().child(self.render_field(
                                        "kg-pass",
                                        "Passphrase (optional)",
                                        &kd.passphrase,
                                        "(none)",
                                        true,
                                        InputTarget::KeygenPassphrase,
                                        p,
                                        cx,
                                    ))),
                            )
                            .when_some(kd.generated_public_key.clone(), |d, pk| {
                                let fp = kd.generated_fingerprint.clone().unwrap_or_default();
                                d.child(
                                    div()
                                        .p(px(6.0))
                                        .rounded(px(4.0))
                                        .bg(p.canvas)
                                        .font_family(p.mono_font.clone())
                                        .text_size(px(10.0))
                                        .text_color(p.success)
                                        .child(SharedString::from(format!("{fp}\n{pk}"))),
                                )
                            })
                            .child(
                                div()
                                    .flex()
                                    .justify_end()
                                    .gap(px(6.0))
                                    .when_some(pub_copy, |d, pk| {
                                        d.child(
                                            Self::action_btn("kg-copy-pub", "Copy Public Key", p, false)
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                                        pk.clone(),
                                                    ));
                                                    this.model.last_status =
                                                        Some("Copied SSH public key".into());
                                                    cx.notify();
                                                })),
                                        )
                                    })
                                    .child(Self::action_btn("kg-close", "Close", p, false).on_click(
                                        cx.listener(|this, _, _, cx| {
                                            this.model.keygen_draft = None;
                                            this.active_input = None;
                                            cx.notify();
                                        }),
                                    ))
                                    .child(Self::action_btn("kg-gen", "Generate & Save", p, true).on_click(
                                        cx.listener(|this, _, _, cx| {
                                            this.submit_keygen_draft();
                                            cx.notify();
                                        }),
                                    )),
                            ),
                    );
                }

                if let Some(id_draft) = &self.model.identity_draft {
                    body = body.child(
                        div()
                            .p(px(10.0))
                            .rounded(px(6.0))
                            .bg(p.card)
                            .border_1()
                            .border_color(p.accent)
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div().flex().gap(px(4.0)).children(
                                    [
                                        (AuthKind::Password, "Password"),
                                        (AuthKind::KeyFile, "Key File"),
                                        (AuthKind::Agent, "SSH Agent"),
                                    ]
                                    .into_iter()
                                    .map(|(k, tag)| {
                                        Self::action_btn(
                                            SharedString::from(format!("ident-kind-{}", k.as_str())),
                                            tag,
                                            p,
                                            id_draft.auth_kind == k,
                                        )
                                        .on_click(cx.listener(
                                            move |this, _, _, cx| {
                                                if let Some(d) = &mut this.model.identity_draft {
                                                    d.auth_kind = k;
                                                }
                                                cx.notify();
                                            },
                                        ))
                                    }),
                                ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap(px(6.0))
                                    .child(div().flex_1().child(self.render_field(
                                        "id-ed-label",
                                        "Label",
                                        &id_draft.label,
                                        "Prod Login",
                                        false,
                                        InputTarget::IdentLabel,
                                        p,
                                        cx,
                                    )))
                                    .child(div().flex_1().child(self.render_field(
                                        "id-ed-user",
                                        "Default Username",
                                        &id_draft.username,
                                        "deploy",
                                        false,
                                        InputTarget::IdentUsername,
                                        p,
                                        cx,
                                    )))
                                    .when(id_draft.auth_kind == AuthKind::KeyFile, |d| {
                                        d.child(div().flex_1().child(self.render_field(
                                            "id-ed-keypath",
                                            "Key File Path",
                                            &id_draft.key_path,
                                            "~/.ssh/id_ed25519",
                                            false,
                                            InputTarget::IdentKeyPath,
                                            p,
                                            cx,
                                        )))
                                    })
                                    .when(id_draft.auth_kind != AuthKind::Agent, |d| {
                                        d.child(div().flex_1().child(self.render_field(
                                            "id-ed-sec",
                                            if id_draft.auth_kind == AuthKind::KeyFile {
                                                "Passphrase (Keychain)"
                                            } else {
                                                "Password (Keychain)"
                                            },
                                            &id_draft.secret,
                                            "••••••",
                                            true,
                                            InputTarget::IdentSecret,
                                            p,
                                            cx,
                                        )))
                                    }),
                            )
                            .child(
                                div()
                                    .flex()
                                    .justify_end()
                                    .gap(px(6.0))
                                    .child(Self::action_btn("id-ed-cancel", "Cancel", p, false).on_click(
                                        cx.listener(|this, _, _, cx| {
                                            this.model.identity_draft = None;
                                            this.active_input = None;
                                            cx.notify();
                                        }),
                                    ))
                                    .child(
                                        Self::action_btn("id-ed-save", "Save Identity", p, true).on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.submit_identity_draft();
                                                cx.notify();
                                            }),
                                        ),
                                    ),
                            ),
                    );
                }

                if ids.is_empty() {
                    body = body.child(Self::empty_card(
                        "idents-empty",
                        "No identities stored yet — generate an Ed25519 key or click + New Identity.",
                        p,
                    ));
                }

                for i in ids {
                    let iid = i.id;
                    body = body.child(
                        div()
                            .p(px(8.0))
                            .rounded(px(6.0))
                            .bg(p.card)
                            .border_1()
                            .border_color(p.hairline)
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_size(px(12.0))
                            .child(SharedString::from(format!(
                                "{} · {} · user={}",
                                i.label,
                                i.auth_kind.as_str(),
                                i.username.as_deref().unwrap_or("-")
                            )))
                            .child(
                                Self::action_btn(
                                    SharedString::from(format!("id-del-{iid}")),
                                    "Delete",
                                    p,
                                    false,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        let _ = this.model.delete_identity(iid);
                                        cx.notify();
                                    },
                                )),
                            ),
                    );
                }
                body.into_any_element()
            }
            HostsSection::KnownHosts => {
                let mut body = div()
                    .id("kh-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(px(12.0))
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(div().text_size(px(13.0)).font_weight(FontWeight::SEMIBOLD).child(
                        SharedString::from(format!("Known Hosts ({})", self.model.known_hosts.len())),
                    ));
                if self.model.known_hosts.is_empty() {
                    body = body.child(Self::empty_card(
                        "kh-empty",
                        "No entries in ~/.ssh/known_hosts yet — TOFU accepts are recorded here.",
                        p,
                    ));
                }

                for row in &self.model.known_hosts {
                    let line_idx = row.line_index;
                    body = body.child(
                        div()
                            .p(px(8.0))
                            .rounded(px(6.0))
                            .bg(p.card)
                            .border_1()
                            .border_color(p.hairline)
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(div().text_size(px(11.0)).font_family(p.mono_font.clone()).child(
                                SharedString::from(format!(
                                    "{} · {} · {}",
                                    row.host_pattern, row.key_type, row.fingerprint
                                )),
                            ))
                            .child(
                                Self::action_btn(
                                    SharedString::from(format!("kh-del-{line_idx}")),
                                    "Remove",
                                    p,
                                    false,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        let _ = this.model.remove_known_host_line(line_idx);
                                        cx.notify();
                                    },
                                )),
                            ),
                    );
                }
                body.into_any_element()
            }
            HostsSection::Templates => {
                let tmpls = self.model.active_templates();
                let mut body = div()
                    .id("tmpl-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(px(12.0))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .child(div().text_size(px(13.0)).font_weight(FontWeight::SEMIBOLD).child(
                                SharedString::from(format!("Workspace Templates ({})", tmpls.len())),
                            ))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(div().w(px(180.0)).child(self.render_field(
                                        "tmpl-name-input",
                                        "",
                                        &self.model.template_name,
                                        "Template name…",
                                        false,
                                        InputTarget::TemplateName,
                                        p,
                                        cx,
                                    )))
                                    .child(
                                        Self::action_btn("tmpl-save-cur", "Save Current Tab", p, true)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.submit_template_save(window, cx);
                                                cx.notify();
                                            })),
                                    ),
                            ),
                    );
                if tmpls.is_empty() {
                    body = body.child(Self::empty_card(
                        "tmpl-empty",
                        "No workspace templates saved — arrange panes then click Save Current Tab.",
                        p,
                    ));
                }
                for t in tmpls {
                    let raw_id = t.id;
                    let tid = raw_id.to_string();
                    body = body.child(
                        div()
                            .p(px(8.0))
                            .rounded(px(6.0))
                            .bg(p.card)
                            .border_1()
                            .border_color(p.hairline)
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(div().text_size(px(12.0)).child(SharedString::from(format!(
                                "{} · {} panes",
                                t.label,
                                t.panes.len()
                            ))))
                            .child(
                                div()
                                    .flex()
                                    .gap(px(6.0))
                                    .child(
                                        Self::action_btn(
                                            SharedString::from(format!("tmpl-del-{raw_id}")),
                                            "Delete",
                                            p,
                                            false,
                                        )
                                        .on_click(cx.listener(
                                            move |this, _, _, cx| {
                                                let _ = this.model.delete_workspace_template(raw_id);
                                                cx.notify();
                                            },
                                        )),
                                    )
                                    .child(
                                        Self::action_btn(
                                            SharedString::from(format!("tmpl-run-{raw_id}")),
                                            "Launch",
                                            p,
                                            true,
                                        )
                                        .on_click(cx.listener(
                                            move |this, _, window, cx| {
                                                let _ = this.host.request(
                                                    HostRequest::OpenWorkspaceTemplate {
                                                        template_id: tid.clone(),
                                                    },
                                                    window,
                                                    cx,
                                                );
                                            },
                                        )),
                                    ),
                            ),
                    );
                }
                body.into_any_element()
            }
            HostsSection::Sync => {
                let preview = self.model.export_ssh_config_text();
                let preview_copy = preview.clone();
                let sd = &self.model.sync_draft;
                div()
                    .id("sync-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(px(12.0))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Local-First BYO Encrypted Sync (.ztvault) & OpenSSH Export"),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(p.secondary)
                            .child("Argon2id + AES-256-GCM envelope encryption. Sync via iCloud, Git, Syncthing, or S3 — zero forced cloud account."),
                    )
                    .child(
                        div()
                            .p(px(10.0))
                            .rounded(px(6.0))
                            .bg(p.card)
                            .border_1()
                            .border_color(p.hairline)
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .flex()
                                    .gap(px(6.0))
                                    .child(div().flex_1().child(self.render_field(
                                        "sync-path-in",
                                        "Bundle Path (.ztvault)",
                                        &sd.path,
                                        "~/zenterm-backup.ztvault",
                                        false,
                                        InputTarget::SyncPath,
                                        p,
                                        cx,
                                    )))
                                    .child(div().flex_1().child(self.render_field(
                                        "sync-pass-in",
                                        "Passphrase",
                                        &sd.passphrase,
                                        "Enter strong passphrase",
                                        true,
                                        InputTarget::SyncPassphrase,
                                        p,
                                        cx,
                                    ))),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(6.0))
                                    .child(
                                        self.render_toggle(
                                            "sync-tog-sec",
                                            "Include Keychain Secrets",
                                            sd.include_secrets,
                                            p,
                                        )
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.model.sync_draft.include_secrets =
                                                !this.model.sync_draft.include_secrets;
                                            cx.notify();
                                        })),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .gap(px(6.0))
                                            .child(
                                                Self::action_btn("sync-import-btn", "Import & Merge .ztvault", p, false)
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        let sd = this.model.sync_draft.clone();
                                                        if sd.passphrase.is_empty() {
                                                            this.model.last_status = Some("Passphrase required".into());
                                                        } else {
                                                            let pbuf = std::path::PathBuf::from(sd.path);
                                                            let pw = SecretString::from(sd.passphrase);
                                                            if let Err(e) = this.model.import_ztvault_file(&pbuf, &pw, sd.include_secrets) {
                                                                this.model.last_status = Some(e);
                                                            }
                                                        }
                                                        cx.notify();
                                                    })),
                                            )
                                            .child(
                                                Self::action_btn("sync-export-btn", "Export .ztvault", p, true)
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.submit_sync_export();
                                                        cx.notify();
                                                    })),
                                            ),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("OpenSSH ~/.ssh/config Export"),
                            )
                            .child(
                                Self::action_btn("sync-copy-sshcfg", "Copy ~/.ssh/config", p, false)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            preview_copy.clone(),
                                        ));
                                        this.model.last_status =
                                            Some("Copied ~/.ssh/config snippet".into());
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .p(px(10.0))
                            .rounded(px(6.0))
                            .bg(p.card)
                            .border_1()
                            .border_color(p.hairline)
                            .font_family(p.mono_font.clone())
                            .text_size(px(11.0))
                            .child(SharedString::from(preview)),
                    )
                    .into_any_element()
            }
            _ => div().into_any_element(),
        }
    }
}

impl Render for HostsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = self.host.tokens(cx);
        let p = Palette::from_tokens(&tokens);
        let topbar = div()
            .h(px(38.0))
            .flex_shrink_0()
            .px(px(10.0))
            .bg(p.header)
            .border_b_1()
            .border_color(p.hairline)
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(self.section_pill("tab-hosts", "Hosts", HostsSection::Hosts, &p, cx))
            .child(self.section_pill("tab-tunnels", "Tunnels", HostsSection::Tunnels, &p, cx))
            .child(self.section_pill("tab-snippets", "Snippets", HostsSection::Snippets, &p, cx))
            .child(self.section_pill("tab-identities", "Identities", HostsSection::Identities, &p, cx))
            .child(self.section_pill("tab-kh", "Known Hosts", HostsSection::KnownHosts, &p, cx))
            .child(self.section_pill("tab-tmpl", "Templates", HostsSection::Templates, &p, cx))
            .child(self.section_pill("tab-sync", "Vault Sync", HostsSection::Sync, &p, cx));

        let body = match self.model.section {
            HostsSection::Hosts => self.render_hosts_section(&p, cx),
            HostsSection::Tunnels => self.render_tunnels_section(&p, cx),
            HostsSection::Snippets => self.render_snippets_section(&p, cx),
            _ => self.render_secondary_section(&p, cx),
        };

        div()
            .track_focus(&self.focus)
            .key_context("HostsView")
            .on_key_down(cx.listener(Self::on_key_down))
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(p.canvas)
            .font_family(p.ui_font.clone())
            .text_color(p.text)
            .child(topbar)
            .child(body)
            .when_some(self.model.last_status.clone(), |d, msg| {
                d.child(
                    div()
                        .h(px(24.0))
                        .flex_shrink_0()
                        .px(px(10.0))
                        .bg(p.header)
                        .border_t_1()
                        .border_color(p.hairline)
                        .flex()
                        .items_center()
                        .text_size(px(11.0))
                        .text_color(p.muted)
                        .child(SharedString::from(msg)),
                )
            })
    }
}

/// Mounted `BlockView` wrapper for `HostsView`.
pub struct HostsBlock {
    spec: BlockSpec,
    kind: &'static str,
    title: &'static str,
    view: gpui::Entity<HostsView>,
}

impl HostsBlock {
    pub fn new(
        spec: BlockSpec,
        kind: &'static str,
        title: &'static str,
        view: gpui::Entity<HostsView>,
    ) -> Self {
        Self {
            spec,
            kind,
            title,
            view,
        }
    }
}

impl BlockView for HostsBlock {
    fn kind(&self) -> &'static str {
        self.kind
    }
    fn block_id(&self) -> &BlockId {
        &self.spec.block_id
    }
    fn view(&self) -> gpui::AnyView {
        self.view.clone().into()
    }
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.view.read(cx).focus_handle(cx)
    }
    fn header(&self, _cx: &App) -> BlockHeader {
        BlockHeader {
            title: self.title.into(),
            ..Default::default()
        }
    }
    fn handle_command(&self, cmd: BlockCommand, window: &mut Window, cx: &mut App) -> Result<(), HostError> {
        match cmd {
            BlockCommand::Focus => {
                let h = self.view.read(cx).focus_handle(cx);
                window.focus(&h);
                Ok(())
            }
            _ => Err(HostError::Unsupported),
        }
    }
    fn spec(&self, _cx: &App) -> BlockSpec {
        self.spec.clone()
    }
    fn set_visible(&self, visible: bool, cx: &mut App) {
        self.view.update(cx, |v, cx| v.set_visible(visible, cx));
    }
}
