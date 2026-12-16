use crate::Index;
use crate::{Engine, Location, Task};
use std::sync::{Arc, atomic::Ordering};
use std::{collections::HashSet, ffi::OsString};

/// A watched tree. Retain the last snapshot for queries while an update runs.
pub struct TrackedIndex {
    partitioned: bool,
    branches: Option<BranchWatches>,
    watch: Watch,
    snapshot: Arc<Index>,
    location: Location,
}

impl TrackedIndex {
    /// Number of top-level subtrees monitored separately. Zero means full refresh.
    pub fn watched_branches(&self) -> usize {
        self.branches.as_ref().map_or(0, |b| b.children.len())
    }

    /// Share the most recently completed scan.
    pub fn snapshot(&self) -> Arc<Index> {
        self.snapshot.clone()
    }
}
use std::{io, os::windows::ffi::OsStrExt, path::PathBuf};
use windows_sys::Win32::{
    Foundation::{HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT},
    Storage::FileSystem::*,
    System::Threading::WaitForSingleObject,
};

/// A coalescing change signal. Arm before scanning and check after publishing.
/// Drop and recreate after errors. A signal requires refreshing retained snapshots.
pub struct Watch(HANDLE);

// SAFETY: Notification handles have no thread affinity and Watch has unique ownership.
unsafe impl Send for Watch {}

impl Drop for Watch {
    fn drop(&mut self) {
        // SAFETY: This valid handle is closed exactly once by its owner.
        unsafe {
            FindCloseChangeNotification(self.0);
        }
    }
}

impl Engine {
    /// Register a directory notification asynchronously. No journal privileges required.
    pub fn watch(
        &self,
        root: PathBuf,
        location: Location,
        recursive: bool,
    ) -> io::Result<Task<Watch>> {
        if !root.is_absolute() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.lane(&root, location)
            .submit(move |_| Watch::register(root, recursive))
    }

    /// Arm before scanning. On error restart tracking or use the portable monitor.
    pub fn track(
        self: &Arc<Self>,
        root: PathBuf,
        location: Location,
    ) -> io::Result<Task<TrackedIndex>> {
        self.start_tracking(root, location, false)
    }

    /// Opt in for stable local trees without hard links across branches.
    /// Uses up to 65 extra notification handles. Topology changes, unsupported
    /// trees and ambiguous signals cause a full scan. Restart after event loss.
    pub fn track_partitioned(
        self: &Arc<Self>,
        root: PathBuf,
        location: Location,
    ) -> io::Result<Task<TrackedIndex>> {
        self.start_tracking(root, location, true)
    }

    fn start_tracking(
        self: &Arc<Self>,
        root: PathBuf,
        location: Location,
        partitioned: bool,
    ) -> io::Result<Task<TrackedIndex>> {
        if !root.is_absolute() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.index_lane(&root, location).submit(move |flag| {
            crate::index::check_directory(&root)?;
            let watch = Watch::register(root.clone(), true)?;
            let branches = if partitioned && !crate::engine::remote(&root, location) {
                BranchWatches::arm(&root).ok().flatten()
            } else {
                None
            };
            let snapshot = Arc::new(Index::build_until(root, || flag.load(Ordering::Relaxed))?);
            Ok(TrackedIndex {
                partitioned,
                branches,
                watch,
                snapshot,
                location,
            })
        })
    }

    /// Schedule on each update tick. Changes during a scan stay signaled for
    /// the next tick. On submission or completion failure restart tracking.
    pub fn update(self: &Arc<Self>, mut tree: TrackedIndex) -> io::Result<Task<TrackedIndex>> {
        let engine = self.clone();
        self.index_lane(tree.snapshot.root(), tree.location)
            .submit(move |flag| {
                if engine.poll_changes(&mut tree.watch)? {
                    let cancelled = || flag.load(Ordering::Relaxed);
                    let clean = match tree.branches.as_mut().map(BranchWatches::clean) {
                        Some(Ok(clean)) => clean,
                        Some(Err(_)) => {
                            tree.branches = BranchWatches::arm(tree.snapshot.root()).ok().flatten();
                            None
                        }
                        None => None,
                    };
                    tree.snapshot = Arc::new(match clean {
                        Some(names) => tree.snapshot.refresh_branches(&names, cancelled)?,
                        None => Index::build_until(tree.snapshot.root(), cancelled)?,
                    });
                }
                Ok(tree)
            })
    }

