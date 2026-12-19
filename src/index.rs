use crate::Kind;
#[cfg(windows)]
mod snapshot;
use std::{
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
    time::SystemTime,
};

const ROOT: u32 = u32::MAX;

fn packed(value: usize) -> io::Result<u32> {
    u32::try_from(value)
        .ok()
        .filter(|v| *v != ROOT)
        .ok_or_else(|| io::Error::other("Index capacity exceeded"))
}

fn push_name(names: &mut Vec<u8>, name: &OsStr) -> io::Result<(u32, u32)> {
    let start = packed(names.len())?;
    names.extend_from_slice(name.as_encoded_bytes());
    Ok((start, packed(names.len())?))
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Row {
    parent: u32,
    start: u32,
    end: u32,
    kind: Kind,
    size: u64,
    modified: SystemTime,
}

impl Row {
    fn name<'a>(&self, names: &'a [u8]) -> &'a OsStr {
        let bytes = &names[self.start as usize..self.end as usize];
        // SAFETY: push_name copies an entire native name, never a partial encoding.
        // Cache decoding validates native names before passing them to push_name.
        unsafe { OsStr::from_encoded_bytes_unchecked(bytes) }
    }
}

/// An in-memory snapshot of a directory tree or volume root.
/// A failed build never exposes partial results. The filesystem may change during a scan.
#[derive(Debug)]
pub struct Index {
    root: PathBuf,
    rows: Vec<Row>,
    names: Vec<u8>,
    by_name: Vec<u32>,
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
    id: u32,
}

impl Hit<'_> {
    fn row(&self) -> &Row {
        &self.index.rows[self.id as usize]
    }
    /// Native name, including the extension.
    pub fn name(&self) -> &OsStr {
        self.row().name(&self.index.names)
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
            let row = &self.index.rows[id as usize];
            parts.push(row.name(&self.index.names));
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

pub(crate) fn check_directory(path: &Path) -> io::Result<fs::Metadata> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_dir() || is_link(&metadata) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Expected a directory without a reparse point",
        ));
    }
    Ok(metadata)
}

// The iterative scanner emits all direct children first, then visits
// subtrees depth first. Each root child's descendants occupy one span.
struct Branches<'a> {
    index: &'a Index,
    ranges: std::collections::HashMap<&'a OsStr, Branch>,
    relocated: Vec<u32>,
    fresh: Vec<u32>,
}

struct Branch {
    parent: u32,
    span: std::ops::Range<usize>,
}

