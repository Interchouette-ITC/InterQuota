use super::{parse_usage, percentage};

#[test]
fn credits_use_the_float_next_reset_date() {
    let body = serde_json::json!({
        "nextDateReset": 1.788_220_8E9,
        "usageBreakdownList": [{
            "resourceType": "CREDIT",
            "currentUsageWithPrecision": 25.0,
            "usageLimitWithPrecision": 100.0,
            "nextDateReset": 1.788_220_8E9
        }]
    });
    let usage = parse_usage(&body);
    assert_eq!(usage.windows[0].resets_at, Some(1_788_220_800));
}

#[test]
fn credit_percentage_rounds_at_half_and_clamps() {
    assert_eq!(percentage(Some(8.0), Some(3.0)), Some(63));
    assert_eq!(percentage(Some(8.0), Some(9.0)), Some(0));
    assert_eq!(percentage(Some(8.0), Some(-1.0)), Some(100));
    assert_eq!(percentage(Some(f64::MIN_POSITIVE), Some(f64::MAX)), Some(0));
}
