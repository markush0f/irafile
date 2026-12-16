use std::{
    env,
    hint::black_box,
    io,
    path::PathBuf,
    time::{Duration, Instant},
};

fn measure(label: &str, mut run: impl FnMut() -> io::Result<usize>) -> io::Result<()> {
    let count = run()?;
    let mut times = [Duration::ZERO; 31];
    for time in &mut times {
        let start = Instant::now();
        let n = black_box(run()?);
        *time = start.elapsed();
        assert_eq!(n, count, "El contenido del directorio ha cambiado");
    }
    times.sort_unstable();
    println!(
        "{label} ({count}) mediana {:?}, p95 {:?}",
        times[15], times[29]
    );
    Ok(())
}

fn main() -> io::Result<()> {
    let root = PathBuf::from(env::args_os().nth(1).unwrap_or_else(|| ".".into()));
    measure("Listado ordenado con tamanos", || {
        Ok(black_box(irafiles::list(&root)?).len())
    })?;
    Ok(())
}