impl Branches<'_> {
    // Root children are visited in native name order in both snapshots.
    // Remapping preserves the relative ID order of all surviving branches,
    // including the tie-break for identical names in different directories.
    fn merge(
        mut self,
        count: u32,
        compare: impl Fn(&u32, &u32) -> std::cmp::Ordering,
        mut cancelled: impl FnMut() -> bool,
    ) -> io::Result<Vec<u32>> {
        self.fresh.sort_unstable_by(&compare);
        let mut fresh = self.fresh.into_iter().peekable();
        let mut result = Vec::with_capacity(count as usize);
        for &id in &self.index.by_name {
            if cancelled() {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let new = self.relocated[id as usize];
            if new == ROOT {
                continue;
            }
            while let Some(next) = fresh.next_if(|v| compare(v, &new).is_lt()) {
                result.push(next);
            }
            result.push(new);
        }
        result.extend(fresh);
        debug_assert_eq!(result.len(), count as usize);
        Ok(result)
    }

    fn append(
        &mut self,
        branch: &Branch,
        parent: u32,
        names: &mut Vec<u8>,
        rows: &mut Vec<Row>,
        cancelled: &mut impl FnMut() -> bool,
    ) -> io::Result<()> {
        let base = rows.len();
        for id in branch.span.clone() {
            let row = &self.index.rows[id];
            self.relocated[id] = packed(rows.len())?;
            if cancelled() {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let (start, end) = push_name(names, row.name(&self.index.names))?;
            let parent = if row.parent == branch.parent {
                parent
            } else {
                packed(base + (row.parent as usize - branch.span.start))?
            };
            rows.push(Row {
                parent,
                start,
                end,
                ..row.clone()
            });
        }
        Ok(())
    }
}

impl Index {
    /// Only called on complete snapshots produced by scan_tree, never on a disk cache.
    #[cfg(windows)]
    pub(crate) fn identify_branches(
        &mut self,
        clean: &std::collections::HashSet<std::ffi::OsString>,
        refs: &mut std::collections::HashMap<std::ffi::OsString, std::collections::HashSet<u64>>,
        cancelled: impl Fn() -> bool,
    ) -> io::Result<()> {
        refs.retain(|name, _| clean.contains(name));
        for id in 0..self.rows.len() {
            if cancelled() {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let path = Hit {
                index: self,
                id: id as u32,
            }
            .path();
            let top = path
                .strip_prefix(&self.root)
                .unwrap()
                .iter()
                .next()
                .unwrap();
            let row = &mut self.rows[id];
            // The empty name denotes root-level files. Never reuse that group.
            let top = if row.parent == ROOT && row.kind != Kind::Directory {
                std::ffi::OsStr::new("")
            } else {
                top
            };
            if clean.contains(top) {
                continue;
            }
            let (stamp, file) = crate::ntfs::stamp_handle(&path)?;
            refs.entry(top.to_owned())
                .or_default()
                .insert(stamp.reference);
            // NTFS directory entries can report stale sizes for hard-link aliases.
            if row.kind == Kind::File {
                let meta = file.metadata()?;
                row.size = meta.len();
                row.modified = meta.modified()?;
            }
        }
        Ok(())
    }

    /// Only called on complete snapshots produced by scan_tree, never on a disk cache.
    #[cfg(windows)]
    pub(crate) fn refresh_branches(
        &self,
        clean: &std::collections::HashSet<std::ffi::OsString>,
        mut cancelled: impl FnMut() -> bool,
    ) -> io::Result<Self> {
        let roots = self.rows.partition_point(|r| r.parent == ROOT);
        let mut ranges = std::collections::HashMap::new();
        let mut start = roots;
        while start < self.rows.len() {
            let parent = self.rows[start].parent;
            let mut end = start + 1;
            // Siblings refer directly to the top-level parent, including
            // every entry of its initial directory batch.
            while end < self.rows.len()
                && (self.rows[end].parent == parent || self.rows[end].parent as usize >= start)
            {
                if cancelled() {
                    return Err(io::ErrorKind::Interrupted.into());
                }
                end += 1;
            }
            let name = self.rows[parent as usize].name(&self.names);
            if clean.contains(name) {
                ranges.insert(
                    name,
                    Branch {
                        parent,
                        span: start..end,
                    },
                );
            }
            start = end;
        }
        Self::scan_tree(
            &self.root,
            false,
            cancelled,
            Some(Branches {
                index: self,
                ranges,
                relocated: vec![ROOT; self.rows.len()],
                fresh: Vec::new(),
            }),
        )
    }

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
        Self::scan_tree(root.as_ref(), false, cancelled, None)
    }

    /// Allow inaccessible subdirectories on a volume. Inspect [Index::skipped]
    /// before treating search results as complete. Root and entry errors still fail.
    pub fn accessible(root: impl AsRef<Path>) -> io::Result<Self> {
        Self::scan_tree(root.as_ref(), true, || false, None)
    }

    /// Subtrees that could not be opened during a best-effort scan.
    pub fn skipped(&self) -> &[(PathBuf, io::Error)] {
        &self.skipped
    }

    fn scan_tree(
        root: &Path,
        partial: bool,
        mut cancelled: impl FnMut() -> bool,
        mut reuse: Option<Branches<'_>>,
    ) -> io::Result<Self> {
        let mut skipped = Vec::new();
        let root = std::path::absolute(root)?;
        let mut names = Vec::with_capacity(reuse.as_ref().map_or(0, |r| r.index.names.len()));
        let mut rows: Vec<Row> =
            Vec::with_capacity(reuse.as_ref().map_or(0, |r| r.index.rows.len()));
        let mut pending = vec![(ROOT, root.clone())];
        while let Some((parent, path)) = pending.pop() {
            if cancelled() {
                return Err(io::ErrorKind::Interrupted.into());
            }
            if let Some(old) = &mut reuse
                && parent != ROOT
                && rows[parent as usize].parent == ROOT
                && let Some(branch) = old.ranges.remove(rows[parent as usize].name(&names))
            {
                old.append(&branch, parent, &mut names, &mut rows, &mut cancelled)?;
                continue;
            }
            let directory = match check_directory(&path).and_then(|meta| {
                // NTFS can report a stale directory timestamp in the parent
                // listing until the child is opened. Reuse its direct metadata.
                if parent != ROOT {
                    rows[parent as usize].modified = meta.modified()?;
                }
                fs::read_dir(&path)
            }) {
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
                let (start, end) = push_name(&mut names, &entry.file_name())?;
                rows.push(Row {
                    parent,
                    start,
                    end,
                    kind,
                    size: meta.len(),
                    modified: meta.modified()?,
                });
            }
            // Stable IDs across polls even if the filesystem changes enumeration order.
            rows[start..].sort_unstable_by(|a, b| a.name(&names).cmp(b.name(&names)));
            if let Some(old) = &mut reuse {
                old.fresh.extend(packed(start)?..packed(rows.len())?);
            }
            for id in (start..rows.len()).rev() {
                if rows[id].kind == Kind::Directory {
                    pending.push((packed(id)?, path.join(rows[id].name(&names))));
                }
            }
        }
        rows.shrink_to_fit();
        names.shrink_to_fit();
        let count = packed(rows.len())?;
        let compare = |&a: &u32, &b: &u32| {
            rows[a as usize]
                .name(&names)
                .cmp(rows[b as usize].name(&names))
                .then(a.cmp(&b))
        };
        let by_name = if let Some(old) = reuse {
            old.merge(count, compare, cancelled)?
        } else {
            let mut ids: Vec<_> = (0..count).collect();
            ids.sort_unstable_by(compare);
            ids
        };
        Ok(Self {
            root,
            rows,
            names,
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

    /// Heap capacity of complete index data, excluding allocator overhead and diagnostics.
    pub fn data_bytes(&self) -> usize {
        self.root.capacity()
            + self.rows.capacity() * std::mem::size_of::<Row>()
            + self.names.capacity()
            + self.by_name.capacity() * std::mem::size_of::<u32>()
    }

    /// Combine metadata criteria with a name pattern. A star matches any run and
    /// a question mark matches one encoded character. Optional folding is ASCII only.
    pub fn search_glob<'a>(
        &'a self,
        query: Query<'a>,
        pattern: &'a str,
        fold_ascii: bool,
    ) -> impl Iterator<Item = Hit<'a>> + 'a {
        self.search_glob_until(query, pattern, fold_ascii, || false)
    }

    pub(crate) fn search_glob_until<'a>(
        &'a self,
        mut query: Query<'a>,
        pattern: &'a str,
        fold_ascii: bool,
        cancel: impl FnMut() -> bool + 'a,
    ) -> impl Iterator<Item = Hit<'a>> + 'a {
        let mut ids = self.by_name.as_slice();
        let mut check = Some(pattern);
        let mut suffix = None;
        // Only a case-sensitive literal prefix forms a single ordered range.
        // Digits and non-ASCII characters remain literal under ASCII folding.
        let stop = pattern
            .find(|c: char| matches!(c, '*' | '?') || (fold_ascii && c.is_ascii_alphabetic()))
            .unwrap_or(pattern.len());
        let prefix = &pattern[..stop];
        if !prefix.is_empty() {
            if stop == pattern.len() && query.name.is_none() {
                query.name = Some(OsStr::new(prefix));
                check = None;
            } else {
                let name = |id: u32| self.rows[id as usize].name(&self.names);
                let first = ids.partition_point(|&id| name(id) < OsStr::new(prefix));
                ids = &ids[first..];
                ids = &ids[..ids.partition_point(|&id| {
                    name(id).as_encoded_bytes().starts_with(prefix.as_bytes())
                })];
                if pattern[stop..].starts_with('*') && pattern[stop..].bytes().all(|b| b == b'*') {
                    check = None;
                }
            }
        } else if !fold_ascii && let Some(rest) = pattern.strip_prefix('*') {
            if !rest.contains(['?', '*']) {
                suffix = Some(rest.as_bytes());
                check = None;
            } else if query.contains.is_none()
                && let Some(text) = rest.strip_suffix('*')
                && !text.contains(['?', '*'])
            {
                query.contains = Some(text);
                check = None;
            }
        }
        self.search_ids(ids, query, cancel).filter(move |hit| {
            suffix.is_none_or(|s| hit.name().as_encoded_bytes().ends_with(s))
                && check
                    .is_none_or(|p| glob(hit.name().as_encoded_bytes(), p.as_bytes(), fold_ascii))
        })
    }

    /// Stream matches in native name order. Exact names use binary search.
    pub fn search<'a>(&'a self, query: Query<'a>) -> impl Iterator<Item = Hit<'a>> + 'a {
        self.search_until(query, || false)
    }

    pub(crate) fn search_until<'a>(
        &'a self,
        query: Query<'a>,
        cancel: impl FnMut() -> bool + 'a,
    ) -> impl Iterator<Item = Hit<'a>> + 'a {
        self.search_ids(&self.by_name, query, cancel)
    }

    fn search_ids<'a>(
        &'a self,
        mut ids: &'a [u32],
        query: Query<'a>,
        mut cancel: impl FnMut() -> bool + 'a,
    ) -> impl Iterator<Item = Hit<'a>> + 'a {
        if let Some(name) = query.name {
            let lo = ids.partition_point(|&id| self.rows[id as usize].name(&self.names) < name);
            ids = &ids[lo..];
            ids =
                &ids[..ids.partition_point(|&id| self.rows[id as usize].name(&self.names) == name)];
        }
        let finder = query
            .contains
            .filter(|s| !s.is_empty())
            .map(|s| memchr::memmem::Finder::new(s.as_bytes()));
        ids.iter()
            .take_while(move |_| !cancel())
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
                    && finder
                        .as_ref()
                        .is_none_or(|f| contains(&self.names, hit.row(), f))
                    && query
                        .extension
                        .is_none_or(|ext| Path::new(hit.name()).extension() == Some(ext))
            })
    }
}

