use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/nav_bar_view.rs"));

/// The page tabs under the brand bar.
pub fn render(dark: bool, tabs: impl IntoIterator<Item = impl IntoElement>) -> gpui::AnyElement {
    let (tabs, tab) = super::each(tabs);
    nav_bar_view(&super::host([("dark", dark.into()), ("tabs", tabs)]), tab).into_any_element()
}
