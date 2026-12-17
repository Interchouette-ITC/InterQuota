use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/home_grid_view.rs"));

/// Home's card columns side by side.
pub fn render(columns: impl IntoIterator<Item = impl IntoElement>) -> gpui::AnyElement {
    let (columns, column) = super::each(columns);
    home_grid_view(&super::host([("columns", columns)]), column).into_any_element()
}
