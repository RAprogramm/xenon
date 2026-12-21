// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The kit theme the Mandara palette feeds: one JSON theme set whose
//! roles carry the live desktop colors, so the component kit paints with
//! the shell's palette instead of its own defaults.

use gpui::Rgba;
use num_traits::ToPrimitive as _;

use crate::theme::{Theme, mix};

/// The name the theme carries in the kit's registry.
pub const NAME: &str = "Xenon";

/// Renders the theme as the kit's theme set JSON: one entry per mode,
/// both carrying the same Mandara colors, because the desktop palette
/// names a single look and the center paints it either way.
#[must_use]
pub fn theme_json(theme: &Theme) -> String {
    let colors = [
        role("background", theme.page_bg),
        role("foreground", theme.text),
        role("border", theme.panel_border),
        role("input.border", theme.border_btn),
        role("ring", theme.gpu),
        role("primary.background", theme.gpu),
        role("primary.foreground", theme.kv_on_fg),
        role("primary.hover.background", mix(theme.gpu, theme.text, 0.15)),
        role("primary.active.background", theme.seg_work),
        role("secondary.background", theme.panel_bg),
        role("secondary.foreground", theme.text),
        role(
            "secondary.hover.background",
            mix(theme.panel_bg, theme.muted, 0.30)
        ),
        role("secondary.active.background", theme.toggle_on_bg),
        role("accent.background", theme.gpu),
        role("accent.foreground", theme.kv_on_fg),
        role("muted.background", theme.pill_off_bg),
        role("muted.foreground", theme.muted),
        role("danger.background", theme.warn_fg),
        role("danger.foreground", theme.kv_on_fg),
        role("warning.background", theme.amber),
        role("warning.foreground", theme.kv_on_fg),
        role("success.background", theme.green),
        role("success.foreground", theme.kv_on_fg),
        role("list.background", theme.panel_bg),
        role("list.active.background", theme.model_on_bg),
        role("list.active.border", theme.gpu),
        role("list.hover.background", theme.toggle_on_bg),
        role("popover.background", theme.panel_bg),
        role("popover.foreground", theme.text),
        role("selection.background", theme.seg_work),
        role("sidebar.background", theme.panel_bg),
        role("title_bar.background", theme.panel_bg),
        role("title_bar.border", theme.panel_border),
        role("status_bar.background", theme.panel_bg),
        role("tab.active.background", theme.pill_on_bg),
        role("tab.active.foreground", theme.text),
        role("scrollbar.background", theme.page_bg),
        role("scrollbar.thumb.background", theme.border_soft),
        role("scrollbar.thumb.hover.background", theme.border_btn),
        role("progress.bar.background", theme.pill_off_bg),
        role("chart.1", theme.seg_weights),
        role("chart.2", theme.seg_kv),
        role("chart.3", theme.seg_work),
        role("chart.4", theme.seg_npu),
        role("chart.5", theme.seg_system)
    ];
    let body = colors.join(", ");
    format!(
        "{{\"themes\": [{{\"name\": \"{NAME}\", \"mode\": \"dark\", \"is_default\": true, \"colors\": {{{body}}}}}, {{\"name\": \"{NAME} Light\", \"mode\": \"light\", \"is_default\": true, \"colors\": {{{body}}}}}]}}"
    )
}

/// One role as `"key": "#rrggbb"`, comma-ready. The channel narrows
/// through `ToPrimitive`, so the clamped share rounds into a byte
/// without a truncating cast; the kit parser reads the six digits.
fn role(key: &str, color: Rgba) -> String {
    let channel = |share: f32| {
        (share.clamp(0.0, 1.0) * 255.0)
            .round()
            .to_u8()
            .unwrap_or(u8::MAX)
    };
    format!(
        "\"{key}\": \"#{:02x}{:02x}{:02x}\"",
        channel(color.r),
        channel(color.g),
        channel(color.b)
    )
}

