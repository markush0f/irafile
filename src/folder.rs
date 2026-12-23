//! Directory snapshots with one native name pool and lazy absolute paths.
use crate::{Backend, Detail, Entry, Kind, scan_until};
use std::{
    ffi::OsStr,
    io,
    path::{Path, PathBuf},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant, SystemTime},
};

#[derive(Clone, Copy)]
pub(crate) struct Row {
    start: u32,
    end: u32,
    pub(crate) kind: Kind,
    pub(crate) bytes: Option<u64>,
    pub(crate) modified: Option<SystemTime>,
    pub(crate) created: Option<SystemTime>,
    pub(crate) attributes: u32,
}

impl Row {
    fn name(self, pool: &[u8]) -> &OsStr {
        // SAFETY: Each range is copied verbatim from a complete native name
        // in this process. Sorting moves offsets, never bytes or boundaries.
        unsafe {
            OsStr::from_encoded_bytes_unchecked(&pool[self.start as usize..self.end as usize])
        }
    }
}

#[derive(Default, Clone)]
struct CompactFolder {
    names: Vec<u8>,
    directories: Vec<Row>,
    files: Vec<Row>,
}
impl CompactFolder {
    fn len(&self) -> usize {
        self.directories.len() + self.files.len()
    }
    fn finish(mut self, root: PathBuf) -> Folder {
        let pool = &self.names;
        for rows in [&mut self.directories, &mut self.files] {
            rows.sort_unstable_by(|a, b| {
                a.kind
                    .cmp(&b.kind)
                    .then_with(|| a.name(pool).cmp(b.name(pool)))
            });
        }
        Folder {
            root,
            data: self,
            expanded: OnceLock::new(),
        }
    }
}

/// Shared, immutable listing. Use entry() to build only visible paths.
pub struct Folder {
    root: PathBuf,
    data: CompactFolder,
    expanded: OnceLock<Vec<Entry>>,
}

/// A borrowed directory record. The name retains the native OS encoding.
#[derive(Clone, Copy)]
pub struct EntryRef<'a> {
    /// File name relative to the listing root.
    pub name: &'a OsStr,
    pub(crate) row: Row,
    root: &'a Path,
}
impl EntryRef<'_> {
    /// Materialize a full path and all metadata for one row.
    pub fn to_entry(self) -> Entry {
        Entry {
            path: crate::child_path(self.root, Path::new(self.name)),
            kind: self.row.kind,
            bytes: self.row.bytes,
            modified: self.row.modified,
            created: self.row.created,
            attributes: self.row.attributes,
        }
    }
    /// Observed type, without following reparse points.
    pub fn kind(self) -> Kind {
        self.row.kind
    }
    /// Hidden attribute, or a leading dot on non-Windows platforms.
    pub fn is_hidden(self) -> bool {
        if cfg!(windows) {
            self.row.attributes & 2 != 0
        } else {
            self.name.as_encoded_bytes().starts_with(b".")
        }
    }
    /// Recorded size for regular files.
    pub fn bytes(self) -> Option<u64> {
        self.row.bytes
    }
}

impl Folder {
    /// Directory as supplied to the engine.
    pub fn root(&self) -> &Path {
        &self.root
    }
    /// Number of records without allocating any paths.
    pub fn len(&self) -> usize {
        self.data.len()
    }
    /// Whether this listing contains no records.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// Look up an entry by sorted position without allocating.
    pub fn entry(&self, index: usize) -> Option<EntryRef<'_>> {
        let dirs = &self.data.directories;
        let row = if index < dirs.len() {
            dirs[index]
        } else {
            *self.data.files.get(index - dirs.len())?
        };
        Some(EntryRef {
            name: row.name(&self.data.names),
            row,
            root: &self.root,
        })
    }
    /// Iterate over sorted records without expanding paths.
    pub fn iter(&self) -> impl Iterator<Item = EntryRef<'_>> {
        self.data
            .directories
            .iter()
            .chain(&self.data.files)
            .map(|row| EntryRef {
                row: *row,
                root: &self.root,
                name: row.name(&self.data.names),
            })
    }
    /// Compatibility view. Materializes all paths once for this snapshot.
    pub fn entries(&self) -> &[Entry] {
        self.expanded
            .get_or_init(|| self.iter().map(EntryRef::to_entry).collect())
    }
    pub(crate) fn bytes(&self) -> usize {
        let capacity = self.data.directories.capacity() + self.data.files.capacity();
        // Reserve budget for the compatibility view even before first access.
        self.root.capacity()
            + self.data.names.capacity()
            + capacity * size_of::<Row>()
            + self.len() * (size_of::<Entry>() + self.root.as_os_str().len() + 1)
            + self.data.names.len()
    }
}

