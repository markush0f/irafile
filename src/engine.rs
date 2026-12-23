//! Bounded background work and shared directory snapshots without UI dependencies.
use crate::{Backend, Detail, Entry, Folder, Index, Kind, Listing, Progressive, scan_until};
use std::{
    collections::VecDeque,
    io,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

/// A cancellable result. Dropping it requests cancellation without joining a worker.
pub struct Task<T> {
    cancelled: Arc<AtomicBool>,
    result: mpsc::Receiver<io::Result<T>>,
}
impl<T> Task<T> {
    /// Request cancellation. A completed operation can still report success.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }
    /// Poll without blocking. Consume a completed result only once.
    pub fn poll(&self) -> io::Result<Option<T>> {
        match self.result.try_recv() {
            Ok(value) => value.map(Some),
            Err(mpsc::TryRecvError::Empty) => Ok(None),
            Err(_) => Err(io::ErrorKind::BrokenPipe.into()),
        }
    }
    /// Wait at most the specified time. Timeout requests cancellation, but
    /// does not guarantee rollback. Recheck the disk before retrying a write.
    pub fn wait(self, timeout: Duration) -> io::Result<T> {
        self.result.recv_timeout(timeout).map_err(|e| match e {
            mpsc::RecvTimeoutError::Timeout => io::ErrorKind::TimedOut,
            mpsc::RecvTimeoutError::Disconnected => io::ErrorKind::BrokenPipe,
        })?
    }
}
impl<T> Drop for Task<T> {
    fn drop(&mut self) {
        self.cancel();
    }
}

type Job = Box<dyn FnOnce() + Send + 'static>;
pub(crate) struct Lane {
    label: &'static str,
    workers: usize,
    sender: Mutex<Option<mpsc::SyncSender<Job>>>,
}
impl Lane {
    pub(crate) fn new(label: &'static str, workers: usize) -> Self {
        Self {
            label,
            workers,
            sender: Mutex::new(None),
        }
    }
    fn start(&self) -> io::Result<mpsc::SyncSender<Job>> {
        let label = self.label;
        let (send, recv) = mpsc::sync_channel::<Job>(16);
        let recv = Arc::new(Mutex::new(recv));
        for n in 0..self.workers {
            let queue = Arc::clone(&recv);
            thread::Builder::new()
                .name(format!("ira-{label}-{n}"))
                .spawn(move || {
                    loop {
                        let job = queue.lock().unwrap().recv();
                        let Ok(job) = job else { break };
                        // A faulty provider must not permanently drain this lane.
                        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
                    }
                })?;
        }
        Ok(send)
    }
    pub(crate) fn submit<T: Send + 'static>(
        &self,
        work: impl FnOnce(&AtomicBool) -> io::Result<T> + Send + 'static,
    ) -> io::Result<Task<T>> {
        self.submit_notified(work, || {})
    }
    fn submit_notified<T: Send + 'static>(
        &self,
        work: impl FnOnce(&AtomicBool) -> io::Result<T> + Send + 'static,
        notify: impl FnOnce() + Send + 'static,
    ) -> io::Result<Task<T>> {
        let cancelled = Arc::new(AtomicBool::new(false));
        let flag = cancelled.clone();
        let (output, result) = mpsc::channel();
        let mut sender = self.sender.lock().unwrap();
        if sender.is_none() {
            *sender = Some(self.start()?);
        }
        sender
            .as_ref()
            .unwrap()
            .try_send(Box::new(move || {
                let answer = if flag.load(Ordering::Acquire) {
                    Err(io::ErrorKind::Interrupted.into())
                } else {
                    work(&flag)
                };
                // A late cancellation must never hide a successful publication.
                let _ = output.send(answer);
                notify();
            }))
            .map_err(|e| match e {
                mpsc::TrySendError::Full(_) => io::ErrorKind::WouldBlock,
                mpsc::TrySendError::Disconnected(_) => io::ErrorKind::BrokenPipe,
            })?;
        Ok(Task { cancelled, result })
    }
}

struct Cached {
    folder: Arc<Folder>,
    time: Instant,
    bytes: usize,
}