#[inline]
fn contains(names: &[u8], row: &Row, finder: &memchr::memmem::Finder<'_>) -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        use std::arch::x86_64::*;
        let needle = finder.needle();
        if needle.is_empty() {
            return true;
        }
        let start = row.start as usize;
        let len = (row.end - row.start) as usize;
        if needle.len() > len {
            return false;
        }
        let positions = len - needle.len() + 1;
        if positions <= 16
            && let Some(bytes) = names.get(start..start + needle.len() + 15)
        {
            // SAFETY: SSE2 is baseline on x86-64. Both unaligned 16-byte
            // loads lie in the checked arena slice. The mask discards all
            // starts whose match would cross into the following name.
            let mut candidates = unsafe {
                let first = _mm_loadu_si128(bytes.as_ptr().cast());
                let last = _mm_loadu_si128(bytes.as_ptr().add(needle.len() - 1).cast());
                let a = _mm_cmpeq_epi8(first, _mm_set1_epi8(needle[0] as i8));
                let b = _mm_cmpeq_epi8(last, _mm_set1_epi8(needle[needle.len() - 1] as i8));
                _mm_movemask_epi8(_mm_and_si128(a, b)) as u32
            } & ((1u32 << positions) - 1);
            if needle.len() <= 2 {
                return candidates != 0;
            }
            while candidates != 0 {
                let i = candidates.trailing_zeros() as usize;
                if bytes[i + 1..i + needle.len() - 1] == needle[1..needle.len() - 1] {
                    return true;
                }
                candidates &= candidates - 1;
            }
            return false;
        }
    }
    finder.find(row.name(names).as_encoded_bytes()).is_some()
}