/// Brings up the component kit and paints it with the live theme: the
/// registry learns the Mandara theme set, the active look becomes it,
/// and every window refreshes onto the shell's palette.
pub fn install(cx: &mut gpui::App, theme: &Theme) {
    use gpui::SharedString;
    gpui_component::init(cx);
    let json = theme_json(theme);
    if gpui_component::ThemeRegistry::global_mut(cx)
        .load_themes_from_str(&json)
        .is_err()
    {
        return;
    }
    let dark = gpui_component::ThemeRegistry::global(cx)
        .themes()
        .get(&SharedString::from(NAME))
        .cloned();
    let light = gpui_component::ThemeRegistry::global(cx)
        .themes()
        .get(&SharedString::from(format!("{NAME} Light")))
        .cloned();
    let active = gpui_component::Theme::global_mut(cx);
    if let Some(dark) = dark {
        active.dark_theme = dark;
    }
    if let Some(light) = light {
        active.light_theme = light;
    }
    gpui_component::Theme::change(gpui_component::ThemeMode::Dark, None, cx);
}

#[cfg(test)]
mod tests {
    use super::{NAME, install, role, theme_json};
    use crate::{palette::DesktopColors, theme::Theme};

    #[gpui::test]
    fn the_kit_carries_the_mandara_theme(cx: &gpui::TestAppContext) {
        cx.update(|cx| install(cx, &Theme::live()));
        let carried = cx.read(|cx| {
            let registry = gpui_component::ThemeRegistry::global(cx);
            registry
                .themes()
                .get(&gpui::SharedString::from(NAME))
                .is_some_and(|theme| theme.is_default)
        });
        assert!(carried, "the registry carries the Mandara theme");
    }

    fn colors() -> DesktopColors {
        DesktopColors {
            background:     gpui::rgb(0x10_14_17),
            chrome:         gpui::rgb(0x18_1e_24),
            sidebar:        gpui::rgb(0x14_1a_20),
            text:           gpui::rgb(0xe6_eb_f0),
            text_muted:     gpui::rgb(0x8b_98_a5),
            border:         gpui::rgb(0x2a_33_3d),
            accent:         gpui::rgb(0x95_cd_f7),
            accent_text:    gpui::rgb(0x1b_2c_3d),
            selection:      gpui::rgb(0x1f_6f_9f),
            selection_text: gpui::rgb(0xf2_f7_fb),
            error:          gpui::rgb(0xe5_53_4b),
            warning:        gpui::rgb(0xe3_b3_41),
            success:        gpui::rgb(0x3f_b8_7a)
        }
    }

    #[test]
    fn the_mandara_palette_feeds_the_kit_roles() {
        let theme = Theme::from_desktop(&colors());
        let json = theme_json(&theme);
        assert!(json.contains(&format!("\"name\": \"{NAME}\"")), "{json}");
        assert!(
            json.contains(&role("background", theme.page_bg)),
            "the page ground reaches the kit background: {json}"
        );
        assert!(
            json.contains(&role("foreground", theme.text)),
            "the body text reaches the kit foreground: {json}"
        );
        assert!(
            json.contains(&role("primary.background", theme.gpu)),
            "the desktop accent reaches the kit primary: {json}"
        );
        assert!(
            json.contains(&role("danger.background", theme.warn_fg)),
            "the desktop error reaches the kit danger: {json}"
        );
        assert!(
            json.contains(&role("success.background", theme.green)),
            "the desktop success reaches the kit success: {json}"
        );
        let parsed: serde_json::Value =
            serde_json::from_str(&json).expect("the theme json parses");
        let themes = parsed["themes"].as_array().expect("a theme set");
        assert_eq!(themes.len(), 2, "one entry per mode: {json}");
        assert!(
            themes.iter().any(|t| t["mode"] == "dark"),
            "the dark look is registered: {json}"
        );
        assert!(
            themes.iter().any(|t| t["mode"] == "light"),
            "the light look is registered: {json}"
        );
    }
}
