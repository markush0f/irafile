#[cfg(windows)]
mod changes;
#[cfg(windows)]
pub use changes::{Changes, Subscription};
mod engine;
mod folder;
pub use folder::{EntryRef, Folder, Listing, Progressive};
#[cfg(windows)]
pub mod ntfs;
#[cfg(windows)]
mod watch;
#[cfg(windows)]
pub use watch::{TrackedIndex, Watch};
mod index;
pub use engine::{Action, Engine, FolderOrder, Location, Task, actions};
#[cfg(windows)]
pub mod insights;
#[cfg(windows)]
pub mod operations;
#[cfg(windows)]
mod preview;
#[cfg(windows)]
pub use preview::Thumbnail;
#[cfg(test)]
#[path = "../tests/common/mod.rs"]
mod test_support;
pub use index::{Hit, Index, Monitor, Query};
mod scan;
pub use scan::{
    Backend, Detail, ScanEntry, ScanError, scan, scan_filtered, scan_filtered_with, scan_until,
    scan_with,
};
use std::{
    io,
    path::{Path, PathBuf},
    time::SystemTime,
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
    /// Last modification time when available from the directory reader.
    pub modified: Option<SystemTime>,
    /// Creation time when available from the directory reader.
    pub created: Option<SystemTime>,
    /// Native Windows file attributes bitmask (0 when unavailable).
    pub attributes: u32,
}

impl Entry {
    /// True when the entry is marked hidden on the current platform.
    pub fn is_hidden(&self) -> bool {
        #[cfg(windows)]
        {
            self.attributes & 2 != 0
        }
        #[cfg(not(windows))]
        {
            self.path
                .file_name()
                .is_some_and(|s| s.as_encoded_bytes().starts_with(b"."))
        }
    }
}

/// Lists one directory level without following links in its entries.
/// Returns the first read error without exposing a partial listing.
pub fn list(path: impl AsRef<Path>) -> io::Result<Vec<Entry>> {
    list_with(path, Backend::Auto)
}

/// Build a sorted listing using the specified reader.
pub fn list_with(path: impl AsRef<Path>, backend: Backend) -> io::Result<Vec<Entry>> {
    list_until(path.as_ref(), backend, || false)
}

fn list_until(
    root: &Path,
    backend: Backend,
    mut cancelled: impl FnMut() -> bool,
) -> io::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    let mut directories = Vec::new();
    for item in scan_until(root, Detail::Sizes, backend, |_, _| true, &mut cancelled)? {
        let item = item?;
        let group = if item.kind == Kind::Directory {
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
    // Keep already ordered runs of siblings intact when files and directories
    // are interleaved. Never assume that the file system returns sorted names.
    directories.sort_unstable_by(|a, b| a.path.as_os_str().cmp(b.path.as_os_str()));
    entries.sort_unstable_by(|a, b| {
        a.kind
            .cmp(&b.kind)
            .then_with(|| a.path.as_os_str().cmp(b.path.as_os_str()))
    });
    let count = directories.len();
    if entries.is_empty() {
        entries = directories;
    } else if count > 0 {
        entries.extend(directories);
        entries.rotate_right(count);
    }
    // Expand names only after releasing the temporary directory buffer.
    for entry in &mut entries {
        if cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        entry.path = child_path(root, &entry.path);
    }
    Ok(entries)
}

// Names are direct children. Reserve space for both components and one separator
// so appending the name does not need to grow a copy of the root.
fn child_path(root: &Path, name: &Path) -> PathBuf {
    let mut path = PathBuf::with_capacity(root.as_os_str().len() + name.as_os_str().len() + 1);
    path.push(root);
    path.push(name);
    path
}
