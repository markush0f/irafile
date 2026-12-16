use irafiles::{Engine, Index, Location, Query};
use std::{
    fmt::Write,
    fs, io,
    sync::Arc,
    time::{Duration, Instant},
};

fn equivalent(left: &Index, right: &Index) -> bool {
    let rows = |index: &Index| {
        index
            .search(Query::default())
            .map(|hit| (hit.path(), hit.kind(), hit.bytes(), hit.modified()))
            .collect::<Vec<_>>()
    };
    rows(left) == rows(right)
}

pub fn run(full: bool) -> io::Result<String> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let branches = if full { 32 } else { 4 };
    let files = if full { 320 } else { 25 };
    for i in 0..branches {
        let path = root.join(format!("branch-{i}"));
        fs::create_dir(&path)?;
        for j in 0..files {
            fs::write(path.join(format!("item-{j}")), [])?;
        }
    }
    let wait = Duration::from_secs(30);
    let engine = Arc::new(Engine::new(1 << 20, wait)?);
    let mut tracked = vec![engine.track(root.to_owned(), Location::Local)?.wait(wait)?];
    let partitioned = engine
        .track_partitioned(root.to_owned(), Location::Local)?
        .wait(wait)?;
    assert_eq!(partitioned.watched_branches(), branches);
    tracked.push(partitioned);
    let mut out = String::from("case,branches,files_per_branch,median_ns,p95_ns\n");
    for (count, label) in [(1, "one"), (branches, "all")] {
        let mut samples = vec![[0u128; 31]; tracked.len()];
        for round in 0..32 {
            for offset in 0..count {
                let item = root.join(format!("branch-{}/item-0", (round + offset) % branches));
                fs::write(&item, vec![1; round + count])?;
            }
            for j in 0..tracked.len() {
                let i = (round + j) % tracked.len();
                let mut tree = tracked.remove(i);
                let start = Instant::now();
                let previous = tree.snapshot();
                loop {
                    tree = engine.update(tree)?.wait(wait)?;
                    if !Arc::ptr_eq(&previous, &tree.snapshot()) {
                        break;
                    }
                    if start.elapsed() > wait {
                        return Err(io::ErrorKind::TimedOut.into());
                    }
                }
                let elapsed = start.elapsed().as_nanos();
                tracked.insert(i, tree);
                if round > 0 {
                    samples[i][round - 1] = elapsed;
                }
            }
            let reference = Index::build(root)?;
            for tree in &tracked {
                assert!(equivalent(&tree.snapshot(), &reference));
            }
        }
        for (name, mut row) in ["full", "partitioned"].into_iter().zip(samples) {
            row.sort_unstable();
            writeln!(
                out,
                "{label}_{name},{branches},{files},{},{}",
                row[15], row[29]
            )
            .unwrap();
        }
    }
    Ok(out)
}
