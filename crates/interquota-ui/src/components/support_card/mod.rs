use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/support_card_view.rs"));

/// Renders this component.
pub fn render(
    dark: bool,
    label: &str,
    url: &str,
    icon: impl IntoElement,
    open: impl IntoElement,
    open_link: impl Fn(&mut gpui::App) + 'static,
) -> gpui::AnyElement {
    let host = super::host([
        ("dark", dark.into()),
        ("label", label.into()),
        ("url", url.into()),
    ]);
    rangular::gpui::on_action(&host, move |action, _, _, cx| {
        if action == "openLink" {
            open_link(cx);
        }
    });
    support_card_view(&host, super::slot(icon), super::slot(open)).into_any_element()
}
