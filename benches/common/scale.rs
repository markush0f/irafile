use crate::{
    counter,
    fixtures::{Fixture, name},
};
use irafiles::{Index, Query};
use std::{fmt::Write, hint::black_box, io, time::Instant};

pub fn run(n: usize) -> io::Result<String> {
    let mut fixture = Fixture::new(n)?;
    let root = &fixture.root;
    let mut error = None;
    let (calls, retained, peak) = counter::profile(|| match Index::build(root) {
        Ok(index) => Some(index),
        Err(e) => {
            error = Some(e);
            None
        }
    });
    if let Some(error) = error {
        return Err(error);
    }
    let index = Index::build(root)?;
    assert_eq!(index.len(), n);
    assert!(index.skipped().is_empty());
    let mut samples = [[0u128; 31]; 2];
    for i in 0..32 {
        let target = name((i * 7919 + n / 2) % n);
        for j in 0..2 {
            let strategy = (i + j) % 2;
            let start = Instant::now();
            let hit = black_box(if strategy == 0 {
                index
                    .search(Query::default())
                    .find(|h| h.name() == target.as_str())
            } else {
                index
                    .search(Query {
                        name: Some(target.as_ref()),
                        ..Default::default()
                    })
                    .next()
            });
            let elapsed = start.elapsed().as_nanos();
            assert_eq!(hit.unwrap().path(), root.join(&target));
            if i > 0 {
                samples[strategy][i - 1] = elapsed;
            }
        }
    }
    let mut csv =
        String::from("case,n,median_ns,p95_ns,calls,retained_bytes,peak_bytes,bytes_per_entry\n");
    for (label, mut row) in ["linear", "binary"].into_iter().zip(samples) {
        row.sort_unstable();
        writeln!(
            csv,
            "{label},{n},{},{},{calls},{retained},{peak},{:.3}",
            row[15],
            row[29],
            retained as f64 / n as f64
        )
        .unwrap();
    }
    #[cfg(windows)]
    {
        let cache = tempfile::tempdir()?;
        let path = cache.path().join("snapshot");
        index.save(&path)?;
        let mut loads = [0u128; 31];
        let mut partial = [0u128; 31];
        for i in 0..32 {
            let start = Instant::now();
            let loaded = Index::load(root, &path)?;
            let elapsed = start.elapsed().as_nanos();
            assert_eq!(loaded.len(), n);
            let query = Query {
                contains: Some("-file"),
                ..Default::default()
            };
            let start = Instant::now();
            let count = black_box(loaded.search(query).count());
            let scan = start.elapsed().as_nanos();
            assert_eq!(count, n.div_ceil(4));
            if i > 0 {
                loads[i - 1] = elapsed;
                partial[i - 1] = scan;
            }
        }
        let (load_calls, load_retained, load_peak) =
            counter::profile(|| Index::load(root, &path).unwrap());
        for (case, mut times, c, r, p) in [
            ("load", loads, load_calls, load_retained, load_peak),
            ("substring", partial, calls, retained, peak),
        ] {
            times.sort_unstable();
            writeln!(
                csv,
                "{case},{n},{},{},{c},{r},{p},{:.3}",
                times[15],
                times[29],
                r as f64 / n as f64
            )
            .unwrap();
        }
    }
    fixture.clean()?;
    Ok(csv)
}