struct Cache {
    items: VecDeque<Cached>,
    // Only concurrently active roots occupy a slot. The worker lock is
    // separate from the cache lock so unrelated roots never wait on I/O.
    reading: std::collections::HashMap<std::ffi::OsString, std::sync::Weak<Mutex<()>>>,
    bytes: usize,
    budget: usize,
    ttl: Duration,
}
impl Cache {
    fn get(&mut self, path: &Path) -> Option<Arc<Folder>> {
        let i = self
            .items
            .iter()
            .position(|v| v.folder.root().as_os_str() == path.as_os_str())?;
        let item = self.items.remove(i)?;
        if item.time.elapsed() > self.ttl {
            self.bytes -= item.bytes;
            return None;
        }
        let result = item.folder.clone();
        self.items.push_front(item);
        Some(result)
    }
    fn put(&mut self, folder: Arc<Folder>, bytes: usize) {
        if bytes > self.budget || self.ttl.is_zero() {
            return;
        }
        if let Some(i) = self
            .items
            .iter()
            .position(|v| v.folder.root().as_os_str() == folder.root().as_os_str())
        {
            self.bytes -= self.items.remove(i).unwrap().bytes;
        }
        while self.items.len() >= 64 || self.budget - self.bytes < bytes {
            self.bytes -= self.items.pop_back().unwrap().bytes;
        }
        self.items.push_front(Cached {
            folder,
            time: Instant::now(),
            bytes,
        });
        self.bytes += bytes;
    }
}

/// Use the remote policy for mapped drives and any paths that may traverse network links.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Location {
    Local,
    Remote,
}

pub(crate) fn remote(path: &Path, location: Location) -> bool {
    if location == Location::Remote {
        return true;
    }
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        match path.components().next() {
            Some(Component::Prefix(prefix)) => match prefix.kind() {
                Prefix::UNC(..) | Prefix::VerbatimUNC(..) => true,
                Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => {
                    let drive = [u16::from(letter), 58, 92, 0];
                    // SAFETY: drive is a terminated local drive designator.
                    unsafe {
                        windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(drive.as_ptr()) == 4
                    }
                }
                _ => false,
            },
            _ => false,
        }
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        false
    }
}

/// Directory navigation, background indexing and previews have separate bounded queues.
pub struct Engine {
    local: Lane,
    network: Lane,
    background: Lane,
    searches: Lane,
    #[cfg(windows)]
    pub(crate) writes: Lane,
    cache: Arc<Mutex<Cache>>,
    generation: Arc<AtomicU64>,
    #[cfg(windows)]
    pub(crate) previews: crate::preview::Previews,
}

/// Ordering within each entry kind. Directories remain first in both directions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderOrder {
    Name,
    /// Numeric runs compare by magnitude, then native name breaks ties.
    Natural,
    Size,
    Extension,
    Modified,
    Created,
}

fn natural(mut left: &[u8], mut right: &[u8]) -> std::cmp::Ordering {
    fn number(bytes: &[u8]) -> (&[u8], &[u8]) {
        let end = bytes
            .iter()
            .position(|v| !v.is_ascii_digit())
            .unwrap_or(bytes.len());
        let (digits, rest) = bytes.split_at(end);
        let first = digits.iter().position(|&n| n != b'0').unwrap_or(end);
        (&digits[first..], rest)
    }
    while let (Some(a), Some(b)) = (left.first(), right.first()) {
        let order = if a.is_ascii_digit() && b.is_ascii_digit() {
            let (x, l) = number(left);
            let (y, r) = number(right);
            left = l;
            right = r;
            x.len().cmp(&y.len()).then_with(|| x.cmp(y))
        } else {
            left = &left[1..];
            right = &right[1..];
            a.to_ascii_lowercase().cmp(&b.to_ascii_lowercase())
        };
        if !order.is_eq() {
            return order;
        }
    }
    left.len().cmp(&right.len())
}

impl Engine {
    /// Return indices into the supplied immutable listing. Filter only direct
    /// children using an ASCII case-insensitive substring without copying paths.
    pub fn filter_folder(
        &self,
        folder: Arc<Folder>,
        text: String,
        order: FolderOrder,
        descending: bool,
    ) -> io::Result<Task<Vec<usize>>> {
        self.folder_view(folder, text, order, descending, true)
    }

