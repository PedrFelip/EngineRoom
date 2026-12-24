//! OpenCode-based color themes and EngineRoom typography.

use rune::{Color, TextStyle, color::hex};
use rune_kit::{
    ButtonMetrics, BySize, DialogMetrics, FieldMetrics, IconButtonMetrics, KeybindMetrics, Kit,
    MenuMetrics, PopupRowMetrics, Radius, SegmentedMetrics, SwitchLook,
};

/// Selects the light or dark EngineRoom appearance.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Theme {
    /// The dark appearance.
    Dark,
    /// The light appearance.
    Light,
}

/// Font families used by the Rune application.
pub const FAMILIES: (&str, &str) = ("IBM Plex Sans", "IBM Plex Mono");

/// Embedded IBM Plex font files registered by the Rune application.
pub const FONTS: &[&[u8]] = &[
    include_bytes!("../../../assets/IBMPlexSans-Regular.otf"),
    include_bytes!("../../../assets/IBMPlexSans-Medium.otf"),
    include_bytes!("../../../assets/IBMPlexSans-SemiBold.otf"),
    include_bytes!("../../../assets/IBMPlexMono-Regular.otf"),
    include_bytes!("../../../assets/IBMPlexMono-Medium.otf"),
];

/// Corners of small details: badges, keycaps, engine scores.
pub const RADIUS_DETAIL: f32 = 4.0;
/// Corners of anything pressed, typed in or picked from a list, and of the board.
pub const RADIUS_CONTROL: f32 = 8.0;
/// Corners of cards, panels and dialogs.
pub const RADIUS_SURFACE: f32 = 12.0;

/// Builds the Rune kit customized for the selected appearance.
pub fn kit(theme: Theme) -> Kit {
    let dark = theme == Theme::Dark;
    let mut kit = rune_theme_opencode::kit(dark).clone();
    // Surfaces separate by fill alone: the shell is the quietest, then the page,
    // then the cards on it. `ink` is the text drawn on the accent.
    let (
        page,
        card,
        deep,
        layer_01,
        layer_02,
        layer_03,
        layer_04,
        text,
        muted,
        accent,
        ink,
        hairline,
        border,
        focus,
    ) = if dark {
        (
            "#1f1f1d", "#282825", "#191917", "#282825", "#383832", "#42423b", "#54544b", "#eeede7",
            "#bdbbb2", "#a9bd87", "#242421", "#383832", "#45453e", "#a5a398",
        )
    } else {
        (
            "#ffffff", "#f5f4f1", "#efeeea", "#ffffff", "#e6e4df", "#dcd9d3", "#c9c5bd", "#0c0a09",
            "#5f544d", "#4d6136", "#ffffff", "#e3e0da", "#d3cfc7", "#78716c",
        )
    };
    let faint = if dark { "#aaa89f" } else { muted };
    let color = |value| hex(value).expect("valid EngineRoom palette color");
    kit.c.page = color(page);
    kit.c.bg_base = color(card);
    kit.c.bg_deep = color(deep);
    kit.c.layer_01 = color(layer_01);
    kit.c.layer_02 = color(layer_02);
    kit.c.layer_03 = color(layer_03);
    kit.c.layer_04 = color(layer_04);
    kit.c.text_base = color(text);
    kit.c.text_muted = color(muted);
    kit.c.text_faint = color(faint);
    kit.c.icon_base = color(text);
    kit.c.icon_muted = color(muted);
    kit.c.icon_faint = color(faint);
    kit.c.bg_accent = color(accent);
    kit.c.text_accent = color(accent);
    kit.c.icon_accent = color(accent);
    kit.c.border_muted = color(hairline);
    kit.c.border_base = color(border);
    kit.c.border_strong = color(focus);
    kit.c.border_focus = color(focus);
    kit.c.bg_inverse = color(text);
    kit.c.bg_contrast = color(accent);
    kit.c.bg_button_neutral = color(layer_02);
    kit.c.bg_icon_button_contrast = color(accent);
    kit.c.submit_fg = color(ink);
    kit.c.submit_icon = color(ink);
    kit.c.knob_on = color(ink);
    // Controls are flat: no sheen, bevel or drop shadow.
    kit.c.depth_top = Color::TRANSPARENT;
    kit.c.depth_bottom = Color::TRANSPARENT;
    kit.c.submit_highlight = Color::TRANSPARENT;
    kit.c.text_inverse = color(ink);
    kit.c.text_contrast = color(ink);
    kit.c.icon_inverse = color(ink);
    kit.c.icon_contrast = color(ink);
    kit.c.surface_base = color(card);
    kit.c.surface_weak = color(deep);
    kit.c.surface_hover = color(layer_02);
    kit.c.surface_raised = color(layer_01);
    kit.c.surface_raised_base = color(layer_01);
    kit.c.surface_raised_hover = color(layer_02);
    kit.c.surface_float = color(layer_01);
    kit.c.surface_disabled = color(layer_02);
    kit.c.border_weak = color(hairline);
    kit.c.border_hover = color(focus);
    kit.c.border_active = color(focus);
    kit.c.border_disabled = color(border);
    kit.c.text_strong = color(text);
    kit.c.text_weak = color(muted);
    kit.c.text_invert_strong = color(ink);
    kit.c.icon_weaker = color(faint);
    kit.c.std_border = color(border);
    kit.c.std_icon = color(muted);
    kit.c.std_icon_invert = color(ink);
    kit.c.std_icon_strong = color(text);
    kit.c.std_text = color(text);
    kit.ty.ui = TextStyle::new(14.0, 400.0).lh(20.0);
    kit.ty.ui_medium = TextStyle::new(14.0, 500.0).lh(20.0);
    kit.ty.ui_compact = TextStyle::new(14.0, 400.0).lh(18.0);
    kit.ty.small = TextStyle::new(12.0, 400.0).lh(16.0);
    kit.ty.small_medium = TextStyle::new(12.0, 500.0).lh(16.0);
    kit.ty.body = kit.ty.ui;
    kit.ty.body_medium = kit.ty.ui_medium;
    kit.ty.text_small = TextStyle::new(13.0, 400.0).lh(18.0);
    kit.ty.text_small_medium = TextStyle::new(13.0, 500.0).lh(18.0);
    kit.ty.text_xsmall = kit.ty.small;
    kit.ty.text_xsmall_medium = kit.ty.small_medium;
    kit.ty.mono = TextStyle::new(13.0, 400.0).mono().lh(20.0);
    shape(&mut kit);
    kit
}

