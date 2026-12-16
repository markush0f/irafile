use crate::fixtures::name;
use irafiles::Index;
#[cfg(not(feature = "profile-memory"))]
use irafiles::Query;
use std::{fmt::Write, hint::black_box, io, time::Instant};

// Generate a deterministic flat IRAFIDX1 cache to exercise the production
// loader without creating a million files for each search experiment.
fn snapshot(n: usize) -> io::Result<Index> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("cache");
    let mut data = b"IRAFIDX1".to_vec();
    let mut text = |s: &str| {
        data.push(0);
        data.extend((s.len() as u32).to_le_bytes());
        data.extend(s.as_bytes());
    };
    text(dir.path().to_str().ok_or(io::ErrorKind::InvalidInput)?);
    data.extend((n as u32).to_le_bytes());
    let offset = data.len();
    data.extend([0; 4]);
    let mut size = 0u32;
    for i in 0..n {
        let label = name(i);
        size += label.len() as u32;
        data.extend(u32::MAX.to_le_bytes());
        data.push(u8::from(i % 10 != 0));
        data.extend([0; 25]);
        data.extend((label.len() as u32).to_le_bytes());
        data.extend(label.as_bytes());
    }
    data[offset..offset + 4].copy_from_slice(&size.to_le_bytes());
    for id in 0..n as u32 {
        data.extend(id.to_le_bytes());
    }
    data.extend(crc32fast::hash(&data).to_le_bytes());
    std::fs::write(&path, data)?;
    Index::load(dir.path(), path)
}

#[cfg(all(windows, feature = "profile-memory"))]
pub fn cache(full: bool) -> io::Result<String> {
    let n = if full { 100_000 } else { 1_000 };
    let index = snapshot(n)?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("snapshot");
    let mut samples = [[0u128; 31]; 2];
    for round in 0..32 {
        let start = Instant::now();
        index.save(&path)?;
        let save = start.elapsed().as_nanos();
        let start = Instant::now();
        let loaded = black_box(Index::load(index.root(), &path)?);
        let load = start.elapsed().as_nanos();
        assert_eq!(loaded.len(), n);
        assert!(
            loaded
                .search(Default::default())
                .enumerate()
                .all(|(i, hit)| hit.name() == name(i).as_str())
        );
        if round != 0 {
            samples[0][round - 1] = save;
            samples[1][round - 1] = load;
        }
    }
    let save = crate::counter::profile(|| index.save(&path).unwrap());
    let load = crate::counter::profile(|| Index::load(index.root(), &path).unwrap());
    let mut out = String::from("case,n,median_ns,p95_ns,calls,retained_bytes,peak_bytes\n");
    for ((label, (calls, retained, peak)), mut row) in
        [("save", save), ("load", load)].into_iter().zip(samples)
    {
        row.sort_unstable();
        writeln!(
            out,
            "{label},{n},{},{},{calls},{retained},{peak}",
            row[15], row[29]
        )
        .unwrap();
    }
    Ok(out)
}

#[cfg(not(feature = "profile-memory"))]
pub fn run(full: bool) -> io::Result<String> {
    let n = if full { 1_000_000 } else { 1000 };
    let index = snapshot(n)?;
    let cases = [
        "-file",
        "ile",
        "absent",
        "-",
        "012",
        "\u{6771}\u{4eac}",
        "000003",
        "-a",
        "999999-",
        "",
    ];
    let mut out = String::from("case,n,hits,median_ns,p95_ns\n");
    let mut times = [[0u128; 31]; 10];
    let expected = cases.map(|needle| {
        index
            .search(Query::default())
            .filter(|h| h.name().to_str().unwrap().contains(needle))
            .count()
    });
    for round in 0..32 {
        for offset in 0..cases.len() {
            let i = (offset + round) % cases.len();
            let query = Query {
                contains: Some(black_box(cases[i])),
                ..Default::default()
            };
            let start = Instant::now();
            let hits = black_box(index.search(query).count());
            let elapsed = start.elapsed().as_nanos();
            assert_eq!(hits, expected[i]);
            if round > 0 {
                times[i][round - 1] = elapsed;
            }
        }
    }
    for (i, mut row) in times.into_iter().enumerate() {
        row.sort_unstable();
        writeln!(
            out,
            "contains_{i},{n},{},{},{}",
            expected[i], row[15], row[29]
        )
        .unwrap();
    }
    let patterns = [
        ("000*", 1000),
        ("0000??-file", 25),
        ("*file", n / 4),
        ("*\u{6771}\u{4eac}*", n / 4),
        ("000001*", 1),
        ("z*", 0),
        ("000001-a\u{f1}o", 1),
    ];
    let mut samples = [[0u128; 31]; 7];
    for round in 0..32 {
        for offset in 0..patterns.len() {
            let i = (round + offset) % patterns.len();
            let (pattern, expected) = patterns[i];
            let start = Instant::now();
            let hits = black_box(
                index
                    .search_glob(Query::default(), black_box(pattern), false)
                    .count(),
            );
            let elapsed = start.elapsed().as_nanos();
            assert_eq!(hits, expected);
            if round > 0 {
                samples[i][round - 1] = elapsed;
            }
        }
    }
    for (i, mut row) in samples.into_iter().enumerate() {
        row.sort_unstable();
        writeln!(
            out,
            "glob_{i},{n},{},{},{}",
            patterns[i].1, row[15], row[29]
        )
        .unwrap();
    }
    Ok(out)
}