    /// Like filter_folder, optionally excluding hidden entries. Uses cached
    /// directory metadata when present and falls back to symlink_metadata only
    /// for entries missing the requested field.
    pub fn folder_view(
        &self,
        folder: Arc<Folder>,
        text: String,
        order: FolderOrder,
        descending: bool,
        show_hidden: bool,
    ) -> io::Result<Task<Vec<usize>>> {
        let lane = if !show_hidden || matches!(order, FolderOrder::Modified | FolderOrder::Created)
        {
            self.lane(folder.root(), Location::Local)
        } else {
            &self.searches
        };
        lane.submit(move |cancel| {
            let mut dates = Vec::new();
            if matches!(order, FolderOrder::Modified | FolderOrder::Created) {
                dates.resize(folder.len(), None);
            }
            let needle = text.as_bytes();
            let mut ids = Vec::new();
            for (id, item) in folder.iter().enumerate() {
                let entry = item.row;
                if cancel.load(Ordering::Relaxed) {
                    return Err(io::ErrorKind::Interrupted.into());
                }
                if needle.is_empty()
                    || item
                        .name
                        .as_encoded_bytes()
                        .windows(needle.len())
                        .any(|part| part.eq_ignore_ascii_case(needle))
                {
                    let mut hidden = if cfg!(windows) {
                        entry.attributes & 2 != 0
                    } else {
                        item.name.as_encoded_bytes().starts_with(b".")
                    };
                    let mut stamp = match order {
                        FolderOrder::Modified => entry.modified,
                        FolderOrder::Created => entry.created,
                        _ => None,
                    };
                    let missing_hidden = cfg!(windows) && !show_hidden && entry.attributes == 0;
                    let missing_stamp =
                        matches!(order, FolderOrder::Modified | FolderOrder::Created)
                            && stamp.is_none();
                    if (missing_hidden || missing_stamp)
                        && let Ok(meta) = item.to_entry().path.symlink_metadata()
                    {
                        #[cfg(windows)]
                        {
                            hidden =
                                std::os::windows::fs::MetadataExt::file_attributes(&meta) & 2 != 0;
                        }
                        if order == FolderOrder::Modified {
                            stamp = meta.modified().ok();
                        } else if order == FolderOrder::Created {
                            stamp = meta.created().ok();
                        }
                    }
                    if hidden && !show_hidden {
                        continue;
                    }
                    if matches!(order, FolderOrder::Modified | FolderOrder::Created) {
                        dates[id] = stamp;
                    }
                    ids.push(id);
                }
            }
            if order != FolderOrder::Name || descending {
                ids.sort_unstable_by(|&a, &b| {
                    let left = folder.entry(a).unwrap();
                    let right = folder.entry(b).unwrap();
                    let cmp = match order {
                        FolderOrder::Name => a.cmp(&b),
                        FolderOrder::Natural => {
                            natural(left.name.as_encoded_bytes(), right.name.as_encoded_bytes())
                                .then(a.cmp(&b))
                        }
                        FolderOrder::Modified | FolderOrder::Created => {
                            dates[a].cmp(&dates[b]).then(a.cmp(&b))
                        }
                        FolderOrder::Extension => Path::new(left.name)
                            .extension()
                            .cmp(&Path::new(right.name).extension())
                            .then(a.cmp(&b)),
                        FolderOrder::Size => left.bytes().cmp(&right.bytes()).then(a.cmp(&b)),
                    };
                    left.kind().cmp(&right.kind()).then(if descending {
                        cmp.reverse()
                    } else {
                        cmp
                    })
                });
            }
            if cancel.load(Ordering::Acquire) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            Ok(ids)
        })
    }

    /// Create queues without I/O. Workers start on first submission. The limit covers cached
    /// listing payloads, excluding caller-held snapshots and active requests.
    pub fn new(cache_bytes: usize, ttl: Duration) -> io::Result<Self> {
        Ok(Self {
            local: Lane::new("local", 2),
            network: Lane::new("remote", 2),
            background: Lane::new("index", 1),
            searches: Lane::new("search", 1),
            #[cfg(windows)]
            writes: Lane::new("write", 1),
            cache: Arc::new(Mutex::new(Cache {
                items: VecDeque::new(),
                reading: Default::default(),
                bytes: 0,
                budget: cache_bytes,
                ttl,
            })),
            generation: Arc::new(AtomicU64::new(0)),
            #[cfg(windows)]
            previews: crate::preview::Previews::new(cache_bytes / 2)?,
        })
    }
    pub(crate) fn lane(&self, path: &Path, location: Location) -> &Lane {
        if remote(path, location) {
            &self.network
        } else {
            &self.local
        }
    }
    /// Invalidate a single directory and prevent older scans from republishing.
    pub fn invalidate_folder(&self, root: &Path) {
        let mut cache = self.cache.lock().unwrap();
        self.generation.fetch_add(1, Ordering::AcqRel);
        if let Some(i) = cache
            .items
            .iter()
            .position(|v| v.folder.root().as_os_str() == root.as_os_str())
        {
            cache.bytes -= cache.items.remove(i).unwrap().bytes;
        }
    }

