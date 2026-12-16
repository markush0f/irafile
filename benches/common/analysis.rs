use std::io;

// Calculate ratios before sorting to preserve the pairs.
#[cfg(not(feature = "profile-memory"))]
pub fn paired_change(previous: &[u128; 31], current: &[u128; 31]) -> io::Result<f64> {
    if previous.contains(&0) {
        return Err(io::Error::other("Zero baseline duration"));
    }
    let mut ratios: [f64; 31] = std::array::from_fn(|i| current[i] as f64 / previous[i] as f64);
    ratios.sort_unstable_by(f64::total_cmp);
    Ok((ratios[15] - 1.0) * 100.0)
}

// With 31 observations p99 is the maximum. The median interval uses
// order statistics without assuming a normal distribution.
#[cfg(not(feature = "profile-memory"))]
pub fn summary(samples: &mut [u128; 31]) -> String {
    samples.sort_unstable();
    let mean = samples.iter().map(|&x| x as f64).sum::<f64>() / 31.0;
    let variance = samples
        .iter()
        .map(|&x| (x as f64 - mean).powi(2))
        .sum::<f64>()
        / 30.0;
    format!(
        "{mean:.2},{:.2},{},{},{}",
        variance.sqrt(),
        samples[30],
        samples[9],
        samples[21]
    )
}

type Key = (String, usize);
type Rows = std::collections::BTreeMap<Key, [u128; 2]>;

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Incompatible, incomplete or duplicate CSV data",
    )
}

// Only accept the simple numeric format produced by the benchmark.
fn parse(csv: &str, metrics: [&str; 2]) -> io::Result<Rows> {
    let mut lines = csv.trim_start_matches('\u{feff}').lines();
    let header: Vec<_> = lines.next().ok_or_else(invalid)?.split(',').collect();
    if !header.starts_with(&["case", "n"]) {
        return Err(invalid());
    }
    let column = |key: &str| header.iter().position(|&x| x == key).ok_or_else(invalid);
    let [a, b] = [column(metrics[0])?, column(metrics[1])?];
    let mut rows = Rows::new();
    for line in lines {
        let fields: Vec<_> = line.split(',').collect();
        if fields.len() != header.len() || fields[0].is_empty() {
            return Err(invalid());
        }
        let n = fields[1].parse().map_err(|_| invalid())?;
        let read = |i: usize| fields[i].parse::<u128>().map_err(|_| invalid());
        if rows
            .insert((fields[0].to_owned(), n), [read(a)?, read(b)?])
            .is_some()
        {
            return Err(invalid());
        }
    }
    if rows.is_empty() {
        return Err(invalid());
    }
    Ok(rows)
}

pub fn compare(
    reference: &str,
    current: &str,
    metrics: [&str; 2],
    threshold: f64,
) -> io::Result<Vec<String>> {
    let baseline = parse(reference, metrics)?;
    let new = parse(current, metrics)?;
    if baseline.keys().ne(new.keys()) || !threshold.is_finite() || threshold < 0.0 {
        return Err(invalid());
    }
    let mut alerts = Vec::new();
    for (key, old) in baseline {
        for (i, metric) in metrics.iter().enumerate() {
            let value = new[&key][i];
            let diff = (value as f64 - old[i] as f64) * 100.0;
            if diff > threshold * old[i] as f64 {
                let change = if old[i] == 0 {
                    "zero baseline".to_string()
                } else {
                    format!("+{:.1}%", diff / old[i] as f64)
                };
                alerts.push(format!(
                    "{} ({}) {metric}: {} -> {value} ({change})",
                    key.0, key.1, old[i]
                ));
            }
        }
    }
    Ok(alerts)
}
