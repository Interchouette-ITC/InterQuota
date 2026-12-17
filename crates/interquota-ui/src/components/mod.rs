//! Compile-time GPUI views. Only presentation values enter the template host.
//! Native actions stay bound to the owning GPUI entity and window.
use std::{cell::Cell, rc::Rc};

use gpui::{AnyElement, IntoElement};
use rangular::{
    aot::GpuiHost,
    gpui::once_slot,
    host::{Host, HostError, Value},
};

/// About dialog shell.
pub mod about_dialog;
/// External about links row.
pub mod about_links;
/// Per-account action buttons.
pub mod account_actions;
/// Account metadata line.
pub mod account_info;
/// Single account profile chip.
pub mod account_profile;
/// Account profile list.
pub mod account_profiles;
/// Account row in providers lists.
pub mod account_row;
/// Compact account summary.
pub mod account_summary;
/// Accounts management dialog.
pub mod accounts_dialog;
/// Third-party acknowledgments list.
pub mod acknowledgments;
/// Main application chrome.
pub mod app_shell;
/// Account avatar / monogram.
pub mod avatar;
/// Wordmark brand bar.
pub mod brand_bar;
/// Compact brand icon.
pub mod brand_icon;
/// Build revision and version line.
pub mod build_info;
/// Header clock.
pub mod clock_bar;
/// Connect-flow action buttons.
pub mod connect_actions;
/// Browser connect dialog.
pub mod connect_dialog;
/// Device-code connect instructions.
pub mod device_code;
/// Shared dialog title.
pub mod dialog_title;
/// Window footer.
pub mod footer;
/// Window header.
pub mod header;
/// Home page actions.
pub mod home_actions;
/// Home card grid.
pub mod home_grid;
/// Home page shell.
pub mod home_page;
/// Key/value information row.
pub mod information_row;
/// Diagnostics log stream views.
pub mod logs_view;
/// Native menu bar helpers (non-macOS window chrome).
#[cfg(not(target_os = "macos"))]
pub mod menu_bar;
/// Muted secondary text.
pub mod muted_text;
/// Top navigation bar.
pub mod nav_bar;
/// Page navigation controls.
pub mod navigation;
/// Overview carousel.
pub mod overview_carousel;
/// Overview list layout.
pub mod overview_list;
/// Single overview row.
pub mod overview_row;
/// Interchouette owl frame.
pub mod owl_frame;
/// Shared page header.
pub mod page_header;
/// Tray popup footer.
pub mod popup_footer;
/// Tray popup window chrome.
pub mod popup_window;
/// Provider-level actions.
pub mod provider_actions;
/// Provider detail panel.
pub mod provider_details;
/// Provider list.
pub mod provider_list;
/// Provider list row.
pub mod provider_row;
/// Providers page shell.
pub mod providers_page;
/// Quota progress bar.
pub mod quota_bar;
/// Circular quota gauge.
pub mod quota_gauge;
/// Quota overview block.
pub mod quota_overview;
/// Support / donate card.
pub mod support_card;
/// Support dialog.
pub mod support_dialog;
/// One support payment option.
pub mod support_option;
/// Light/dark theme toggle.
pub mod theme_toggle;
/// Usage card shell.
pub mod usage_card;
/// Usage card heading.
pub mod usage_heading;
/// Usage identity line.
pub mod usage_identity;
/// Usage meter.
pub mod usage_meter;
/// Usage note / warning text.
pub mod usage_note;
/// Tray usage popup body.
pub mod usage_popup;
/// Usage problem / error state.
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
