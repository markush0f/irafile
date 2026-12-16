#[path = "../benches/common/analysis.rs"]
mod analysis;

const METRICS: [&str; 2] = ["median_ns", "p95_ns"];

#[test]
#[cfg(not(feature = "profile-memory"))]
fn paired_change_preserves_measurement_order() {
    // Both medians are 20, but the duration doubles in 16 of 31 pairs.
    let mut previous = [20; 31];
    previous[..15].fill(10);
    let mut current = [20; 31];
    current[15] = 40;
    assert_eq!(analysis::paired_change(&previous, &current).unwrap(), 100.0);
    assert!(analysis::paired_change(&[0; 31], &current).is_err());
}

const BASE: &str = "case,n,median_ns,p95_ns\nlist,100,100,200\n";

#[test]
#[cfg(not(feature = "profile-memory"))]
fn statistics_use_sample_deviation_and_ordered_ranks() {
    let mut samples = std::array::from_fn(|i| 31 - i as u128);
    assert_eq!(analysis::summary(&mut samples), "16.00,9.09,31,10,22");
    assert_eq!((samples[15], samples[29]), (16, 30));
    assert_eq!(analysis::summary(&mut [3; 31]), "3.00,0.00,3,3,3");
}

#[test]
fn threshold_is_exclusive_and_columns_can_move() {
    let current = "case,n,p95_ns,median_ns,mean_ns\nlist,100,221,110,120\n";
    let alerts = analysis::compare(BASE, current, METRICS, 10.0).unwrap();
    assert_eq!(alerts.len(), 1);
    assert!(alerts[0].contains("p95_ns"));
    assert!(
        analysis::compare(BASE, current, METRICS, 11.0)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn invalid_or_incomparable_series_are_rejected() {
    for data in [
        String::new(),
        BASE.replace("list", "basic"),
        BASE.replace("200", "NaN"),
        BASE.replace("median_ns", "mean_ns"),
        format!("{BASE}list,100,100,200\n"),
        format!("{BASE}list,200,100,200\n"),
    ] {
        assert!(analysis::compare(BASE, &data, METRICS, 10.0).is_err());
    }
}

#[test]
fn zero_baseline_does_not_produce_infinite_percentages() {
    let old = BASE.replace(",200", ",0");
    let alerts = analysis::compare(&old, BASE, METRICS, 10.0).unwrap();
    assert_eq!(alerts.len(), 1);
    assert!(alerts[0].contains("zero baseline"));
}

#[test]
fn original_references_round_trip_without_alerts() {
    for (csv, metrics) in [
        (include_str!("../benchmarks/timing.csv"), METRICS),
        (
            include_str!("../benchmarks/allocations.csv"),
            ["peak_bytes", "calls"],
        ),
    ] {
        assert!(
            analysis::compare(csv, csv, metrics, 0.0)
                .unwrap()
                .is_empty()
        );
    }
}
