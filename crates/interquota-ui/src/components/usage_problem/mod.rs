use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/usage_problem_view.rs"));

/// The red box explaining why an account reports no usage.
pub fn render(dark: bool, title: &str, reason: &str) -> gpui::AnyElement {
    usage_problem_view(&super::host([
        ("dark", dark.into()),
        ("title", title.into()),
        ("hasReason", (!reason.is_empty()).into()),
        ("reason", reason.into()),
    ]))
    .into_any_element()
}
