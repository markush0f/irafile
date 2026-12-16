use crate::Index;
use crate::{Engine, Location, Task};
use std::sync::{Arc, atomic::Ordering};

/// A watched tree. Retain the last snapshot for queries while an update runs.
pub struct TrackedIndex {
    watch: Watch,
    snapshot: Arc<Index>,
    location: Location,
}

impl TrackedIndex {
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
        if !root.is_absolute() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.index_lane(&root, location).submit(move |flag| {
            let watch = Watch::register(root.clone(), true)?;
            let snapshot = Arc::new(Index::build_until(root, || flag.load(Ordering::Relaxed))?);
            Ok(TrackedIndex {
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
                    tree.snapshot = Arc::new(Index::build_until(tree.snapshot.root(), || {
                        flag.load(Ordering::Relaxed)
                    })?);
                }
                Ok(tree)
            })
    }
}

impl Watch {
    fn register(root: PathBuf, recursive: bool) -> io::Result<Self> {
        let mut path: Vec<u16> = root.as_os_str().encode_wide().collect();
        if path.contains(&0) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        path.push(0);
        let mask = FILE_NOTIFY_CHANGE_FILE_NAME
            | FILE_NOTIFY_CHANGE_DIR_NAME
            | FILE_NOTIFY_CHANGE_ATTRIBUTES
            | FILE_NOTIFY_CHANGE_LAST_WRITE
            | FILE_NOTIFY_CHANGE_SIZE
            | FILE_NOTIFY_CHANGE_SECURITY;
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
        // SAFETY: Exclusive access prevents concurrent close and rearm.
        let result = unsafe {
            match WaitForSingleObject(watch.0, 0) {
                WAIT_TIMEOUT => return Ok(false),
                WAIT_OBJECT_0 if FindNextChangeNotification(watch.0) != 0 => Ok(true),
                _ => Err(io::Error::last_os_error()),
            }
        };
        self.invalidate();
        result
    }
}
