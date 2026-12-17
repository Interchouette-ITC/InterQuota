use gpui::prelude::*;

include!(concat!(
    env!("OUT_DIR"),
    "/rangular/provider_actions_view.rs"
));

/// A provider's action buttons; `spacer` reserves a missing button's width.
/// In a `dialog` they wrap on the right below a separator.
pub fn render(
    dark: bool,
    dialog: bool,
    buttons: impl IntoIterator<Item = gpui::AnyElement>,
    spacer: Option<f32>,
) -> gpui::AnyElement {
    let mut buttons = buttons.into_iter();
    let first = super::optional(buttons.next());
    let second = super::optional(buttons.next());
    assert!(
        buttons.next().is_none(),
        "provider has more than two actions"
    );
    provider_actions_view(
        &super::host([
            ("dialog", dialog.into()),
            ("dialogDark", (dialog && dark).into()),
            ("spaced", spacer.is_some().into()),
            ("spacer", spacer.unwrap_or_default().to_string().into()),
        ]),
        super::slot(first),
        super::slot(second),
    )
    .into_any_element()
}
