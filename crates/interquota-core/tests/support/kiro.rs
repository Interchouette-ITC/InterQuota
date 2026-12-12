use super::percentage;

#[test]
fn credit_percentage_rounds_at_half_and_clamps() {
    assert_eq!(percentage(Some(8.0), Some(3.0)), Some(63));
    assert_eq!(percentage(Some(8.0), Some(9.0)), Some(0));
    assert_eq!(percentage(Some(8.0), Some(-1.0)), Some(100));
    assert_eq!(percentage(Some(f64::MIN_POSITIVE), Some(f64::MAX)), Some(0));
}
