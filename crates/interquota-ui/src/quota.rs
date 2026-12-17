use gpui::{AnyElement, App};
use gpui_kit::component::ActiveTheme;

use crate::components;
use crate::preferences::QuotaDisplay;

/// How healthy a quota is, judged on what is left whatever the display mode.
pub use interquota_core::display::QuotaLevel as Level;

/// Green, orange or red for the quota left, the same in light and dark themes.
pub const fn color(remaining: u8) -> &'static str {
    match Level::of(remaining) {
        Level::Good => "#22c55e",
        Level::Low => "#f97316",
        Level::Critical => "#ef4444",
    }
}

/// The empty bar of a quota the provider did not report.
pub fn track(cx: &App) -> AnyElement {
    components::quota_bar::render(cx.theme().is_dark(), None, false)
}

/// A thin quota bar with a discreet 50% tick; what is left sits on the right,
/// usage grows from the left.
pub fn bar(remaining: u8, display: QuotaDisplay, cx: &App) -> AnyElement {
    components::quota_bar::render(
        cx.theme().is_dark(),
        Some((display.shown(remaining), color(remaining))),
        display == QuotaDisplay::Left,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_split_the_remaining_quota_in_thirds() {
        assert_eq!(Level::of(0), Level::Critical);
        assert_eq!(Level::of(33), Level::Critical);
        assert_eq!(Level::of(34), Level::Low);
        assert_eq!(Level::of(66), Level::Low);
        assert_eq!(Level::of(67), Level::Good);
        assert_eq!(Level::of(100), Level::Good);
    }
}