/// Corners, control boxes and elevation shared by every component.
fn shape(kit: &mut Kit) {
    kit.radius = Radius {
        xs: RADIUS_DETAIL,
        sm: RADIUS_DETAIL,
        md: RADIUS_CONTROL,
        lg: RADIUS_SURFACE,
        xl: RADIUS_SURFACE,
    };
    let button = |height, padding_x, icon| ButtonMetrics {
        height,
        padding_x,
        radius: RADIUS_CONTROL,
        icon,
    };
    kit.metrics.button = Some(BySize {
        mini: button(20.0, 8.0, 12.0),
        small: button(24.0, 10.0, 14.0),
        regular: button(28.0, 12.0, 16.0),
        large: button(32.0, 14.0, 16.0),
        extra_large: button(36.0, 16.0, 16.0),
    });
    // 24 points is the smallest target WCAG 2.2 accepts without extra spacing.
    let icon_button = |size, icon| IconButtonMetrics {
        size,
        radius: RADIUS_CONTROL,
        icon,
    };
    kit.metrics.icon_button = Some(BySize {
        mini: icon_button(24.0, 12.0),
        small: icon_button(24.0, 16.0),
        regular: icon_button(28.0, 16.0),
        large: icon_button(32.0, 16.0),
        extra_large: icon_button(36.0, 18.0),
    });
    kit.metrics.field = Some(FieldMetrics {
        height: 36.0,
        large_height: 36.0,
        padding_x: 12.0,
        ..FieldMetrics::kit(kit)
    });
    kit.metrics.segmented = Some(SegmentedMetrics {
        height: 32.0,
        padding_x: 12.0,
        radius: RADIUS_CONTROL,
        inset: 2.0,
        gap: 2.0,
    });
    kit.metrics.dialog = Some(DialogMetrics {
        radius: RADIUS_SURFACE,
        ..DialogMetrics::kit(kit)
    });
    kit.metrics.menu = Some(MenuMetrics {
        padding: 4.0,
        ..MenuMetrics::kit(kit)
    });
    kit.metrics.popup_row = Some(PopupRowMetrics {
        radius: RADIUS_DETAIL,
        ..PopupRowMetrics::kit(kit)
    });
    kit.metrics.keybind = Some(KeybindMetrics {
        height: 20.0,
        padding_x: 6.0,
        ..KeybindMetrics::kit(kit)
    });
    kit.metrics.switch_look = Some(SwitchLook::flat(kit));
    kit.elevation.button_neutral.clear();
    kit.elevation.button_contrast.clear();
    kit.elevation.switch_on.clear();
    kit.elevation.switch_off.clear();
    // The field's only outline; a cleared one would fall back to the button's.
    kit.elevation = std::mem::take(&mut kit.elevation).with_input(vec![rune::Shadow {
        spread: 1.0,
        color: kit.c.border_base,
        inset: true,
        ..Default::default()
    }]);
}

