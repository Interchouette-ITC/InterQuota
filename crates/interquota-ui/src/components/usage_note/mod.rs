use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/usage_note_view.rs"));

/// A provider note below the meters.
pub fn render(dark: bool, note: &str) -> gpui::AnyElement {
    usage_note_view(&super::host([("dark", dark.into()), ("note", note.into())])).into_any_element()
}
