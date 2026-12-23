use crate::fixtures::Fixture;
use irafiles::{Engine, Index, Kind, Location, Query, actions};
use std::{
    fmt::Write,
    hint::black_box,
    io,
    time::{Duration, Instant},
};

const WAIT: Duration = Duration::from_secs(30);
fn measure<T>(
    out: &mut String,
    label: &str,
    n: usize,
    mut run: impl FnMut() -> io::Result<T>,
    check: impl Fn(&T),
) -> io::Result<()> {
    let mut samples = [0u128; 31];
    check(&run()?);
    for elapsed in &mut samples {
        let start = Instant::now();
        let value = black_box(run()?);
        *elapsed = start.elapsed().as_nanos();
        check(&value);
    }
    samples.sort_unstable();
    writeln!(out, "{label},{n},{},{}", samples[15], samples[29]).unwrap();
    Ok(())
}

pub fn run(full: bool) -> io::Result<String> {
    let n = if full { 10000 } else { 100 };
    let mut fixture = Fixture::new(n)?;
    let root = &fixture.root;
    let mut out = String::from("case,n,median_ns,p95_ns\n");
    let new = || Engine::new(32 << 20, WAIT);
    measure(&mut out, "construct", 0, new, |_| {})?;
    measure(
        &mut out,
        "startup_first",
        n,
        || {
            let engine = new()?;
            let entries = engine.first(root.clone(), Location::Local, 1)?.wait(WAIT)?;
            Ok((engine, entries))
        },
        |v| assert_eq!(v.1.len(), 1),
    )?;
    let engine = new()?;
    measure(
        &mut out,
        "first_50",
        n,
        || engine.first(root.clone(), Location::Local, 50)?.wait(WAIT),
        |v| assert_eq!(v.len(), 50),
    )?;
    measure(
        &mut out,
        "open",
        n,
        || {
            engine.invalidate();
            engine.open(root.clone(), Location::Local)?.wait(WAIT)
        },
        |v| assert_eq!(v.entries().len(), n),
    )?;
    measure(
        &mut out,
        "cached_1000",
        n,
        || {
            for _ in 0..1000 {
                black_box(engine.cached(black_box(root)).unwrap());
            }
            Ok(())
        },
        |_| {},
    )?;
    measure(
        &mut out,
        "actions_1000",
        0,
        || {
            for _ in 0..1000 {
                black_box(actions(black_box(Kind::File)));
            }
            Ok(())
        },
        |_| {},
    )?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("index");
    let index = Index::build(root)?;
    index.save(&path)?;
    measure(
        &mut out,
        "build",
        n,
        || Index::build(root),
        |v| assert_eq!(v.len(), n),
    )?;
    measure(
        &mut out,
        "load",
        n,
        || Index::load(root, &path),
        |v| assert_eq!(v.len(), n),
    )?;
    measure(
        &mut out,
        "load_mapped",
        n,
        || {
            use std::os::windows::fs::OpenOptionsExt;
            let file = std::fs::OpenOptions::new()
                .read(true)
                .share_mode(1)
                .open(&path)?;
            // SAFETY: this fixture owns the snapshot, closed its writer and
            // excludes concurrent writes and replacement while the mapping lives.
            let map = unsafe { memmap2::Mmap::map(&file)? };
            Index::from_snapshot(root, &map)
        },
        |v| assert_eq!(v.len(), n),
    )?;
    let index = std::sync::Arc::new(index);
    measure(
        &mut out,
        "search_20",
        n,
        || {
            engine
                .search(
                    index.clone(),
                    Query {
                        contains: Some("-file"),
                        ..Query::default()
                    },
                    20,
                )?
                .wait(WAIT)
        },
        |v| assert_eq!(v.len(), 20),
    )?;
    let path = dir.path().join("sample.bmp");
    let mut image = vec![0u8; 54 + 256 * 256 * 3];
    let length = image.len() as u32;
    image[..2].copy_from_slice(b"BM");
    for (offset, n) in [(2, length), (10, 54), (14, 40), (18, 256), (22, 256)] {
        image[offset..offset + 4].copy_from_slice(&n.to_le_bytes());
    }
    image[26] = 1;
    image[28] = 24;
    std::fs::write(&path, image)?;
    for warm in [false, true] {
        measure(
            &mut out,
            if warm {
                "thumbnail_cached"
            } else {
                "thumbnail"
            },
            1,
            || {
                if !warm {
                    engine.invalidate();
                }
                engine
                    .thumbnail(path.clone(), 64, Location::Local)?
                    .wait(WAIT)
            },
            |v| assert!(!v.bgra.is_empty()),
        )?;
    }
    fixture.clean()?;
    Ok(out)
}