    /// Evict all listings after changes and prevent queued stale requests from refilling the cache.
    pub fn invalidate(&self) {
        let mut cache = self.cache.lock().unwrap();
        self.generation.fetch_add(1, Ordering::AcqRel);
        let old = std::mem::take(&mut cache.items);
        cache.bytes = 0;
        drop(cache);
        drop(old);
        #[cfg(windows)]
        self.previews.clear();
    }
    /// Copy the filters and return at most limit paths on a dedicated worker.
    pub fn search(
        &self,
        index: Arc<Index>,
        query: crate::Query<'_>,
        limit: usize,
    ) -> io::Result<Task<Vec<PathBuf>>> {
        self.search_page(index, query, 0, limit)
    }

    /// Return a bounded page in snapshot order. Skipped hits do not allocate paths.
    pub fn search_page(
        &self,
        index: Arc<Index>,
        query: crate::Query<'_>,
        offset: usize,
        limit: usize,
    ) -> io::Result<Task<Vec<PathBuf>>> {
        self.search_job(index, query, None, offset, limit)
    }

    /// Run a bounded wildcard query on the search worker. Cancelled scans
    /// report Interrupted instead of returning an incomplete result set.
    pub fn search_glob(
        &self,
        index: Arc<Index>,
        query: crate::Query<'_>,
        pattern: &str,
        fold_ascii: bool,
        limit: usize,
    ) -> io::Result<Task<Vec<PathBuf>>> {
        self.search_glob_page(index, query, pattern, fold_ascii, 0, limit)
    }

    /// Skip matching entries before constructing paths for the requested page.
    pub fn search_glob_page(
        &self,
        index: Arc<Index>,
        query: crate::Query<'_>,
        pattern: &str,
        fold_ascii: bool,
        offset: usize,
        limit: usize,
    ) -> io::Result<Task<Vec<PathBuf>>> {
        self.search_job(
            index,
            query,
            Some((pattern.to_owned(), fold_ascii)),
            offset,
            limit,
        )
    }

    fn search_job(
        &self,
        index: Arc<Index>,
        query: crate::Query<'_>,
        pattern: Option<(String, bool)>,
        offset: usize,
        limit: usize,
    ) -> io::Result<Task<Vec<PathBuf>>> {
        let name = query.name.map(ToOwned::to_owned);
        let extension = query.extension.map(ToOwned::to_owned);
        let substring = query.contains.map(ToOwned::to_owned);
        self.searches.submit(move |cancel| {
            let query = crate::Query {
                name: name.as_deref(),
                extension: extension.as_deref(),
                contains: substring.as_deref(),
                kind: query.kind,
                min_bytes: query.min_bytes,
                max_bytes: query.max_bytes,
                since: query.since,
                until: query.until,
            };
            let cancelled = || cancel.load(Ordering::Acquire);
            let hits = match pattern {
                Some((text, fold)) => index
                    .search_glob_until(query, &text, fold, cancelled)
                    .skip(offset)
                    .take(limit)
                    .map(|h| h.path())
                    .collect(),
                None => index
                    .search_until(query, cancelled)
                    .skip(offset)
                    .take(limit)
                    .map(|h| h.path())
                    .collect(),
            };
            if cancelled() {
                return Err(io::ErrorKind::Interrupted.into());
            }
            Ok(hits)
        })
    }

    /// Return a recent listing immediately without disk access.
    pub fn cached(&self, root: &Path) -> Option<Arc<Folder>> {
        self.cache.try_lock().ok()?.get(root)
    }
    /// Open an absolute directory asynchronously. Repeated opens share a snapshot until expiration.
    pub fn open(&self, root: PathBuf, location: Location) -> io::Result<Task<Arc<Folder>>> {
        self.open_with(root, location, None, |result| match result {
            Listing::Complete(folder) => Ok(folder),
            Listing::PartialError(_, error) => Err(error),
            _ => Err(io::ErrorKind::Interrupted.into()),
        })
    }

