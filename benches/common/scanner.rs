use crate::fixtures::{Fixture, name};
use std::{fs, hint::black_box, io, path::Path};

// Consume entries without retaining the directory contents or printing.
fn walk(root: &Path, sizes: bool) -> io::Result<usize> {
    let mut count = 0;
    for item in fs::read_dir(root)? {
        let item = item?;
        let kind = item.file_type()?;
        let bytes = if sizes && kind.is_file() {
            Some(item.metadata()?.len())
        } else {
            None
        };
        black_box((item.file_name(), kind, bytes));
        count += 1;
    }
    Ok(count)
}

fn verify(root: &Path, count: usize) -> io::Result<()> {
    use irafiles::Kind;
    let entries = irafiles::list(root)?;
    assert_eq!(entries.len(), count);
    // Derive the expected order from the generator independently of the engine.
    let dirs = (0..count).step_by(10);
    let files = (0..count).filter(|i| i % 10 != 0);
    for (entry, i) in entries.iter().zip(dirs.chain(files)) {
        assert_eq!(entry.path, root.join(name(i)));
        let (kind, bytes) = match i % 10 {
            0 => (Kind::Directory, None),
            2 | 4 | 6 | 8 => (Kind::File, Some(0)),
            _ => (Kind::File, Some(3)),
        };
        assert_eq!(entry.kind, kind);
        assert_eq!(entry.bytes, bytes);
    }
    assert_eq!(walk(root, false)?, count);
    assert_eq!(walk(root, true)?, count);
    Ok(())
}

pub fn run(csv: &mut String, scan_csv: &mut String, n: usize) -> io::Result<()> {
    use irafiles::{Detail, scan};
    let mut data = Fixture::new(n)?;
    let root = &data.root;
    verify(root, n)?;
    crate::metrics::measure(csv, "first", n, || {
        let mut dir = fs::read_dir(root)?;
        let item = dir.next().transpose()?;
        assert_eq!(item.is_some(), n > 0);
        let first = item
            .map(|e| Ok::<_, io::Error>((e.file_name(), e.file_type()?)))
            .transpose()?;
        // Return the iterator so directory closure falls outside the timed interval.
        Ok((dir, first))
    })?;
    crate::metrics::measure(csv, "basic", n, || walk(root, false))?;
    crate::metrics::measure(csv, "sizes", n, || walk(root, true))?;
    crate::metrics::measure(csv, "list", n, || irafiles::list(root))?;
    // Reuse labels to compare the two CSV files without changing the baselines.
    crate::metrics::measure(scan_csv, "first", n, || {
        let mut dir = scan(root, Detail::Basic)?;
        let first = dir.next().transpose()?;
        assert_eq!(first.is_some(), n > 0);
        Ok((dir, first))
    })?;
    for (label, detail) in [("basic", Detail::Basic), ("sizes", Detail::Sizes)] {
        crate::metrics::measure(scan_csv, label, n, || {
            let mut count = 0;
            for item in scan(root, detail)? {
                let item = item?;
                black_box((item.name, item.kind, item.bytes));
                count += 1;
            }
            Ok(count)
        })?;
        assert_eq!(
            scan(root, detail)?.try_fold(0, |n, item| item.map(|_| n + 1))?,
            n
        );
    }
    verify(root, n)?;
    data.clean()
}
