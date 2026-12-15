use gpui::prelude::*;

include!(concat!(
    env!("OUT_DIR"),
    "/rangular/provider_actions_view.rs"
));

pub fn render(
    dialog: bool,
    buttons: impl IntoIterator<Item = gpui::AnyElement>,
) -> gpui::AnyElement {
    let mut buttons = buttons.into_iter();
    let first = super::optional(buttons.next());
    let second = super::optional(buttons.next());
    assert!(
        buttons.next().is_none(),
        "provider has more than two actions"
    );
    provider_actions_view(
        &super::host([("dialog", dialog.into())]),
        super::slot(first),
        super::slot(second),
    )
    .into_any_element()
}
