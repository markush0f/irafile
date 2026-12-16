mod scan;
pub use scan::{Detail, ScanEntry, ScanError, scan, scan_filtered};
use std::{
    io,
    path::{Path, PathBuf},
};

/// Variant order determines the order of groups in the listing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Directory,
    File,
    Symlink,
    Other,
}

#[derive(Debug)]
pub struct Entry {
    /// Relative or absolute path, matching the root passed to [list].
    pub path: PathBuf,
    pub kind: Kind,
    /// Empty files have `Some(0)`. Non-file entries have `None`.
    pub bytes: Option<u64>,
}

/// Lists one directory level without following links in its entries.
/// Returns the first read error without exposing a partial listing.
pub fn list(path: impl AsRef<Path>) -> io::Result<Vec<Entry>> {
    let root = path.as_ref();
    let mut entries = Vec::new();
    for item in scan(root, Detail::Sizes)? {
        let item = item?;
        entries.push(Entry {
            path: item.path(),
            kind: item.kind,
            bytes: item.bytes,
        });
    }
    entries.sort_unstable_by(|a, b| a.kind.cmp(&b.kind).then_with(|| a.path.cmp(&b.path)));
    Ok(entries)
}