    /// Speculate only on a fixed local drive, never on a UNC path.
    #[cfg(windows)]
    pub fn prefetch(&self, root: PathBuf) -> io::Result<Task<Arc<Folder>>> {
        use std::path::{Component, Prefix};
        let Some(Component::Prefix(prefix)) = root.components().next() else {
            return Err(io::ErrorKind::InvalidInput.into());
        };
        let Prefix::Disk(letter) = prefix.kind() else {
            return Err(io::ErrorKind::Unsupported.into());
        };
        let drive = [u16::from(letter), 58, 92, 0];
        // SAFETY: drive is a terminated local drive designator.
        if unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(drive.as_ptr()) } != 3 {
            return Err(io::ErrorKind::Unsupported.into());
        }
        self.open(root, Location::Local)
    }

    /// Stream sorted previews and a definitive snapshot from one enumeration.
    pub fn open_progressive(&self, root: PathBuf, location: Location) -> io::Result<Progressive> {
        let (send, previews) = mpsc::sync_channel(1);
        let wake = Arc::new(std::sync::OnceLock::new());
        let result = self.open_with(
            root,
            location,
            Some(crate::folder::Publisher {
                send,
                wake: wake.clone(),
            }),
            Ok,
        )?;
        Ok(Progressive {
            previews,
            result,
            done: false,
            wake,
        })
    }

    fn open_with<T: Send + 'static>(
        &self,
        root: PathBuf,
        location: Location,
        previews: Option<crate::folder::Publisher>,
        finish: impl FnOnce(Listing) -> io::Result<T> + Send + 'static,
    ) -> io::Result<Task<T>> {
        if !root.is_absolute() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        if let Some(view) = self.cached(&root) {
            let (send, result) = mpsc::channel();
            let _ = send.send(finish(Listing::Complete(view)));
            return Ok(Task {
                cancelled: Arc::new(AtomicBool::new(false)),
                result,
            });
        }
        let cache = self.cache.clone();
        let generation = self.generation.clone();
        let current = generation.load(Ordering::Acquire);
        let wake = previews.as_ref().map(|p| p.wake.clone());
        self.lane(&root, location).submit_notified(
            move |cancel| {
                let gate = {
                    let mut store = cache.lock().unwrap();
                    store.reading.retain(|_, entry| entry.strong_count() > 0);
                    let weak = store
                        .reading
                        .entry(root.as_os_str().to_owned())
                        .or_default();
                    weak.upgrade().unwrap_or_else(|| {
                        let gate = Arc::new(Mutex::new(()));
                        *weak = Arc::downgrade(&gate);
                        gate
                    })
                };
                let _reading = gate.lock().unwrap_or_else(|e| e.into_inner());
                if cancel.load(Ordering::Acquire) {
                    return Err(io::ErrorKind::Interrupted.into());
                }
                if let Some(folder) = cache.lock().unwrap().get(&root) {
                    return finish(Listing::Complete(folder));
                }
                let listing = crate::folder::read(&root, cancel, previews.as_ref())?;
                if let Listing::Complete(folder) = &listing {
                    let mut store = cache.lock().unwrap();
                    if generation.load(Ordering::Acquire) == current
                        && !cancel.load(Ordering::Acquire)
                    {
                        if let Some(existing) = store.get(folder.root()) {
                            return finish(Listing::Complete(existing));
                        }
                        store.put(folder.clone(), folder.bytes());
                    }
                }
                finish(listing)
            },
            move || {
                if let Some(callback) = wake.as_ref().and_then(|w| w.get()) {
                    callback()
                }
            },
        )
    }
    /// Return at most limit unsorted entries without scanning the rest of a large folder.
    pub fn first(
        &self,
        root: PathBuf,
        location: Location,
        limit: usize,
    ) -> io::Result<Task<Vec<Entry>>> {
        self.lane(&root, location).submit(move |flag| {
            scan_until(
                &root,
                Detail::Basic,
                Backend::Auto,
                |_, _| true,
                || flag.load(Ordering::Relaxed),
            )?
            .take(limit)
            .map(|item| {
                let e = item?;
                Ok(Entry {
                    path: e.path(),
                    kind: e.kind,
                    bytes: None,
                    modified: None,
                    created: None,
                    attributes: 0,
                })
            })
            .collect()
        })
    }
    pub(crate) fn index_lane(&self, root: &Path, location: Location) -> &Lane {
        if remote(root, location) {
            &self.network
        } else {
            &self.background
        }
    }

    /// Open a previously saved snapshot only. It can be stale. Never rebuild on failure.
    #[cfg(windows)]
    pub fn saved_index(&self, root: PathBuf, cache: PathBuf) -> io::Result<Task<Arc<Index>>> {
        self.index_lane(&root, Location::Local).submit(move |flag| {
            Index::load_until(&root, &cache, || flag.load(Ordering::Acquire)).map(Arc::new)
        })
    }

    /// Rebuild the dedicated snapshot outside the selected tree on the index worker.
    #[cfg(windows)]
    pub fn save_index(&self, root: PathBuf, cache: PathBuf) -> io::Result<Task<Arc<Index>>> {
        self.index_lane(&root, Location::Local).submit(move |flag| {
            let parent = cache.parent().ok_or(io::ErrorKind::InvalidInput)?;
            let tree = std::fs::canonicalize(&root)?;
            if std::fs::canonicalize(parent)?.starts_with(tree) {
                return Err(io::Error::other(
                    "Choose a folder outside the index cache's ancestors",
                ));
            }
            let index = Index::build_until(&root, || flag.load(Ordering::Acquire))?;
            index.save_until(&cache, || flag.load(Ordering::Acquire))?;
            Ok(Arc::new(index))
        })
    }

    /// Load a trusted snapshot or rebuild when missing or damaged. A loaded snapshot
    /// can be stale. Use refresh for a current scan and keep the cache outside the tree.
    pub fn index(
        &self,
        root: PathBuf,
        path: Option<PathBuf>,
        location: Location,
        refresh: bool,
    ) -> io::Result<Task<Arc<Index>>> {
        let lane = if path.as_ref().is_some_and(|p| remote(p, location)) {
            &self.network
        } else {
            self.index_lane(&root, location)
        };
        lane.submit(move |flag| {
            #[cfg(windows)]
            if !refresh
                && let Some(cache) = &path
                && let Ok(index) = Index::load_until(&root, cache, || flag.load(Ordering::Acquire))
            {
                return Ok(Arc::new(index));
            }
            #[cfg(not(windows))]
            if path.is_some() || !refresh {
                return Err(io::ErrorKind::Unsupported.into());
            }
            let index = Index::build_until(&root, || flag.load(Ordering::Relaxed))?;
            #[cfg(windows)]
            if let Some(cache) = path {
                index.save_until(&cache, || flag.load(Ordering::Acquire))?;
            }
            Ok(Arc::new(index))
        })
    }
}

