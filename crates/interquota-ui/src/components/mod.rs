//! Compile-time GPUI views. Only presentation values enter the template host.
//! Native actions stay bound to the owning GPUI entity and window.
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
pub mod account_row;
pub mod account_summary;
pub mod accounts_dialog;
pub mod acknowledgments;
pub mod app_shell;
pub mod avatar;
pub mod brand_bar;
pub mod build_info;
pub mod clock_bar;
pub mod connect_actions;
pub mod connect_dialog;
pub mod device_code;
pub mod footer;
pub mod header;
pub mod information_row;
pub mod navigation;
pub mod popup_footer;
pub mod provider_actions;
pub mod provider_details;
pub mod provider_row;
pub mod providers_page;
pub mod support_card;
pub mod support_dialog;
pub mod usage_card;
pub mod usage_identity;
pub mod usage_meter;
pub mod usage_popup;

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

/// Hidden slots take no space, including in flex rows with a gap.
pub fn optional(element: Option<impl IntoElement>) -> AnyElement {
    use gpui::Styled;
    element.map_or_else(
        || gpui::div().hidden().into_any_element(),
        IntoElement::into_any_element,
    )
}
