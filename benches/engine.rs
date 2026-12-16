#[cfg(all(windows, feature = "profile-memory"))]
#[path = "common/copy.rs"]
mod copy;
#[cfg(feature = "profile-memory")]
#[path = "common/counter.rs"]
mod counter;
#[cfg(not(feature = "profile-memory"))]
#[path = "common/diagnose.rs"]
mod diagnose;
#[path = "common/fixtures.rs"]
mod fixtures;
#[cfg(all(windows, not(feature = "profile-memory")))]
#[path = "common/interactive.rs"]
mod interactive;
#[cfg(windows)]
#[path = "common/matrix.rs"]
mod matrix;
#[path = "common/memory.rs"]
mod memory;
#[path = "common/metrics.rs"]
mod metrics;
#[path = "common/paths.rs"]
mod paths;
#[cfg(windows)]
#[path = "common/queries.rs"]
mod queries;
#[cfg(all(windows, not(feature = "profile-memory")))]
#[path = "common/refresh.rs"]
mod refresh;
#[cfg(all(windows, not(feature = "profile-memory")))]
#[path = "common/resident.rs"]
mod resident;
#[cfg(feature = "profile-memory")]
#[path = "common/scale.rs"]
mod scale;
#[path = "common/scanner.rs"]
mod scanner;

#[path = "common/analysis.rs"]
mod analysis;
use std::{fs, io, path::PathBuf, process::Command, time::SystemTime};

#[cfg(feature = "profile-memory")]
const MODE: (&str, &str, [&str; 2]) = (
    "allocations",
    "case,n,calls,retained_bytes,peak_bytes",
    ["peak_bytes", "calls"],
);
#[cfg(not(feature = "profile-memory"))]
const MODE: (&str, &str, [&str; 2]) = (
    "timing",
    "case,n,median_ns,p95_ns,entries_s,cpu_batch_ns,mean_ns,stddev_ns,p99_ns,median_low_ns,median_high_ns",
    ["median_ns", "p95_ns"],
);

