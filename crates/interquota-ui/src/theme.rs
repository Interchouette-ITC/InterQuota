#[cfg(target_os = "linux")]
use std::sync::OnceLock;
use std::{fs, path::PathBuf};

#[cfg(target_os = "linux")]
use gpui::SharedString;
use gpui::{Anchor, App, Hsla, px, rgb};
use gpui_kit::component::{Theme, ThemeMode};

// Interchouette purples: site header gradient, logo purple and near-black violet.
/// Deep purple brand color.
pub const DEEP_PURPLE: u32 = 0x0016_0430;
/// Violet brand color.
pub const VIOLET: u32 = 0x0054_267a;
/// Logo purple brand color.
pub const LOGO_PURPLE: u32 = 0x003e_008e;
/// Light-mode background color.
pub const LIGHT_BACKGROUND: u32 = 0x00f8_f6fc;
/// Lavender accent color.
pub const LAVENDER: u32 = 0x00ec_e7f4;
/// White brand color.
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

#[cfg(target_os = "linux")]
static DESKTOP_FONT: OnceLock<SharedString> = OnceLock::new();

/// Applies the active theme to the app.
pub fn apply(mode: ThemeMode, cx: &mut App) {
    let palette = if mode.is_dark() { &DARK } else { &LIGHT };
    Theme::change(mode, None, cx);
    Theme::update(cx, |theme| {
        #[cfg(target_os = "linux")]
        if let Some(family) = DESKTOP_FONT.get() {
            theme.font_family = family.clone();
        }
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

/// Uses the desktop's UI font instead of the family GPUI maps `.SystemUIFont` to on Linux.
#[cfg(target_os = "linux")]
pub fn follow_desktop_font(cx: &App) {
    let family = cx.background_executor().spawn(async {
        let family = desktop_font().await?;
        Ok::<_, zbus::Error>(family.map(|family| {
            let substitute = font_substitute(&family);
            (family, substitute)
        }))
    });
    cx.spawn(async move |cx| {
        let (requested, substitute) = match family.await {
            Ok(Some(family)) => family,
            Ok(None) => {
                tracing::debug!("The desktop does not report a UI font");
                return;
            }
            Err(error) => {
                tracing::debug!(%error, "Could not read the desktop font");
                return;
            }
        };
        cx.update(|cx| {
            let installed = cx.text_system().all_font_names();
            // Like other apps, fall back to fontconfig's substitute for a missing font.
            let Some(family) = [Some(requested.clone()), substitute]
                .into_iter()
                .flatten()
                .find(|family| installed.contains(family))
            else {
                tracing::warn!(
                    font = requested,
                    "The desktop font is not installed; keeping the default font"
                );
                return;
            };
            tracing::debug!(requested, font = family, "Using the desktop font");
            let family = SharedString::from(family);
            let _ = DESKTOP_FONT.set(family.clone());
            Theme::update(cx, |theme| theme.font_family = family);
            cx.refresh_windows();
        });
    })
    .detach();
}

#[cfg(target_os = "linux")]
async fn desktop_font() -> zbus::Result<Option<String>> {
    let connection = zbus::Connection::session().await?;
    let settings = zbus::Proxy::new(
        &connection,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Settings",
    )
    .await?;
    for key in [
        ("org.gnome.desktop.interface", "font-name"),
        ("org.kde.kdeglobals.General", "font"),
    ] {
        if let Ok(value) = settings
            .call::<_, _, zbus::OwnedVariant>("ReadOne", &key)
            .await
            && let Ok(setting) = String::try_from(value)
            && let Some(family) = font_family(&setting)
        {
            return Ok(Some(family));
        }
    }
    Ok(None)
}

/// The family fontconfig renders for `family`, which differs when it is not installed.
#[cfg(target_os = "linux")]
fn font_substitute(family: &str) -> Option<String> {
    let output = std::process::Command::new("fc-match")
        .args(["--format=%{family[0]}", family])
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    let family = String::from_utf8(output.stdout).ok()?;
    let family = family.trim();
    (!family.is_empty()).then(|| family.to_owned())
}

/// Extracts the family from GNOME (`Cantarell 11`) and KDE (`Noto Sans,10,-1,...`) settings.
#[cfg(target_os = "linux")]
fn font_family(setting: &str) -> Option<String> {
    let name = setting.split(',').next()?.trim();
    let name = name
        .rsplit_once(' ')
        .filter(|(_, size)| size.parse::<f32>().is_ok())
        .map_or(name, |(family, _)| family.trim_end());
    (!name.is_empty() && name.parse::<f32>().is_err()).then(|| name.to_owned())
}

/// Persists the selected theme mode.
pub fn save_mode(mode: Option<ThemeMode>) {
    let Some(path) = preference_path() else {
        return;
    };
    let result = path
        .parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| fs::write(&path, mode.map_or("system", |mode| mode.name())));
    if let Err(error) = result {
        tracing::warn!(%error, "Could not save the InterQuota theme");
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
                ("secondary", palette.secondary),
                ("warning", palette.warning),
                ("primary", palette.primary),
            ] {
                let token = format!("${name}{suffix}: #{value:06x};");
                assert!(scss.lines().any(|line| line == token), "missing {token}");
            }
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn reads_gnome_and_kde_font_settings() {
        assert_eq!(font_family("Cantarell 11").as_deref(), Some("Cantarell"));
        assert_eq!(font_family("Noto Sans 10.5").as_deref(), Some("Noto Sans"));
        assert_eq!(
            font_family("Noto Sans,10,-1,5,50,0,0,0,0,0").as_deref(),
            Some("Noto Sans")
        );
        assert_eq!(font_family(" 11"), None);
    }

    #[test]
    fn saved_mode_round_trips_and_ignores_unknown_values() {
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            assert_eq!(parse_mode(mode.name()), Some(mode));
        }
        assert_eq!(parse_mode("system\n"), None);
    }
}
