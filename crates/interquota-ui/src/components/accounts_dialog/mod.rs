use gpui::prelude::*;

include!(concat!(
    env!("OUT_DIR"),
    "/rangular/accounts_dialog_view.rs"
));

pub fn render(dark: bool, empty: bool, rows: impl IntoElement) -> gpui::AnyElement {
    accounts_dialog_view(
        &super::host([("dark", dark.into()), ("empty", empty.into())]),
        super::slot(rows),
    )
    .into_any_element()
}
