use gpui::prelude::*;

include!(concat!(
    env!("OUT_DIR"),
    "/rangular/accounts_dialog_view.rs"
));

/// Renders this component.
pub fn render(dark: bool, rows: impl IntoIterator<Item = impl IntoElement>) -> gpui::AnyElement {
    let (rows, row) = super::each(rows);
    let empty = matches!(&rows, rangular::host::Value::List(rows) if rows.is_empty());
    accounts_dialog_view(
        &super::host([
            ("dark", dark.into()),
            ("empty", empty.into()),
            ("rows", rows),
        ]),
        row,
    )
    .into_any_element()
}
