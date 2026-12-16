use crate::Kind;
use std::{
    ffi::{OsStr, OsString},
    fs, io,
    path::{Path, PathBuf},
    time::SystemTime,
};

const ROOT: usize = usize::MAX;

#[derive(Debug, PartialEq, Eq)]
struct Row {
    parent: usize,
    name: OsString,
    kind: Kind,
    size: u64,
    modified: SystemTime,
}

/// An in-memory snapshot of a directory tree or volume root.
/// A failed build never exposes partial results. The filesystem may change during a scan.
#[derive(Debug)]
pub struct Index {
    root: PathBuf,
    rows: Vec<Row>,
    by_name: Vec<usize>,
    skipped: Vec<(PathBuf, io::Error)>,
}

/// All supplied criteria must match. Text matching is literal and case-sensitive.
/// Size and modification bounds are inclusive. Size constraints exclude non-files.
#[derive(Default, Debug)]
pub struct Query<'a> {
    /// Exact native file name, including any extension.
    pub name: Option<&'a OsStr>,
    /// Literal substring of the file name.
    pub contains: Option<&'a str>,
    /// Extension without its leading dot.
    pub extension: Option<&'a OsStr>,
    /// Required entry type.
    pub kind: Option<Kind>,
    /// Smallest file size in bytes.
    pub min_bytes: Option<u64>,
    /// Largest file size in bytes.
    pub max_bytes: Option<u64>,
    /// Earliest modification time.
    pub since: Option<SystemTime>,
    /// Latest modification time.
    pub until: Option<SystemTime>,
}

/// A borrowed search result. Paths are assembled only on demand.
#[derive(Clone, Copy, Debug)]
pub struct Hit<'a> {
    index: &'a Index,
    id: usize,
}

impl Hit<'_> {
    fn row(&self) -> &Row {
        &self.index.rows[self.id]
    }
    /// Native name, including the extension.
    pub fn name(&self) -> &OsStr {
        &self.row().name
    }
    /// Type at scan time.
    pub fn kind(&self) -> Kind {
        self.row().kind
    }
    /// Size in bytes for regular files.
    pub fn bytes(&self) -> Option<u64> {
        (self.kind() == Kind::File).then_some(self.row().size)
    }
    /// Last modification time observed during the scan.
    pub fn modified(&self) -> SystemTime {
        self.row().modified
    }
    /// Absolute path at scan time. Revalidate it before performing writes.
    pub fn path(&self) -> PathBuf {
        let mut parts = Vec::new();
        let mut id = self.id;
        while id != ROOT {
            let row = &self.index.rows[id];
            parts.push(&row.name);
            id = row.parent;
        }
        let mut path = self.index.root.clone();
        path.extend(parts.into_iter().rev());
        path
    }
}

pub(crate) fn is_link(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes()
            & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT
            != 0
    }
    #[cfg(not(windows))]
    metadata.is_symlink()
}

fn check_directory(path: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_dir() || is_link(&metadata) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Expected a directory without a reparse point",
        ));
    }
    Ok(())
}

impl Index {
    /// Scan a directory tree without descending into links or mount points.
    /// Each hard link keeps its own name. An inaccessible subtree fails the build.
    pub fn build(root: impl AsRef<Path>) -> io::Result<Self> {
        Self::build_until(root, || false)
    }

    /// Check cancellation before each directory and entry. Blocking reads may finish first.
    pub fn build_until(
        root: impl AsRef<Path>,
        cancelled: impl FnMut() -> bool,
    ) -> io::Result<Self> {
        Self::scan_tree(root.as_ref(), false, cancelled)
    }

    /// Allow inaccessible subdirectories on a volume. Inspect [Index::skipped]
    /// before treating search results as complete. Root and entry errors still fail.
    pub fn accessible(root: impl AsRef<Path>) -> io::Result<Self> {
        Self::scan_tree(root.as_ref(), true, || false)
    }

    /// Subtrees that could not be opened during a best-effort scan.
    pub fn skipped(&self) -> &[(PathBuf, io::Error)] {
        &self.skipped
    }