/// Built-in action candidates. The operation must revalidate access and current file type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Open,
    Copy,
    Move,
    Rename,
    Delete,
    Properties,
}
/// Compute context actions without invoking extensions or reading the file system.
pub fn actions(kind: Kind) -> &'static [Action] {
    use Action::*;
    match kind {
        Kind::File => &[Open, Copy, Move, Rename, Delete, Properties],
        Kind::Directory => &[Open, Move, Rename, Delete, Properties],
        _ => &[Properties],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn late_cancellation_preserves_completed_result() -> io::Result<()> {
        let lane = Lane::new("commit", 1);
        let (ready, rx) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let task = lane.submit(move |_| {
            ready.send(()).unwrap();
            wait.recv_timeout(Duration::from_secs(3)).unwrap();
            Ok(17)
        })?;
        rx.recv_timeout(Duration::from_secs(3)).unwrap();
        task.cancel();
        release.send(()).unwrap();
        assert_eq!(task.wait(Duration::from_secs(3))?, 17);
        Ok(())
    }

    #[test]
    fn saturated_network_lane_does_not_block_local_requests() -> io::Result<()> {
        let engine = Engine::new(1024, Duration::from_secs(1))?;
        let (ready, rx) = mpsc::channel();
        let mut releases = Vec::new();
        let mut pending = Vec::new();
        for _ in 0..2 {
            let (send, recv) = mpsc::channel::<()>();
            let ready = ready.clone();
            pending.push(engine.network.submit(move |_| {
                ready.send(()).unwrap();
                let _ = recv.recv_timeout(Duration::from_secs(10));
                Ok(())
            })?);
            releases.push(send);
        }
        for _ in 0..2 {
            rx.recv_timeout(Duration::from_secs(3)).unwrap();
        }
        for _ in 0..16 {
            pending.push(engine.network.submit(|_| Ok(()))?);
        }
        assert_eq!(
            engine.network.submit(|_| Ok(())).err().unwrap().kind(),
            io::ErrorKind::WouldBlock
        );
        let dir = crate::test_support::TestDir::new()?;
        let local = engine
            .open(dir.0.clone(), Location::Local)?
            .wait(Duration::from_secs(2))?;
        assert!(local.entries().is_empty());
        assert_eq!(
            pending
                .pop()
                .unwrap()
                .wait(Duration::from_millis(1))
                .unwrap_err()
                .kind(),
            io::ErrorKind::TimedOut
        );
        drop(releases);
        Ok(())
    }
}