fn git(args: &[&str]) -> Option<String> {
    let output = Command::new("git").args(args).output().ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

// Keep local runs separate from versioned baselines.
fn save(csv: &str, full: bool, suffix: &str) -> io::Result<()> {
    use io::Write;
    let mut revision = git(&["rev-parse", "HEAD"]).unwrap_or_else(|| "unknown".into());
    if !git(&["status", "--porcelain"]).is_some_and(|s| s.is_empty()) {
        revision.push_str("-dirty");
    }
    let dir = PathBuf::from("benchmarks/history").join(revision);
    fs::create_dir_all(&dir)?;
    let timestamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_nanos();
    let scope = if full { "full" } else { "quick" };
    let path = dir.join(format!("{timestamp}-{scope}-{}{suffix}.csv", MODE.0));
    fs::File::create_new(&path)?.write_all(csv.as_bytes())?;
    eprintln!("Saved to {}", path.display());
    Ok(())
}

#[cfg(all(windows, not(feature = "profile-memory")))]
#[path = "common/windows.rs"]
mod windows;

fn main() -> io::Result<()> {
    #[cfg(all(windows, not(feature = "profile-memory")))]
    if std::env::args_os()
        .nth(1)
        .is_some_and(|s| s == "--resident-child")
    {
        return resident::child();
    }
    #[cfg(all(windows, feature = "profile-memory"))]
    if std::env::args_os()
        .nth(1)
        .is_some_and(|s| s == "--prepared-million")
    {
        let root = std::env::args_os()
            .nth(2)
            .ok_or(io::ErrorKind::InvalidInput)?;
        let csv = matrix::prepared(std::path::Path::new(&root))?;
        print!("{csv}");
        save(&csv, true, "-million")?;
        return Ok(());
    }
    let mode = std::env::args().nth(1).unwrap_or_default();
    if matches!(
        mode.as_str(),
        "--interactive"
            | "--resident"
            | "--refresh"
            | "--queries"
            | "--cache"
            | "--copy"
            | "--scale"
            | "--diagnose"
            | "--windows"
            | "--paths"
            | "--batches"
            | "--matrix"
            | "--million"
    ) {
        let flags: Vec<_> = std::env::args()
            .skip(2)
            .filter(|a| a != "--bench")
            .collect();
        let full = match flags.as_slice() {
            [] => false,
            [flag] if flag == "--full" => true,
            _ => return Err(io::Error::other("Only --full is supported in this mode")),
        };
        let csv = match mode.as_str() {
            #[cfg(windows)]
            "--matrix" | "--million" => matrix::run(full, mode == "--million")?,
            "--paths" => paths::run(full)?,
            #[cfg(feature = "profile-memory")]
            "--scale" => scale::run(if full { 1_000_000 } else { 100 })?,
            #[cfg(not(feature = "profile-memory"))]
            "--diagnose" => diagnose::run(full)?,
            #[cfg(all(windows, not(feature = "profile-memory")))]
            "--windows" => windows::run(full)?,
            #[cfg(all(windows, not(feature = "profile-memory")))]
            "--batches" => windows::batches(full)?,
            #[cfg(all(windows, not(feature = "profile-memory")))]
            "--interactive" => interactive::run(full)?,
            #[cfg(all(windows, not(feature = "profile-memory")))]
            "--resident" => resident::run(full)?,
            #[cfg(all(windows, not(feature = "profile-memory")))]
            "--refresh" => refresh::run(full)?,
            #[cfg(all(windows, not(feature = "profile-memory")))]
            "--queries" => queries::run(full)?,
            #[cfg(all(windows, feature = "profile-memory"))]
            "--cache" => queries::cache(full)?,
            #[cfg(all(windows, feature = "profile-memory"))]
            "--copy" => copy::run(full)?,
            _ => {
                return Err(io::Error::other(
                    "Unsupported mode for this platform or feature set",
                ));
            }
        };
        print!("{csv}");
        if !cfg!(debug_assertions) {
            save(&csv, full, &mode[1..])?;
        }
        return Ok(());
    }
    let mut full = false;
    let mut threshold = 10.0_f64;
    let mut current = None;
    let mut baseline = PathBuf::from(format!("benchmarks/{}.csv", MODE.0));
    let mut args = std::env::args().skip(1);
    let invalid = || {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "Usage: [--full | --compare CSV] [--baseline CSV] [--threshold percent]",
        )
    };
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--bench" => {}
            "--full" => full = true,
            "--compare" => current = Some(args.next().ok_or_else(invalid)?),
            "--baseline" => baseline = PathBuf::from(args.next().ok_or_else(invalid)?),
            "--threshold" => {
                threshold = args
                    .next()
                    .ok_or_else(invalid)?
                    .parse()
                    .map_err(|_| invalid())?
            }
            _ => return Err(invalid()),
        }
    }
    if !threshold.is_finite() || threshold < 0.0 || (full && current.is_some()) {
        return Err(invalid());
    }
    let csv = if let Some(path) = current {
        fs::read_to_string(path)?
    } else {
        // Keep cargo test --all-targets from creating 100,000 files.
        let mut csv = format!("{}\n", MODE.1);
        let mut scan_csv = csv.clone();
        for n in [0, 100, 1000, 10000, 100000] {
            if full || n <= 100 {
                scanner::run(&mut csv, &mut scan_csv, n)?;
            }
        }
        memory::run(&mut csv, if full { 1_000_000 } else { 1_000 })?;
        print!("{csv}");
        eprintln!("Scan results\n{scan_csv}");
        if !cfg!(debug_assertions) {
            save(&csv, full, "")?;
            save(&scan_csv, full, "-scan")?;
        }
        let reference = csv
            .lines()
            .filter(|line| !line.starts_with("list,") && !line.starts_with("memory,"))
            .collect::<Vec<_>>()
            .join("\n");
        for alert in analysis::compare(&reference, &scan_csv, MODE.2, threshold)? {
            eprintln!("scan vs std::fs: {alert}");
        }
        if !full {
            return Ok(());
        }
        csv
    };
    let alerts = analysis::compare(&fs::read_to_string(baseline)?, &csv, MODE.2, threshold)?;
    eprintln!("{} changes above {threshold}% to review", alerts.len());
    for alert in alerts {
        eprintln!("{alert}");
    }
    Ok(())
}
