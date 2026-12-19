use crate::fixtures::Fixture;
use irafiles::{Detail, Entry, list, scan};
use std::{fmt::Write, hint::black_box, io, path::Path, time::Instant};

// Keep the pre-optimization scanner as a control for the sorting strategy.
fn previous(root: &Path) -> io::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    for item in scan(root, Detail::Sizes)? {
        let item = item?;
        entries.push(Entry {
            path: item.path(),
            kind: item.kind,
            bytes: item.bytes,
            modified: item.modified,
            created: item.created,
            attributes: item.attributes,
        });
    }
    entries.sort_unstable_by(|a, b| a.kind.cmp(&b.kind).then_with(|| a.path.cmp(&b.path)));
    Ok(entries)
}

fn timed<T>(work: impl FnOnce() -> T) -> (u128, T) {
    let start = Instant::now();
    let value = black_box(work());
    (start.elapsed().as_nanos(), value)
}

fn sample(root: &Path, n: usize, reverse: bool) -> io::Result<[u128; 5]> {
    let old = || previous(root);
    let new = || list(root);
    let (a, b) = if reverse {
        let b = timed(new);
        (timed(old), b)
    } else {
        (timed(old), timed(new))
    };
    let (old_ns, old_result) = a;
    let (new_ns, new_result) = b;
    let old_result = old_result?;
    let new_result = new_result?;
    assert_eq!(old_result.len(), n);
    assert_eq!(new_result.len(), n);
    for (x, y) in old_result.iter().zip(&new_result) {
        assert_eq!((&x.path, x.kind, x.bytes), (&y.path, y.kind, y.bytes));
    }
    drop((old_result, new_result));

    // Use a separate pass to keep stage timers out of the paired comparison.
    let (read_ns, entries) = timed(|| -> io::Result<_> {
        let mut entries = Vec::new();
        let mut directories = Vec::new();
        for item in scan(root, Detail::Sizes)? {
            let item = item?;
            let group = if item.kind == irafiles::Kind::Directory {
                &mut directories
            } else {
                &mut entries
            };
            group.push(Entry {
                path: item.name.into(),
                kind: item.kind,
                bytes: item.bytes,
                modified: item.modified,
                created: item.created,
                attributes: item.attributes,
            });
        }
        Ok((entries, directories))
    });
    let (mut entries, mut directories) = entries?;
    assert_eq!(entries.len() + directories.len(), n);
    let (sort_ns, ()) = timed(|| {
        directories.sort_unstable_by(|a, b| a.path.as_os_str().cmp(b.path.as_os_str()));
        entries.sort_unstable_by(|a, b| {
            a.kind
                .cmp(&b.kind)
                .then_with(|| a.path.as_os_str().cmp(b.path.as_os_str()))
        });
        let count = directories.len();
        entries.extend(directories);
        entries.rotate_right(count);
    });
    let (paths_ns, ()) = timed(|| {
        for entry in &mut entries {
            let mut path = std::path::PathBuf::with_capacity(
                root.as_os_str().len() + entry.path.as_os_str().len() + 1,
            );
            path.push(root);
            path.push(&entry.path);
            entry.path = path;
        }
    });
    black_box(&entries);
    Ok([old_ns, new_ns, read_ns, paths_ns, sort_ns])
}

pub fn run(full: bool) -> io::Result<String> {
    let mut csv = String::from("case,n,median_ns,p95_ns\n");
    let sizes: &[usize] = if full { &[10_000, 100_000] } else { &[100] };
    for &n in sizes {
        let mut fixture = Fixture::new(n)?;
        sample(&fixture.root, n, true)?;
        let mut series = [[0; 31]; 5];
        for i in 0..31 {
            let values = sample(&fixture.root, n, i % 2 == 1)?;
            for (row, value) in series.iter_mut().zip(values) {
                row[i] = value;
            }
        }
        fixture.clean()?;
        eprintln!(
            "{n} entries, median paired change: {:+.2} %",
            crate::analysis::paired_change(&series[0], &series[1])?
        );
        for (case, mut row) in ["path_order", "list", "enumerate", "expand", "name_order"]
            .into_iter()
            .zip(series)
        {
            row.sort_unstable();
            writeln!(csv, "{case},{n},{},{}", row[15], row[29]).unwrap();
        }
    }
    Ok(csv)
}
