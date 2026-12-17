use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/provider_list_view.rs"));

/// The provider rows, stacked.
pub fn render(rows: impl IntoIterator<Item = impl IntoElement>) -> gpui::AnyElement {
    let (rows, row) = super::each(rows);
    provider_list_view(&super::host([("rows", rows)]), row).into_any_element()
}
