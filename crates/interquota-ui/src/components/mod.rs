//! Compile-time GPUI views. Only presentation values enter the template host.
//! Native actions stay bound to the owning GPUI entity and window.
use std::{cell::Cell, rc::Rc};

use gpui::{AnyElement, IntoElement};
use rangular::{
    aot::GpuiHost,
    gpui::once_slot,
    host::{Host, HostError, Value},
};

pub mod about_dialog;
pub mod about_links;
pub mod account_actions;
pub mod account_info;
pub mod account_profile;
pub mod account_profiles;
pub mod account_row;
pub mod account_summary;
pub mod accounts_dialog;
pub mod acknowledgments;
pub mod app_shell;
pub mod avatar;
pub mod brand_bar;
pub mod brand_icon;
pub mod build_info;
pub mod clock_bar;
pub mod connect_actions;
pub mod connect_dialog;
pub mod device_code;
pub mod dialog_title;
pub mod footer;
pub mod header;
pub mod home_actions;
pub mod home_grid;
pub mod home_page;
pub mod information_row;
pub mod logs_view;
pub mod menu_bar;
pub mod muted_text;
pub mod nav_bar;
pub mod navigation;
pub mod overview_carousel;
pub mod overview_list;
pub mod overview_row;
pub mod owl_frame;
pub mod page_header;
pub mod popup_footer;
pub mod popup_window;
pub mod provider_actions;
pub mod provider_details;
pub mod provider_list;
pub mod provider_row;
pub mod providers_page;
pub mod quota_bar;
pub mod quota_gauge;
pub mod quota_overview;
pub mod support_card;
pub mod support_dialog;
pub mod support_option;
pub mod theme_toggle;
pub mod usage_card;
pub mod usage_heading;
pub mod usage_identity;
pub mod usage_meter;
pub mod usage_note;
pub mod usage_popup;
pub mod usage_problem;

struct Props<const N: usize>([(&'static str, Value); N]);

impl<const N: usize> Host for Props<N> {
    fn get(&self, name: &str) -> Option<Value> {
        self.0
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| value.clone())
    }

    fn call(&mut self, name: &str, _: &[Value]) -> Result<Value, HostError> {
        Err(HostError::UnknownMember(name.into()))
    }
}

fn host<const N: usize>(props: [(&'static str, Value); N]) -> GpuiHost<Props<N>> {
    GpuiHost::new(Props(props))
}

// Erase the control type before once_slot so callers can pass borrowed builders.
fn slot(element: impl IntoElement) -> impl Fn(&str, usize, &str) -> AnyElement + Clone + 'static {
    once_slot(element.into_any_element())
}

/// Projects `elements` one per `@for` iteration: the list holds their indexes
/// and the slot returns the element at the loop index.
fn each(
    elements: impl IntoIterator<Item = impl IntoElement>,
) -> (
    Value,
    impl Fn(&str, usize, &str) -> AnyElement + Clone + 'static,
) {
    let cells: Vec<_> = elements
        .into_iter()
        .map(|element| Cell::new(Some(element.into_any_element())))
        .collect();
    let list = Value::List(
        (0..cells.len())
            .map(|index| index.to_string().into())
            .collect(),
    );
    let cells = Rc::new(cells);
    let slot = move |_: &str, index: usize, _: &str| {
        cells
            .get(index)
            .and_then(Cell::take)
            .unwrap_or_else(|| gpui::div().into_any_element())
    };
    (list, slot)
}

/// Hidden slots take no space, including in flex rows with a gap.
pub fn optional(element: Option<impl IntoElement>) -> AnyElement {
    use gpui::Styled;
    element.map_or_else(
        || gpui::div().hidden().into_any_element(),
        IntoElement::into_any_element,
    )
}

/// Text cut with an ellipsis when it overflows; templates cannot clip text.
pub fn truncated(text: impl Into<gpui::SharedString>) -> gpui::Div {
    use gpui::{ParentElement, Styled};
    gpui::div().truncate().child(text.into())
}

/// A vertical scroll area filling its template box.
pub fn scroll(
    id: &'static str,
    content: impl IntoElement,
) -> gpui_kit::component::scroll::Scrollable<gpui::Stateful<gpui::Div>> {
    use gpui::{InteractiveElement, ParentElement, Styled};
    use gpui_kit::component::scroll::ScrollableElement;
    gpui::div()
        .id(id)
        .size_full()
        .overflow_y_scrollbar()
        // The wrapper keys the scroll state, not the inner div.
        .id(id)
        .child(content)
}
