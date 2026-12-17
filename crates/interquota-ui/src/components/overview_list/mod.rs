use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/overview_list_view.rs"));

/// Every provider of the overview as a row, or a note when there is none.
pub fn render(dark: bool, rows: Vec<impl IntoElement>) -> gpui::AnyElement {
    let empty = rows.is_empty();
    let (rows, row) = super::each(rows);
    overview_list_view(
        &super::host([
            ("dark", dark.into()),
            ("rows", rows),
            ("empty", empty.into()),
        ]),
        row,
    )
    .into_any_element()
}