/// Only Complete may enter the cache. Partial results may change position.
pub enum Listing {
    /// First sorted prefix.
    Initial(Arc<Folder>),
    /// Larger sorted prefix, replacing the previous one.
    Progress(Arc<Folder>),
    /// The definitive result, including empty folders.
    Complete(Arc<Folder>),
    /// Enumeration stopped after at least one successful item.
    PartialError(Arc<Folder>, io::Error),
    /// The caller stopped the request.
    Cancelled,
}

type Wake = Arc<OnceLock<Box<dyn Fn() + Send + Sync>>>;
pub(crate) struct Publisher {
    pub send: mpsc::SyncSender<Listing>,
    pub wake: Wake,
}

/// A cancellable stream. Dropping the stream cancels outstanding work.
pub struct Progressive {
    pub(crate) wake: Wake,
    pub(crate) previews: mpsc::Receiver<Listing>,
    pub(crate) result: crate::Task<Listing>,
    pub(crate) done: bool,
}
impl Progressive {
    /// Register the first nonblocking wakeup callback. Poll immediately after
    /// registering to cover results produced before registration.
    pub fn on_ready(&self, wake: impl Fn() + Send + Sync + 'static) {
        self.wake.get_or_init(|| Box::new(wake));
    }
    /// Poll without blocking. The final state supersedes queued previews.
    pub fn poll(&mut self) -> io::Result<Option<Listing>> {
        if self.done {
            return Ok(None);
        }
        let result = match self.result.poll() {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => Some(Listing::Cancelled),
            Err(error) => {
                self.done = true;
                return Err(error);
            }
            Ok(value) => value,
        };
        if let Some(event) = result {
            self.done = true;
            return Ok(Some(event));
        }
        Ok(self.previews.try_recv().ok())
    }
    /// Request cancellation.
    pub fn cancel(&self) {
        self.result.cancel()
    }
}

pub(crate) fn read(
    root: &Path,
    flag: &AtomicBool,
    previews: Option<&Publisher>,
) -> io::Result<Listing> {
    let mut data = CompactFolder::default();
    let mut last = Instant::now();
    let mut sent = 0;
    for item in scan_until(
        root,
        Detail::Sizes,
        Backend::Auto,
        |_, _| true,
        || flag.load(Ordering::Relaxed),
    )? {
        let item = match item {
            Ok(item) => item,
            Err(_) if flag.load(Ordering::Acquire) => return Ok(Listing::Cancelled),
            Err(e) if data.len() > 0 => {
                return Ok(Listing::PartialError(
                    Arc::new(data.finish(root.to_owned())),
                    e.into(),
                ));
            }
            Err(e) => return Err(e.into()),
        };
        let start = data.names.len() as u32;
        data.names.extend_from_slice(item.name.as_encoded_bytes());
        let end = u32::try_from(data.names.len())
            .map_err(|_| io::Error::other("Directory name pool exceeds 4 GiB"))?;
        let rows = if item.kind == Kind::Directory {
            &mut data.directories
        } else {
            &mut data.files
        };
        rows.push(Row {
            start,
            end,
            kind: item.kind,
            bytes: item.bytes,
            modified: item.modified,
            created: item.created,
            attributes: item.attributes,
        });
        let count = data.len();
        // Bound cumulative snapshot work geometrically and avoid cloning huge views.
        if let Some(tx) = previews
            && count <= 65536
            && ((sent == 0 && (count >= 128 || last.elapsed() >= Duration::from_millis(8)))
                || (sent > 0
                    && count >= sent * 2
                    && count.is_multiple_of(128)
                    && last.elapsed() >= Duration::from_millis(32)))
        {
            let view = Arc::new(data.clone().finish(root.to_owned()));
            if tx
                .send
                .try_send(if sent == 0 {
                    Listing::Initial(view)
                } else {
                    Listing::Progress(view)
                })
                .is_ok()
                && let Some(wake) = tx.wake.get()
            {
                wake();
            }
            sent = count;
            last = Instant::now();
        }
    }
    Ok(Listing::Complete(Arc::new(data.finish(root.to_owned()))))
}