    fn scan_tree(
        root: &Path,
        partial: bool,
        mut cancelled: impl FnMut() -> bool,
    ) -> io::Result<Self> {
        let mut skipped = Vec::new();
        let root = std::path::absolute(root)?;
        let mut rows = Vec::new();
        let mut pending = vec![(ROOT, root.clone())];
        while let Some((parent, path)) = pending.pop() {
            if cancelled() {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let directory = match check_directory(&path).and_then(|_| fs::read_dir(&path)) {
                Ok(dir) => dir,
                Err(error) if partial && parent != ROOT => {
                    skipped.push((path, error));
                    continue;
                }
                Err(error) => return Err(error),
            };
            let start = rows.len();
            for entry in directory {
                if cancelled() {
                    return Err(io::ErrorKind::Interrupted.into());
                }
                let entry = entry?;
                let meta = entry.metadata()?;
                let kind = if is_link(&meta) {
                    Kind::Symlink
                } else if meta.is_dir() {
                    Kind::Directory
                } else if meta.is_file() {
                    Kind::File
                } else {
                    Kind::Other
                };
                rows.push(Row {
                    parent,
                    name: entry.file_name(),
                    kind,
                    size: meta.len(),
                    modified: meta.modified()?,
                });
            }
            // Stable IDs across polls even if the filesystem changes enumeration order.
            rows[start..].sort_unstable_by(|a, b| a.name.cmp(&b.name));
            for id in (start..rows.len()).rev() {
                if rows[id].kind == Kind::Directory {
                    pending.push((id, path.join(&rows[id].name)));
                }
            }
        }
        rows.shrink_to_fit();
        let mut by_name: Vec<_> = (0..rows.len()).collect();
        by_name.sort_unstable_by(|&a, &b| rows[a].name.cmp(&rows[b].name).then(a.cmp(&b)));
        Ok(Self {
            root,
            rows,
            by_name,
            skipped,
        })
    }

    /// Number of names, excluding the root itself.
    pub fn len(&self) -> usize {
        self.rows.len()
    }
    /// Whether the scan returned no entries.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
    /// Directory or volume covered by this snapshot.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Stream matches in native name order. Exact names use binary search.
    pub fn search<'a>(&'a self, query: Query<'a>) -> impl Iterator<Item = Hit<'a>> + 'a {
        let mut ids = self.by_name.as_slice();
        if let Some(name) = query.name {
            let lo = ids.partition_point(|&id| self.rows[id].name.as_os_str() < name);
            ids = &ids[lo..];
            ids = &ids[..ids.partition_point(|&id| self.rows[id].name == name)];
        }
        ids.iter()
            .copied()
            .map(move |id| Hit { index: self, id })
            .filter(move |hit| {
                query.kind.is_none_or(|k| hit.kind() == k)
                    && query
                        .min_bytes
                        .is_none_or(|n| hit.bytes().is_some_and(|b| b >= n))
                    && query
                        .max_bytes
                        .is_none_or(|n| hit.bytes().is_some_and(|b| b <= n))
                    && query.since.is_none_or(|t| hit.modified() >= t)
                    && query.until.is_none_or(|t| hit.modified() <= t)
                    && query
                        .extension
                        .is_none_or(|ext| Path::new(hit.name()).extension() == Some(ext))
                    && query.contains.is_none_or(|text| {
                        text.is_empty()
                            || hit
                                .name()
                                .as_encoded_bytes()
                                .windows(text.len())
                                .any(|s| s == text.as_bytes())
                    })
            })
    }
}

/// Caller-driven polling monitor. Invalid snapshots cannot be queried through this wrapper.
pub struct Monitor {
    index: Index,
    stale: bool,
}

impl Monitor {
    /// Start monitoring from a complete scan.
    pub fn open(root: impl AsRef<Path>) -> io::Result<Self> {
        Ok(Self {
            index: Index::build(root)?,
            stale: false,
        })
    }
    /// Mark a missed event, local write or unreliable snapshot.
    pub fn invalidate(&mut self) {
        self.stale = true;
    }
    /// Last successful snapshot unless invalidated or a poll failed.
    pub fn snapshot(&self) -> Option<&Index> {
        (!self.stale).then_some(&self.index)
    }
    /// Reconcile even without notifications. Return true for a change or recovery.
    pub fn poll(&mut self) -> io::Result<bool> {
        let stale = self.stale;
        self.invalidate();
        let next = Index::build(self.index.root())?;
        let changed = stale || next.rows != self.index.rows;
        self.index = next;
        self.stale = false;
        Ok(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalidation_replaces_damaged_lookup_table_even_when_rows_match() -> io::Result<()> {
        let dir = crate::test_support::TestDir::new()?;
        fs::write(dir.0.join("record"), b"data")?;
        let mut monitor = Monitor::open(&dir.0)?;
        monitor.index.by_name.clear();
        monitor.invalidate();
        assert!(monitor.snapshot().is_none());
        assert!(monitor.poll()?);
        let restored = monitor.snapshot().unwrap();
        let hit = restored.search(Query::default()).next().unwrap();
        assert_eq!(hit.name(), "record");
        assert_eq!(hit.bytes(), Some(4));
        Ok(())
    }
}
