use crate::{
    fixtures::{self, Fixture},
    metrics::measure,
};
use irafiles::{Backend, Detail, list_with, scan_with};
use std::{hint::black_box, io, path::Path};

fn measure_root(csv: &mut String, root: &Path, n: usize, profile: &str) -> io::Result<()> {
    let reference = list_with(root, Backend::Standard)?;
    assert_eq!(reference.len(), n);
    let native = list_with(root, Backend::Native)?;
    assert_eq!(native.len(), n);
    for (a, b) in reference.iter().zip(&native) {
        assert_eq!(
            (a.path.as_os_str(), a.kind, a.bytes),
            (b.path.as_os_str(), b.kind, b.bytes)
        );
    }
    drop((native, reference));
    for (name, backend) in [("std", Backend::Standard), ("nt", Backend::Native)] {
        let case = format!("{profile}_{name}");
        measure(csv, &format!("{case}_first"), n, || {
            let mut reader = scan_with(root, Detail::Basic, backend)?;
            let first = reader.next().transpose()?;
            Ok((reader, first))
        })?;
        measure(csv, &format!("{case}_sizes"), n, || {
            let mut count = 0usize;
            for entry in scan_with(root, Detail::Sizes, backend)? {
                let e = entry?;
                black_box((e.name, e.kind, e.bytes));
                count += 1;
            }
            Ok(count)
        })?;
        measure(csv, &format!("{case}_list"), n, || list_with(root, backend))?;
        eprintln!("Completed {case} ({n})");
    }
    Ok(())
}

#[cfg(feature = "profile-memory")]
pub fn prepared(root: &Path) -> io::Result<String> {
    let mut csv = format!("{}\n", crate::MODE.1);
    measure_root(&mut csv, root, 1_000_000, "mixed")?;
    Ok(csv)
}

pub fn run(full: bool, million: bool) -> io::Result<String> {
    let mut csv = format!("{}\n", crate::MODE.1);
    let sizes: &[usize] = match (full, million) {
        (true, true) => &[1_000_000],
        (true, false) => &[100, 1000, 10_000, 100_000],
        _ => &[100],
    };
    for &n in sizes {
        let mut data = Fixture::new(n)?;
        measure_root(&mut csv, &data.root, n, "mixed")?;
        // Reuse the million-entry fixture without instrumenting the timed executable.
        // The child only reads the tree. The creator retains exclusive cleanup ownership.
        #[cfg(not(feature = "profile-memory"))]
        if million && full {
            let status = std::process::Command::new("cargo")
                .args([
                    "bench",
                    "--offline",
                    "--bench",
                    "engine",
                    "--features",
                    "profile-memory",
                    "--",
                    "--prepared-million",
                ])
                .arg(&data.root)
                .status()?;
            if !status.success() {
                return Err(io::Error::other("Allocation benchmark failed"));
            }
        }
        data.clean()?;
    }
    if !million {
        let n = if full { 10_000 } else { 100 };
        for profile in ["short", "long", "folders"] {
            let mut data = match profile {
                "short" => Fixture::custom(n, |i| format!("{i:05}"), |_| false)?,
                "long" => Fixture::custom(
                    n,
                    |i| format!("{}-{}", "segment".repeat(24), fixtures::name(i)),
                    |i| i.is_multiple_of(10),
                )?,
                _ => Fixture::custom(n, fixtures::name, |i| !i.is_multiple_of(10))?,
            };
            measure_root(&mut csv, &data.root, n, profile)?;
            data.clean()?;
        }
    }
    Ok(csv)
}
