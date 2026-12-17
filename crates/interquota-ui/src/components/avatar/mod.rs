use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/avatar_view.rs"));

/// Renders this component.
pub fn render(fallback: bool, initials: String, icon: impl IntoElement) -> gpui::AnyElement {
    avatar_view(
        &super::host([("fallback", fallback.into()), ("initials", initials.into())]),
        super::slot(icon),
    )
    .into_any_element()
}