/// The sunken fill of anything typed in or switched between, over any surface.
#[must_use]
pub fn well(kit: &Kit) -> Color {
    Color::BLACK.alpha(if kit.dark { 0.28 } else { 0.06 })
}

/// The fill of the chosen item of a list.
#[must_use]
pub fn selected(kit: &Kit) -> Color {
    kit.c.bg_accent.alpha(0.2)
}

/// `kit` for text fields, which sit below the surface around them.
#[must_use]
pub fn field_kit(kit: &Kit) -> Kit {
    let mut field = kit.clone();
    field.c.bg_base = if kit.dark { well(kit) } else { Color::WHITE };
    field
}

/// `kit` for segmented controls: a groove and a filled pill, with no outlines.
#[must_use]
pub fn segmented_kit(kit: &Kit) -> Kit {
    let mut segmented = kit.clone();
    segmented.c.layer_01 = well(kit);
    segmented.c.bg_base = if kit.dark {
        kit.c.layer_03
    } else {
        Color::WHITE
    };
    segmented.c.border_base = Color::TRANSPARENT;
    segmented.c.border_strong = Color::TRANSPARENT;
    segmented
}

/// A discreet, theme-aware accent from the app's own colour scales for a named swatch.
/// Unknown names are transparent so callers can keep the marker's layout without ink.
#[must_use]
pub fn session_swatch(name: &str, theme: Theme) -> Color {
    let dark = theme == Theme::Dark;
    // Step 9 reads on dark surfaces; step 11 keeps the same hues legible on light ones.
    let step = if dark { 9 } else { 11 };
    let scale = |name: &str| rune_theme_opencode::scale(name, dark, step);
    match name {
        "blue" => scale("blue"),
        "green" => scale("mint"),
        "amber" => scale("amber"),
        "red" => scale("ember"),
        "violet" => scale("lilac"),
        _ => Color::TRANSPARENT,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::Color;

    fn contrast(a: Color, b: Color) -> f32 {
        let (a, b) = (a.luminance(), b.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn enabled_switch_thumb_is_distinguishable_from_track() {
        for appearance in [Theme::Dark, Theme::Light] {
            let colors = &kit(appearance).c;
            assert!(
                contrast(colors.knob_on, colors.bg_accent) >= 3.0,
                "switch thumb {} on {}: {:.2}",
                colors.knob_on.hex(),
                colors.bg_accent.hex(),
                contrast(colors.knob_on, colors.bg_accent)
            );
        }
    }

    #[test]
    fn labels_read_on_the_accent_and_on_a_chosen_item() {
        for appearance in [Theme::Dark, Theme::Light] {
            let kit = kit(appearance);
            let colors = &kit.c;
            assert!(contrast(colors.submit_fg, colors.bg_accent) >= 4.5);
            let row = rune_kit::over(selected(&kit), colors.bg_base);
            for text in [colors.text_base, colors.text_muted] {
                assert!(
                    contrast(text, row) >= 4.5,
                    "text {} on {}: {:.2}",
                    text.hex(),
                    row.hex(),
                    contrast(text, row)
                );
            }
        }
    }

    #[test]
    fn secondary_text_and_focus_remain_distinguishable_on_common_surfaces() {
        for theme in [Theme::Dark, Theme::Light] {
            let colors = &kit(theme).c;
            for surface in [
                colors.bg_base,
                colors.bg_deep,
                colors.layer_01,
                colors.layer_02,
            ] {
                for text in [colors.text_muted, colors.text_faint] {
                    assert!(
                        contrast(text, surface) >= 4.5,
                        "text {} on {}: {:.2}",
                        text.hex(),
                        surface.hex(),
                        contrast(text, surface)
                    );
                }
                assert!(
                    contrast(colors.border_focus, surface) >= 3.0,
                    "focus {} on {}: {:.2}",
                    colors.border_focus.hex(),
                    surface.hex(),
                    contrast(colors.border_focus, surface)
                );
            }
        }
    }
}
