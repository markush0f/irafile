//! One completion port per latency class. Each outstanding read owns its storage.
use crate::{Engine, Location, Task};
use std::{
    collections::{BTreeSet, HashMap},
    ffi::OsString,
    fs::{File, OpenOptions},
    io,
    os::windows::{
        ffi::OsStringExt,
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::PathBuf,
    ptr,
    sync::{Arc, Mutex, OnceLock, Weak},
};
use windows_sys::Win32::{Foundation::INVALID_HANDLE_VALUE, Storage::FileSystem::*, System::IO::*};

/// Coalesced direct-child names or a request for a full reconciliation.
#[derive(Default)]
pub struct Changes {
    /// Names may refer to either side of a rename.
    pub names: BTreeSet<OsString>,
    /// Overflow or an ambiguous notification invalidated the entire listing.
    pub rescan: bool,
    /// The provider stopped delivering notifications. Register a fallback.
    pub stopped: bool,
}
impl Changes {
    fn merge(&mut self, raw: &[u8]) {
        if self.rescan {
            return;
        }
        if parse(raw, &mut self.names).is_none() {
            self.names.clear();
            self.rescan = true;
        }
    }
}

fn parse(mut raw: &[u8], names: &mut BTreeSet<OsString>) -> Option<()> {
    loop {
        let next = u32::from_le_bytes(raw.get(..4)?.try_into().ok()?) as usize;
        let action = u32::from_le_bytes(raw.get(4..8)?.try_into().ok()?);
        let len = u32::from_le_bytes(raw.get(8..12)?.try_into().ok()?) as usize;
        if !(1..=5).contains(&action) || len == 0 || !len.is_multiple_of(2) {
            return None;
        }
        let end = 12usize.checked_add(len)?;
        let units: Vec<_> = raw
            .get(12..end)?
            .chunks_exact(2)
            .map(|p| u16::from_le_bytes([p[0], p[1]]))
            .collect();
        if units == [46]
            || units == [46, 46]
            || units.iter().any(|c| matches!(*c, 0 | 47 | 58 | 92))
        {
            return None;
        }
        // Both sides can resolve to the same file on a case-insensitive
        // volume. Reconcile from an enumeration when spelling is ambiguous.
        if matches!(action, 4 | 5) {
            return None;
        }
        names.insert(OsString::from_wide(&units));
        if names.len() > 512 {
            return None;
        }
        if next == 0 {
            return Some(());
        }
        if next < end || !next.is_multiple_of(4) {
            return None;
        }
        raw = raw.get(next..)?;
    }
}

struct Inbox {
    pending: Mutex<Changes>,
    wake: Box<dyn Fn() + Send + Sync>,
}
struct Source {
    file: File,
    listeners: Mutex<Option<Vec<Weak<Inbox>>>>,
}
impl Drop for Source {
    fn drop(&mut self) {
        // SAFETY: this file is exclusive to this source. The completion port
        // retains the outstanding allocation even after cancellation.
        unsafe {
            CancelIoEx(self.file.as_raw_handle(), ptr::null());
        }
    }
}
/// Subscription to direct changes. Drop to stop listening.
pub struct Subscription {
    _source: Arc<Source>,
    inbox: Arc<Inbox>,
}
impl Subscription {
    /// Drain the bounded set without making any file system calls.
    pub fn drain(&self) -> Changes {
        std::mem::take(&mut *self.inbox.pending.lock().unwrap())
    }
}

// The completion pointer must be the first member for the cast in dispatch.
#[repr(C)]
struct Request {
    operation: OVERLAPPED,
    source: Weak<Source>,
    buffer: [u32; 8192],
}
fn arm(source: &Arc<Source>) -> io::Result<()> {
    let request = Box::into_raw(Box::new(Request {
        operation: OVERLAPPED::default(),
        source: Arc::downgrade(source),
        buffer: [0; 8192],
    }));
    let filter = FILE_NOTIFY_CHANGE_FILE_NAME
        | FILE_NOTIFY_CHANGE_DIR_NAME
        | FILE_NOTIFY_CHANGE_ATTRIBUTES
        | FILE_NOTIFY_CHANGE_SIZE
        | FILE_NOTIFY_CHANGE_LAST_WRITE
        | FILE_NOTIFY_CHANGE_SECURITY;
    // SAFETY: aligned, zeroed OVERLAPPED and buffer remain allocated until
    // dispatch receives completion. Only a rejected submission frees them here.
    unsafe {
        if ReadDirectoryChangesW(
            source.file.as_raw_handle(),
            ptr::addr_of_mut!((*request).buffer).cast(),
            32768,
            0,
            filter,
            ptr::null_mut(),
            request.cast(),
            None,
        ) == 0
        {
            let error = io::Error::last_os_error();
            drop(Box::from_raw(request));
            return Err(error);
        }
    }
    Ok(())
}
fn dispatch(port: Arc<OwnedHandle>) {
    loop {
        let mut bytes = 0;
        let mut key = 0;
        let mut operation = ptr::null_mut();
        // SAFETY: the handle is held throughout the wait and all outputs are writable.
        let ok = unsafe {
            GetQueuedCompletionStatus(
                port.as_raw_handle(),
                &mut bytes,
                &mut key,
                &mut operation,
                u32::MAX,
            )
        };
        if operation.is_null() {
            break;
        }
        // SAFETY: only arm submits to this private port. Each completion
        // returns one allocation whose first field is the OVERLAPPED.
        let request = unsafe { Box::from_raw(operation.cast::<Request>()) };
        let Some(source) = request.source.upgrade() else {
            continue;
        };
        let stopped = ok == 0 || arm(&source).is_err();
        // SAFETY: the completed buffer was initialized and the length is bounded.
        let raw =
            unsafe { std::slice::from_raw_parts(request.buffer.as_ptr().cast::<u8>(), 32768) };
        let listeners: Vec<_> = {
            let mut active = source.listeners.lock().unwrap();
            let listeners = active.iter().flatten().filter_map(Weak::upgrade).collect();
            if stopped {
                *active = None;
            }
            listeners
        };
        for inbox in listeners {
            let mut pending = inbox.pending.lock().unwrap();
            pending.merge(raw.get(..bytes as usize).unwrap_or_default());
            pending.stopped |= stopped;
            drop(pending);
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (inbox.wake)()));
        }
    }
}
#[derive(Default)]
struct Hub {
    port: Option<Arc<OwnedHandle>>,
    sources: HashMap<PathBuf, Weak<Source>>,
}
impl Hub {
    fn attach(&mut self, root: PathBuf, file: File, inbox: Arc<Inbox>) -> io::Result<Subscription> {
        self.sources.retain(|_, v| v.strong_count() > 0);
        let source = if let Some(source) = self.sources.get(&root).and_then(Weak::upgrade) {
            let mut active = source.listeners.lock().unwrap();
            let listeners = active.as_mut().ok_or(io::ErrorKind::BrokenPipe)?;
            listeners.retain(|w| w.strong_count() > 0);
            listeners.push(Arc::downgrade(&inbox));
            drop(active);
            source
        } else {
            if self.port.is_none() {
                // SAFETY: INVALID_HANDLE_VALUE creates an independent port.
                let handle =
                    unsafe { CreateIoCompletionPort(INVALID_HANDLE_VALUE, ptr::null_mut(), 0, 1) };
                if handle.is_null() {
                    return Err(io::Error::last_os_error());
                }
                // SAFETY: the new handle has exactly one owner.
                let port = Arc::new(unsafe { OwnedHandle::from_raw_handle(handle) });
                let worker = port.clone();
                std::thread::Builder::new()
                    .name("ira-events".into())
                    .spawn(move || dispatch(worker))?;
                self.port = Some(port);
            }
            let port = self.port.as_ref().unwrap();
            // SAFETY: both handles remain open while the association is made.
            if unsafe { CreateIoCompletionPort(file.as_raw_handle(), port.as_raw_handle(), 0, 0) }
                .is_null()
            {
                return Err(io::Error::last_os_error());
            }
            let source = Arc::new(Source {
                file,
                listeners: Mutex::new(Some(vec![Arc::downgrade(&inbox)])),
            });
            arm(&source)?;
            self.sources.insert(root, Arc::downgrade(&source));
            source
        };
        Ok(Subscription {
            _source: source,
            inbox,
        })
    }
}
impl Engine {
    /// Subscribe before listing. The callback must only signal a nonblocking wakeup.
    pub fn subscribe(
        &self,
        root: PathBuf,
        location: Location,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> io::Result<Task<Subscription>> {
        static HUBS: [OnceLock<Mutex<Hub>>; 2] = [const { OnceLock::new() }; 2];
        if !root.is_absolute() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let slot = usize::from(crate::engine::remote(&root, location));
        self.lane(&root, location).submit(move |_| {
            let file = OpenOptions::new()
                .access_mode(FILE_LIST_DIRECTORY)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED)
                .open(&root)?;
            let inbox = Arc::new(Inbox {
                pending: Mutex::default(),
                wake: Box::new(wake),
            });
            HUBS[slot]
                .get_or_init(Mutex::default)
                .lock()
                .unwrap()
                .attach(root, file, inbox)
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_truncated_and_unsafe_names() {
        for raw in [
            &[][..],
            &[0; 12],
            &[0, 0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0, 92, 0],
        ] {
            let mut changes = Changes::default();
            changes.merge(raw);
            assert!(changes.rescan);
        }
    }
}