fn glob(name: &[u8], pattern: &[u8], fold: bool) -> bool {
    let (mut i, mut j) = (0, 0);
    let mut star = None;
    let advance = |mut n: usize| {
        n += 1;
        while n < name.len() && name[n] & 0xc0 == 0x80 {
            n += 1;
        }
        n
    };
    while i < name.len() {
        match pattern.get(j) {
            Some(b'*') => {
                j += 1;
                star = Some((i, j));
            }
            Some(b'?') => {
                j += 1;
                i = advance(i);
            }
            Some(b) if *b == name[i] || (fold && b.eq_ignore_ascii_case(&name[i])) => {
                j += 1;
                i += 1;
            }
            _ => {
                if let Some((at, retry)) = star {
                    i = advance(at);
                    j = retry;
                    star = Some((i, j));
                } else {
                    return false;
                }
            }
        }
    }
    pattern[j..].iter().all(|b| *b == b'*')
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
        let changed = stale || next.rows != self.index.rows || next.names != self.index.names;
        self.index = next;
        self.stale = false;
        Ok(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn optimized_globs_match_full_scan_with_other_filters() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        for name in [
            "23ABC",
            "23a.txt",
            "alpha.txt",
            "alpha-1.txt",
            "alphabet",
            "a-b",
            "a-bc",
            "a-bb-c",
            "\u{6771}file",
            "\u{6771}\u{4eac}",
            "\u{1f4c1}.txt",
        ] {
            fs::write(dir.path().join(name), b"data")?;
        }
        let index = Index::build(dir.path())?;
        for pattern in [
            "",
            "*",
            "**",
            "***",
            "23a*",
            "a**",
            "a*b*c",
            "alpha*",
            "alpha.txt",
            "alpha?.txt",
            "*a*",
            "*txt",
            "*?",
            "?*.txt",
            "\u{6771}*",
            "*\u{4eac}*",
            "\u{1f4c1}.*",
            "absent*",
        ] {
            for fold in [false, true] {
                for exact in [None, Some(OsStr::new("alpha.txt")), Some(OsStr::new("a-b"))] {
                    for contains in [None, Some("txt"), Some("a")] {
                        let query = || Query {
                            name: exact,
                            contains,
                            min_bytes: Some(1),
                            kind: Some(Kind::File),
                            ..Default::default()
                        };
                        let expected: Vec<_> = index
                            .search(query())
                            .filter(|h| glob(h.name().as_encoded_bytes(), pattern.as_bytes(), fold))
                            .map(|h| h.id)
                            .collect();
                        let actual: Vec<_> = index
                            .search_glob(query(), pattern, fold)
                            .map(|h| h.id)
                            .collect();
                        assert_eq!(
                            actual, expected,
                            "pattern {pattern:?}, fold {fold}, exact {exact:?}, contains {contains:?}"
                        );
                    }
                }
            }
        }
        Ok(())
    }

    #[test]
    fn substring_matches_reference_at_every_boundary() {
        for len in 0..=48 {
            let text = "aabaacaa".repeat(7);
            let name = &text[..len];
            for trailing in ["", "xyz", "aabaacaa-0123456789-abcdefgh"] {
                let mut names = b"offset".to_vec();
                let (start, end) = push_name(&mut names, OsStr::new(name)).unwrap();
                names.extend_from_slice(trailing.as_bytes());
                let row = Row {
                    start,
                    end,
                    parent: ROOT,
                    size: 0,
                    kind: Kind::File,
                    modified: SystemTime::UNIX_EPOCH,
                };
                for needle in [
                    "",
                    "a",
                    "aa",
                    "ac",
                    "caa",
                    "abaaa",
                    "aaca",
                    "xyz",
                    "ax",
                    "aacaa-",
                    "aabaacaaaabaacaa",
                    "aabaacaaaabaacaaaabaacaa",
                ] {
                    let finder = memchr::memmem::Finder::new(needle);
                    assert_eq!(
                        contains(&names, &row, &finder),
                        name.contains(needle),
                        "{name:?}, {needle:?}, {trailing:?}"
                    );
                }
            }
        }
    }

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
