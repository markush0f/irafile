use crate::{fixtures::Fixture, metrics::measure};
use irafiles::{Detail, Entry, list, scan};
use std::{io, path::Path};

// Preserve the original root.join implementation as an independent control.
fn previous(root: &Path, reserve: bool) -> io::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    for item in scan(root, Detail::Sizes)? {
        let item = item?;
        entries.push(Entry {
            path: item.name.into(),
            kind: item.kind,
            bytes: item.bytes,
            modified: item.modified,
            created: item.created,
            attributes: item.attributes,
        });
    }
    entries.sort_unstable_by(|a, b| {
        a.kind
            .cmp(&b.kind)
            .then_with(|| a.path.as_os_str().cmp(b.path.as_os_str()))
    });
    for entry in &mut entries {
        entry.path = if reserve {
            let mut path = std::path::PathBuf::with_capacity(
                root.as_os_str().len() + entry.path.as_os_str().len() + 1,
            );
            path.push(root);
            path.push(&entry.path);
            path
        } else {
            root.join(&entry.path)
        };
    }
    Ok(entries)
}

pub fn run(full: bool) -> io::Result<String> {
    let mut csv = format!("{}\n", crate::MODE.1);
    let sizes: &[usize] = if full { &[10_000, 100_000] } else { &[100] };
    for &n in sizes {
        let mut fixture = Fixture::new(n)?;
        let root = &fixture.root;
        {
            let old = previous(root, false)?;
            let new = list(root)?;
            assert_eq!(old.len(), n);
            assert_eq!(new.len(), n);
            for (a, b) in old.iter().zip(&new) {
                assert_eq!(
                    (a.path.as_os_str(), a.kind, a.bytes),
                    (b.path.as_os_str(), b.kind, b.bytes)
                );
            }
        }
        measure(&mut csv, "join", n, || previous(root, false))?;
        measure(&mut csv, "reserved", n, || previous(root, true))?;
        measure(&mut csv, "grouped", n, || list(root))?;
        fixture.clean()?;
    }
    Ok(csv)
}
