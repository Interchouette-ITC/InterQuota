use std::{fs, path::PathBuf};

use gpui::{Anchor, App, Hsla, px, rgb};
use gpui_kit::component::{Theme, ThemeMode};

// Interchouette purples: site header gradient, logo purple and near-black violet.
pub const DEEP_PURPLE: u32 = 0x0016_0430;
pub const VIOLET: u32 = 0x0054_267a;
pub const LOGO_PURPLE: u32 = 0x003e_008e;
pub const LIGHT_BACKGROUND: u32 = 0x00f8_f6fc;
pub const LAVENDER: u32 = 0x00ec_e7f4;
pub const WHITE: u32 = 0x00ff_ffff;

struct Palette {
    background: u32,
    provider_row: u32,
    foreground: u32,
    muted: u32,
    muted_foreground: u32,
    border: u32,
    surface: u32,
    surface_hover: u32,
    surface_active: u32,
    secondary: u32,
    secondary_hover: u32,
    secondary_active: u32,
    primary: u32,
    primary_hover: u32,
    primary_active: u32,
    primary_foreground: u32,
    success: u32,
    warning: u32,
    danger: u32,
}

const LIGHT: Palette = Palette {
    background: LIGHT_BACKGROUND,
    provider_row: WHITE,
    foreground: DEEP_PURPLE,
    muted: 0x00ef_eaf7,
    muted_foreground: 0x005e_5470,
    border: 0x00e4_dcf0,
    surface: WHITE,
    surface_hover: 0x00f3_effa,
    surface_active: LAVENDER,
    secondary: 0x00ef_eaf7,
    secondary_hover: 0x00e6_dff3,
    secondary_active: 0x00dd_d3ee,
    primary: LOGO_PURPLE,
    primary_hover: 0x004b_00b3,
    primary_active: 0x0027_084e,
    primary_foreground: WHITE,
    success: 0x0025_6d54,
    warning: 0x0096_4b12,
    danger: 0x00a0_304a,
};

const DARK: Palette = Palette {
    background: 0x000d_0d10,
    provider_row: 0x0012_052a,
    foreground: 0x00f1_ecfa,
    muted: 0x001f_0b3d,
    muted_foreground: 0x00b3_a6cc,
    border: 0x0034_195c,
    surface: 0x001a_0838,
    surface_hover: 0x0027_104a,
    surface_active: 0x0030_155a,
    secondary: 0x001f_0b3d,
    secondary_hover: 0x002a_1250,
    secondary_active: 0x0034_195c,
    primary: 0x00a7_6ef5,
    primary_hover: 0x00b9_8af7,
    primary_active: 0x008b_4fe0,
    primary_foreground: DEEP_PURPLE,
    success: 0x003c_cf91,
    warning: 0x00e8_954a,
    danger: 0x00ff_6b81,
};

fn color(hex: u32) -> Hsla {
    rgb(hex).into()
}

pub fn apply(mode: ThemeMode, cx: &mut App) {
    let palette = if mode.is_dark() { &DARK } else { &LIGHT };
    Theme::change(mode, None, cx);
    Theme::update(cx, |theme| {
        // Toasts sit bottom-right, above the 32px footer.
        theme.notification.placement = Anchor::BottomRight;
        theme.notification.margins.bottom = px(48.);
        let colors = &mut theme.colors;
        colors.background = color(palette.background);
        colors.list = color(palette.provider_row);
        colors.foreground = color(palette.foreground);
        colors.muted = color(palette.muted);
        colors.muted_foreground = color(palette.muted_foreground);
        colors.border = color(palette.border);
        colors.input = color(palette.border);
        colors.ring = color(palette.primary).opacity(0.5);
        colors.popover = color(palette.surface);
        colors.popover_foreground = color(palette.foreground);

        colors.primary = color(palette.primary);
        colors.primary_hover = color(palette.primary_hover);
        colors.primary_active = color(palette.primary_active);
        colors.primary_foreground = color(palette.primary_foreground);
        colors.progress_bar = color(palette.primary);
        colors.button_primary = color(palette.primary);
        colors.button_primary_hover = color(palette.primary_hover);
        colors.button_primary_active = color(palette.primary_active);
        colors.button_primary_foreground = color(palette.primary_foreground);

        colors.button = color(palette.surface);
        colors.button_hover = color(palette.surface_hover);
        colors.button_active = color(palette.surface_active);
        colors.button_foreground = color(palette.foreground);
        colors.secondary = color(palette.secondary);
        colors.secondary_hover = color(palette.secondary_hover);
        colors.secondary_active = color(palette.secondary_active);
        colors.secondary_foreground = color(palette.foreground);

        colors.success = color(palette.success);
        colors.warning = color(palette.warning);
        colors.danger = color(palette.danger);

        theme.radius = px(8.0);
        theme.radius_lg = px(12.0);
    });
}

fn preference_path() -> Option<PathBuf> {
    dirs::config_dir().map(|path| path.join("InterQuota").join("theme"))
}

/// The chosen theme; `None` follows the system appearance.
pub fn saved_mode() -> Option<ThemeMode> {
    parse_mode(&fs::read_to_string(preference_path()?).ok()?)
}

pub fn save_mode(mode: Option<ThemeMode>) {
    let Some(path) = preference_path() else {
        return;
    };
    let result = path
        .parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| fs::write(&path, mode.map_or("system", |mode| mode.name())));
    if let Err(error) = result {
        eprintln!("Could not save the InterQuota theme: {error}");
    }
}

fn parse_mode(text: &str) -> Option<ThemeMode> {
    match text.trim() {
        "light" => Some(ThemeMode::Light),
        "dark" => Some(ThemeMode::Dark),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_colors_match_the_native_palettes() {
        let scss = include_str!("components/_palette.scss");
        for (palette, suffix) in [(&LIGHT, ""), (&DARK, "-dark")] {
            for (name, value) in [
                ("background", palette.background),
                ("foreground", palette.foreground),
                ("row", palette.provider_row),
                ("muted", palette.muted_foreground),
                ("border", palette.border),
                ("warning", palette.warning),
                ("primary", palette.primary),
            ] {
                let token = format!("${name}{suffix}: #{value:06x};");
                assert!(scss.lines().any(|line| line == token), "missing {token}");
            }
        }
    }

    #[test]
    fn saved_mode_round_trips_and_ignores_unknown_values() {
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            assert_eq!(parse_mode(mode.name()), Some(mode));
        }
        assert_eq!(parse_mode("system\n"), None);
    }
}
