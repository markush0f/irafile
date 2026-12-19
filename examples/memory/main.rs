use irafiles::{Entry, Kind};
use std::{ffi::OsString, hint::black_box, path::PathBuf};

struct Named {
    name: OsString,
    kind: Kind,
    bytes: Option<u64>,
}

fn copy_kind(kind: &Kind) -> Kind {
    match kind {
        Kind::Directory => Kind::Directory,
        Kind::File => Kind::File,
        Kind::Symlink => Kind::Symlink,
        Kind::Other => Kind::Other,
    }
}

struct Folder {
    root: PathBuf,
    items: Vec<Named>,
}

impl Folder {
    fn sample(root: PathBuf, count: usize) -> Self {
        let items = (0..count)
            .map(|i| {
                let prefix = ["file", "a\u{f1}o", "\u{6771}\u{4eac}", "\u{1f4c1}"][i % 4];
                let (kind, bytes) = match i % 5 {
                    0 => (Kind::Directory, None),
                    1 => (Kind::File, Some(0)),
                    _ => (Kind::File, Some(i as u64)),
                };
                Named {
                    name: format!("{prefix}-{i:06}").into(),
                    kind,
                    bytes,
                }
            })
            .collect();
        Self { root, items }
    }

    fn full(&self) -> Vec<Entry> {
        self.items
            .iter()
            .map(|item| Entry {
                path: self.root.join(&item.name),
                kind: copy_kind(&item.kind),
                bytes: item.bytes,
                modified: None,
                created: None,
                attributes: 0,
            })
            .collect()
    }

    fn compact(&self) -> Self {
        Self {
            root: self.root.clone(),
            items: self
                .items
                .iter()
                .map(|item| Named {
                    name: item.name.clone(),
                    kind: copy_kind(&item.kind),
                    bytes: item.bytes,
                })
                .collect(),
        }
    }

    fn verify(&self, entries: &[Entry]) {
        assert_eq!(entries.len(), self.items.len());
        for (item, entry) in self.items.iter().zip(entries) {
            assert_eq!(entry.path.parent(), Some(self.root.as_path()));
            assert_eq!(entry.path.file_name(), Some(item.name.as_os_str()));
            assert_eq!(entry.kind, item.kind);
            assert_eq!(entry.bytes, item.bytes);
        }
    }
}

#[cfg(not(feature = "profile-memory"))]
fn measure<T>(label: &str, mut work: impl FnMut() -> T) {
    use std::time::{Duration, Instant};
    drop(black_box(work()));
    let mut samples = [Duration::ZERO; 31];
    for sample in &mut samples {
        let start = Instant::now();
        let value = black_box(work());
        *sample = start.elapsed();
        drop(value);
    }
    samples.sort_unstable();
    println!("{label}: {:?} / {:?}", samples[15], samples[29]);
}

#[cfg(feature = "profile-memory")]
mod counter;
#[cfg(test)]
mod tests;
#[cfg(feature = "profile-memory")]
use counter::measure;

fn main() {
    for root in [
        PathBuf::from(r"C:\x"),
        PathBuf::from(format!(r"C:\x{}", r"\sublevel".repeat(24))),
    ] {
        let source = Folder::sample(root, 10000);
        println!("root={} bytes", source.root.as_os_str().len());
        let full = source.full();
        let compact = source.compact();
        source.verify(&full);
        compact.verify(&full);
        measure("full", || source.full());
        measure("compact", || source.compact());
        measure("read full", || {
            for item in &full {
                black_box((item.path.file_name().unwrap(), &item.kind));
            }
        });
        measure("read compact", || {
            for item in &compact.items {
                black_box((item.name.as_os_str(), &item.kind));
            }
        });
        measure("reconstruct", || compact.full());
    }
}
