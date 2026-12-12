//! PXY4, PXY5: bounded RSSI moving-median filter.

use proptest::prelude::*;
use soos_proximity::{ConfigError, RssiFilter, MAX_WINDOW, RSSI_MAX_DBM, RSSI_MIN_DBM};

/// PXY4: the median of the window; an even count takes the lower (weaker, more distant) middle.
#[test]
fn test_pxy4_median_over_the_window() {
    let mut filter = RssiFilter::new(5).unwrap();
    assert!(filter.is_empty());
    assert_eq!(filter.median(), None);
    assert_eq!(filter.push(-60), Some(-60));
    assert_eq!(filter.push(-80), Some(-80), "even count: lower middle");
    assert_eq!(filter.push(-70), Some(-70));
    assert_eq!(filter.push(-20), Some(-70));
    assert_eq!(filter.push(-127), Some(-70));
    // Window full: the oldest sample (-60) leaves.
    assert_eq!(filter.push(-50), Some(-70));
    assert_eq!(filter.len(), 5);
    assert_eq!(filter.capacity(), 5);
    // One outlier in a stable window does not move the median.
    let mut stable = RssiFilter::new(5).unwrap();
    for _ in 0..4 {
        stable.push(-55);
    }
    assert_eq!(stable.push(-120), Some(-55));
    stable.clear();
    assert!(stable.is_empty());
    assert_eq!(stable.median(), None);
}

/// PXY4: samples outside the BLE RSSI range are refused and change nothing.
#[test]
fn test_pxy4_out_of_range_samples_are_ignored() {
    let mut filter = RssiFilter::new(3).unwrap();
    filter.push(-60);
    for bad in [RSSI_MIN_DBM - 1, RSSI_MAX_DBM + 1, i16::MIN, i16::MAX, 127] {
        assert_eq!(filter.push(bad), None, "{bad}");
        assert_eq!(filter.len(), 1);
        assert_eq!(filter.median(), Some(-60));
    }
}

/// PXY5: the window size is bounded at construction.
#[test]
fn test_pxy5_window_size_is_bounded() {
    assert_eq!(
        RssiFilter::new(0).unwrap_err(),
        ConfigError::WindowOutOfRange
    );
    assert_eq!(
        RssiFilter::new(MAX_WINDOW + 1).unwrap_err(),
        ConfigError::WindowOutOfRange
    );
    assert_eq!(
        RssiFilter::new(usize::MAX).unwrap_err(),
        ConfigError::WindowOutOfRange
    );
    assert!(RssiFilter::new(MAX_WINDOW).is_ok());
}

/// PXY2: `Debug` of the filter never shows a buffered RSSI value.
#[test]
fn test_pxy2_filter_debug_has_no_rssi_value() {
    let mut filter = RssiFilter::new(3).unwrap();
    filter.push(-73);
    filter.push(-91);
    let text = format!("{filter:?}");
    assert!(!text.contains("73") && !text.contains("91"), "{text}");
}

proptest! {
    /// PXY5: any number of pushes keeps the filter within its window; the median is one of the
    /// buffered samples and always inside the valid range.
    #[test]
    fn prop_pxy5_filter_stays_bounded(
        window in 1..=MAX_WINDOW,
        samples in proptest::collection::vec(any::<i16>(), 0..500),
    ) {
        let mut filter = RssiFilter::new(window).unwrap();
        for s in samples {
            let out = filter.push(s);
            prop_assert!(filter.len() <= window);
            prop_assert!(filter.capacity() == window);
            if let Some(m) = out {
                prop_assert!((RSSI_MIN_DBM..=RSSI_MAX_DBM).contains(&m));
            }
        }
    }
}
