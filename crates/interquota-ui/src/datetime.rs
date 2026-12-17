use gpui::{
    ElementId, FontWeight, HighlightStyle, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, StyledText, div,
};
use gpui_kit::component::tooltip::Tooltip;
use jiff::{Timestamp, tz::TimeZone};

/// Formats a unix timestamp for display.
pub fn format(time: Timestamp, zone: &TimeZone, pattern: &str) -> String {
    let local = time.to_zoned_datetime(zone.clone());
    format!("{} {}", local.strftime("%a"), local.strftime(pattern))
}

/// Formats a timestamp in the local zone.
pub fn format_local(time: Timestamp, pattern: &str) -> String {
    format(time, &TimeZone::system(), pattern)
}

/// Returns the emphasized time-left fragment.
pub fn emphasis() -> HighlightStyle {
    HighlightStyle {
        font_weight: Some(FontWeight::MEDIUM),
        ..HighlightStyle::default()
    }
}

/// Human-readable time-left label.
pub fn label(prefix: impl Into<String>, time: Option<String>) -> StyledText {
    let mut text = prefix.into();
    let Some(time) = time else {
        return StyledText::new(text);
    };
    if !text.is_empty() {
        text.push(' ');
    }
    let start = text.len();
    text.push_str(&time);
    let end = text.len();
    StyledText::new(text).with_highlights([(start..end, emphasis())])
}

/// Days and hours from `now` until `reset`, e.g. "2 days 5 hours left".
pub fn time_left(reset: Timestamp, now: Timestamp) -> String {
    interquota_core::display::time_left(reset.as_second(), now.as_second())
}

/// A reset date label whose hover shows the time left until the reset.
pub fn reset_label(
    id: impl Into<ElementId>,
    prefix: impl Into<String>,
    reset: Timestamp,
    pattern: &str,
) -> impl IntoElement {
    div()
        .id(id)
        .child(label(prefix, Some(format_local(reset, pattern))))
        .tooltip(move |window, cx| {
            Tooltip::new(time_left(reset, Timestamp::now())).build(window, cx)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::tz::offset;

    #[test]
    fn time_left_counts_days_and_hours() {
        let now = "2026-12-16T00:00:00Z".parse::<Timestamp>().unwrap();
        let at = |s: &str| s.parse::<Timestamp>().unwrap();
        assert_eq!(
            time_left(at("2026-12-18T05:30:00Z"), now),
            "2 days 5 hours left"
        );
        assert_eq!(
            time_left(at("2026-12-17T01:00:00Z"), now),
            "1 day 1 hour left"
        );
        assert_eq!(time_left(at("2026-12-19T00:00:00Z"), now), "3 days left");
        assert_eq!(time_left(at("2026-12-16T04:59:00Z"), now), "4 hours left");
        assert_eq!(
            time_left(at("2026-12-16T00:20:00Z"), now),
            "Less than an hour left"
        );
        assert_eq!(
            time_left(at("2026-12-15T00:00:00Z"), now),
            "Less than an hour left"
        );
    }

    #[test]
    fn weekday_matches_the_displayed_local_date_at_midnight() {
        let time = "2026-12-16T00:15:14Z".parse::<Timestamp>().unwrap();
        assert_eq!(
            format(time, &TimeZone::fixed(offset(-5)), "%-d %b %H:%M"),
            "Tue 15 Dec 19:15"
        );
        assert_eq!(
            format(time, &TimeZone::UTC, "%-d %b %Y %H:%M:%S"),
            "Wed 16 Dec 2026 00:15:14"
        );
    }
}
