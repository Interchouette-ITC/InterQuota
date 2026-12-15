use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/account_info_view.rs"));

pub fn render(dark: bool, warning: bool, label: &str, detail: String) -> gpui::AnyElement {
    account_info_view(&super::host([
        ("dark", dark.into()),
        ("warning", warning.into()),
        ("label", label.into()),
        ("detail", detail.into()),
    ]))
    .into_any_element()
}
