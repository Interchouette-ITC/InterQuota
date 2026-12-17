use gpui::prelude::*;
use rangular::host::Value;

include!(concat!(env!("OUT_DIR"), "/rangular/theme_toggle_view.rs"));

/// The clock bar's sun or moon `glyph`, centered in its hit area; `action`
/// receives `toggleTheme`.
pub fn render(
    dark: bool,
    glyph: impl IntoElement,
    action: impl Fn(&str, &[Value], &mut gpui::Window, &mut gpui::App) + 'static,
) -> gpui::AnyElement {
    let host = super::host([("dark", dark.into())]);
    rangular::gpui::on_action(&host, action);
    theme_toggle_view(&host, super::slot(glyph)).into_any_element()
}