    /// Re-arm notifications and force a full scan even without a signal.
    /// Use periodically and after suspected event loss. The old snapshot
    /// remains available if registration or scanning fails.
    pub fn reconcile(self: &Arc<Self>, tree: &TrackedIndex) -> io::Result<Task<TrackedIndex>> {
        self.invalidate();
        self.start_tracking(
            tree.snapshot.root().to_owned(),
            tree.location,
            tree.partitioned,
        )
    }
}

struct BranchWatches {
    topology: Watch,
    children: Vec<(OsString, Watch)>,
}

impl BranchWatches {
    fn arm(root: &std::path::Path) -> io::Result<Option<Self>> {
        crate::index::check_directory(root)?;
        let topology = Watch::with_mask(root.to_owned(), false, FILE_NOTIFY_CHANGE_DIR_NAME)?;
        let mut children = Vec::new();
        for (i, item) in std::fs::read_dir(root)?.enumerate() {
            // Avoid an unbounded second enumeration of wide, flat roots.
            if i >= 4096 {
                return Ok(None);
            }
            let item = item?;
            if !item.file_type()?.is_dir() {
                continue;
            }
            if children.len() == 64 {
                return Ok(None);
            }
            let path = item.path();
            crate::index::check_directory(&path)?;
            children.push((item.file_name(), Watch::register(path, true)?));
        }
        Ok((children.len() > 1).then_some(Self { topology, children }))
    }

    fn clean(&mut self) -> io::Result<Option<HashSet<OsString>>> {
        if self.topology.changed()? {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut clean = HashSet::new();
        for (name, watch) in &mut self.children {
            if !watch.changed()? {
                clean.insert(name.clone());
            }
        }
        // A root-only signal may indicate coalescing or lost child events.
        Ok((!clean.is_empty() && clean.len() < self.children.len()).then_some(clean))
    }
}

impl Watch {
    fn register(root: PathBuf, recursive: bool) -> io::Result<Self> {
        let mask = FILE_NOTIFY_CHANGE_FILE_NAME
            | FILE_NOTIFY_CHANGE_DIR_NAME
            | FILE_NOTIFY_CHANGE_ATTRIBUTES
            | FILE_NOTIFY_CHANGE_LAST_WRITE
            | FILE_NOTIFY_CHANGE_SIZE
            | FILE_NOTIFY_CHANGE_SECURITY;
        Self::with_mask(root, recursive, mask)
    }
    fn with_mask(root: PathBuf, recursive: bool, mask: u32) -> io::Result<Self> {
        let mut path: Vec<u16> = root.as_os_str().encode_wide().collect();
        if path.contains(&0) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        path.push(0);
        // SAFETY: The path is NUL terminated and remains live through the call.
        let handle = unsafe { FindFirstChangeNotificationW(path.as_ptr(), recursive.into(), mask) };
        if handle == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        Ok(Watch(handle))
    }
}

impl Engine {
    /// Check without waiting for a change. Rearm before invalidating cached views.
    /// Call from a worker for remote shares since rearming can involve network I/O.
    pub fn poll_changes(&self, watch: &mut Watch) -> io::Result<bool> {
        let result = watch.changed();
        if !matches!(result, Ok(false)) {
            self.invalidate();
        }
        result
    }
}

impl Watch {
    fn changed(&mut self) -> io::Result<bool> {
        // SAFETY: Exclusive access prevents concurrent close and rearm.
        unsafe {
            match WaitForSingleObject(self.0, 0) {
                WAIT_TIMEOUT => Ok(false),
                WAIT_OBJECT_0 if FindNextChangeNotification(self.0) != 0 => Ok(true),
                _ => Err(io::Error::last_os_error()),
            }
        }
    }
}