#[cfg(windows)]
impl crate::Engine {
    /// Reconcile direct children from disk on the appropriate worker. A failed
    /// reconciliation requires a fresh enumeration, never a partial commit.
    pub fn reconcile_folder(
        &self,
        folder: Arc<Folder>,
        changes: crate::Changes,
    ) -> io::Result<crate::Task<Arc<Folder>>> {
        use std::{os::windows::fs::MetadataExt, path::Component};
        self.invalidate_folder(folder.root());
        self.lane(folder.root(), crate::Location::Local)
            .submit(move |cancel| {
                if changes.rescan || changes.stopped {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                let mut data = folder.data.clone();
                // Visit the listing once even for a burst of hundreds of changes.
                for rows in [&mut data.directories, &mut data.files] {
                    rows.retain(|row| !changes.names.contains(row.name(&data.names)));
                }
                for name in changes.names {
                    if cancel.load(Ordering::Acquire) {
                        return Err(io::ErrorKind::Interrupted.into());
                    }
                    let path = Path::new(&name);
                    if !matches!(path.components().next(),Some(Component::Normal(n)) if n==name)
                        || name.as_encoded_bytes().contains(&b':')
                    {
                        return Err(io::ErrorKind::InvalidInput.into());
                    }
                    let full = crate::child_path(folder.root(), path);
                    let metadata = match full.symlink_metadata() {
                        Ok(m) => m,
                        Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                        Err(e) => return Err(e),
                    };
                    let kind = if metadata.is_symlink() {
                        Kind::Symlink
                    } else if metadata.is_dir() {
                        Kind::Directory
                    } else if metadata.is_file() {
                        Kind::File
                    } else {
                        Kind::Other
                    };
                    let start = data.names.len() as u32;
                    data.names.extend_from_slice(name.as_encoded_bytes());
                    let end =
                        u32::try_from(data.names.len()).map_err(|_| io::ErrorKind::InvalidData)?;
                    let rows = if kind == Kind::Directory {
                        &mut data.directories
                    } else {
                        &mut data.files
                    };
                    rows.push(Row {
                        start,
                        end,
                        kind,
                        bytes: metadata.is_file().then_some(metadata.len()),
                        created: metadata.created().ok(),
                        modified: metadata.modified().ok(),
                        attributes: metadata.file_attributes(),
                    });
                }
                // Reclaim gaps left by deletes without retaining old name pools.
                let mut names = Vec::new();
                for row in data.directories.iter_mut().chain(&mut data.files) {
                    let value = row.name(&data.names);
                    row.start = names.len() as u32;
                    names.extend_from_slice(value.as_encoded_bytes());
                    row.end = names.len() as u32;
                }
                data.names = names;
                Ok(Arc::new(data.finish(folder.root.clone())))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancellation_after_first_preview_never_completes_a_prefix() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        for i in 0..150 {
            std::fs::write(dir.path().join(i.to_string()), [])?;
        }
        let flag = Arc::new(AtomicBool::new(false));
        let cancel = flag.clone();
        let (send, receive) = mpsc::sync_channel(1);
        let publisher = Publisher {
            send,
            wake: Arc::new(OnceLock::new()),
        };
        publisher
            .wake
            .get_or_init(|| Box::new(move || cancel.store(true, Ordering::Release)));
        assert!(matches!(
            read(dir.path(), &flag, Some(&publisher))?,
            Listing::Cancelled
        ));
        assert!(matches!(receive.try_recv(), Ok(Listing::Initial(_))));
        Ok(())
    }
}
