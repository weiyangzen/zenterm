//! The Appearance section (`blueprints/V131_ENV_PASTE_SPEC.md` §2.3): `[System | Light | Dark]`,
//! applied and saved by the shell through `HostRequest::SetTheme`.

use super::SettingsView;
use super::style::{RADIUS_MD, Style};
use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    Window, div, px,
};
use zenterm_view_api::ThemeMode;
use zenterm_view_api::host::HostRequest;

const CHOICES: [(Option<ThemeMode>, &str); 3] = [
    (None, "System"),
    (Some(ThemeMode::Light), "Light"),
    (Some(ThemeMode::Dark), "Dark"),
];

impl SettingsView {
    /// The theme choice shown: `None` = System (re-read from `settings.toml` whenever the
    /// shown theme changes, so the rail button and View ▸ Theme are reflected).
    pub fn theme_choice(&self) -> Option<ThemeMode> {
        self.theme_pin
    }

    pub(crate) fn refresh_theme_pin(&mut self) {
        self.theme_pin = zenterm_config::read_theme_pin(&self.opts.config_dir);
    }

    pub(crate) fn choose_theme(
        &mut self,
        mode: Option<ThemeMode>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.commit_edit(cx);
        self.theme_pin = mode;
        if let Err(e) = self.host.request(HostRequest::SetTheme(mode), window, cx) {
            tracing::warn!(error = %e, "cannot switch the theme");
        }
        cx.notify();
    }

    pub(super) fn render_appearance(&mut self, st: &Style, cx: &mut Context<Self>) -> AnyElement {
        let s = st.sp();
        let current = self.theme_pin;
        let segments = CHOICES.into_iter().map(|(mode, label)| {
            let active = mode == current;
            let seg = div()
                .id(gpui::SharedString::from(format!("theme-{label}")))
                .debug_selector(move || format!("settings-theme-{}", label.to_lowercase()))
                .flex()
                .items_center()
                .h(px(28.0))
                .px(px(s.md))
                .rounded(px(RADIUS_MD))
                .text_size(px(st.small()))
                .font_weight(st.medium())
                .child(label);
            let seg = if active {
                seg.bg(st.card)
                    .border_1()
                    .border_color(st.hairline_strong)
                    .shadow_sm()
                    .text_color(st.text)
            } else {
                st.hover_bg(seg.text_color(st.text_secondary).cursor_pointer())
            };
            seg.on_click(cx.listener(move |this, _, window, cx| this.choose_theme(mode, window, cx)))
        });
        let caption: gpui::SharedString = match current {
            None => format!(
                "Follows the {} appearance.",
                zenterm_view_api::platform::os_display_name()
            )
            .into(),
            Some(ThemeMode::Light) => "Always light.".into(),
            Some(ThemeMode::Dark) => "Always dark.".into(),
        };
        st.card()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(s.xxs))
                    .child(div().font_weight(st.medium()).child("Appearance"))
                    .child(div().text_size(px(st.small())).text_color(st.muted).child(
                        "Saved to settings.toml at once. Also on the rail (sun / moon) and in View ▸ Theme.",
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(s.md))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .p(px(s.xxs))
                            .gap(px(s.xxs))
                            .rounded(px(RADIUS_MD + s.xxs))
                            .bg(st.field)
                            .border_1()
                            .border_color(st.hairline)
                            .children(segments),
                    )
                    .child(
                        div()
                            .text_size(px(st.small()))
                            .text_color(st.muted)
                            .child(caption),
                    ),
            )
            .into_any_element()
    }
}
