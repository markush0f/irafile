//! Measure fresh IraFiles directory requests on a prepared 100,000-entry fixture.
use irafiles::{Engine, Location};
use std::{
    io,
    path::Path,
    time::{Duration, Instant},
};

fn main() -> io::Result<()> {
    let path = std::env::args_os()
        .nth(1)
        .expect("Pass the fixture directory");
    let root = std::path::absolute(path)?;
    let engine = Engine::new(0, Duration::ZERO)?;
    measure(&root, &engine)?;
    let mut samples = [0.0; 31];
    for time in &mut samples {
        *time = measure(&root, &engine)?;
    }
    println!("round,ira_ms");
    for (i, time) in samples.iter().enumerate() {
        println!("{i},{time:.4}");
    }
    samples.sort_by(f64::total_cmp);
    eprintln!(
        "IraFiles median {:.4} ms p95 {:.4} ms",
        samples[15], samples[29]
    );
    Ok(())
}

fn measure(root: &Path, engine: &Engine) -> io::Result<f64> {
    let mut times = [Duration::ZERO; 9];
    for time in &mut times {
        let start = Instant::now();
        let view = engine
            .open(root.to_owned(), Location::Local)?
            .wait(Duration::from_secs(30))?;
        *time = start.elapsed();
        assert_eq!(view.len(), 100_000);
    }
    times.sort_unstable();
    Ok(times[4].as_secs_f64() * 1000.)
}
