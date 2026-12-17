use gpui::prelude::*;
use rangular::host::Value;

include!(concat!(env!("OUT_DIR"), "/rangular/home_actions_view.rs"));

/// The Home Left/Used switch and the refresh-all button; `action` receives
/// `toggleUsed` and `refreshAll` with the live window and app.
pub fn render(
    used: bool,
    refreshing: bool,
    action: impl Fn(&str, &[Value], &mut gpui::Window, &mut gpui::App) + 'static,
) -> gpui::AnyElement {
    let host = super::host([("used", used.into()), ("refreshing", refreshing.into())]);
    rangular::gpui::on_action(&host, action);
    home_actions_view(&host).into_any_element()
}
