//! Windows operations on trusted parent directories. Final links and streams are rejected.
//! Destinations never replace existing entries. Cross-volume moves fail without copying.
use crate::index::is_link;
use crate::{Engine, Location, Task, engine::remote};
use std::{ffi::OsString, sync::Arc};

/// Conservative verified-copy concurrency. Call on a worker because probing
/// the volume may block. Unknown media and rotational drives stay serial.
pub fn copy_workers(source: &Path, target: &Path) -> usize {
    fn limit(path: &Path) -> usize {
        use std::{
            os::windows::fs::OpenOptionsExt,
            path::{Component, Prefix},
        };
        use windows_sys::Win32::System::{IO::DeviceIoControl, Ioctl::*};
        if remote(path, Location::Local) {
            return 2;
        }
        let Some(Component::Prefix(prefix)) = path.components().next() else {
            return 1;
        };
        let Prefix::Disk(letter) = prefix.kind() else {
            return 1;
        };
        let volume = format!(r"\\.\{}:", char::from(letter));
        let Ok(file) = std::fs::OpenOptions::new().access_mode(0).open(volume) else {
            return 1;
        };
        let query = STORAGE_PROPERTY_QUERY {
            PropertyId: StorageDeviceSeekPenaltyProperty,
            QueryType: PropertyStandardQuery,
            ..Default::default()
        };
        let mut response = [0u8; size_of::<DEVICE_SEEK_PENALTY_DESCRIPTOR>()];
        let mut returned = 0;
        // SAFETY: this synchronous call borrows a live file, initialized
        // property query and bounded writable output only until it returns.
        let ok = unsafe {
            DeviceIoControl(
                file.as_raw_handle(),
                IOCTL_STORAGE_QUERY_PROPERTY,
                std::ptr::from_ref(&query).cast(),
                size_of_val(&query) as u32,
                response.as_mut_ptr().cast(),
                response.len() as u32,
                &mut returned,
                std::ptr::null_mut(),
            )
        };
        let offset = std::mem::offset_of!(DEVICE_SEEK_PENALTY_DESCRIPTOR, IncursSeekPenalty);
        if ok != 0 && returned as usize > offset && response[offset] == 0 {
            4
        } else {
            1
        }
    }
    limit(source).min(limit(target))
}

/// One operation on trusted absolute paths. All destinations must be unused.
pub enum Operation {
    CopyVerified {
        source: PathBuf,
        destination: PathBuf,
    },
    Move {
        source: PathBuf,
        destination: PathBuf,
    },
    Rename {
        source: PathBuf,
        name: OsString,
    },
    Delete {
        path: PathBuf,
    },
}

impl Engine {
    /// Queue a write away from local navigation. Successful changes evict
    /// cached listings and previews. Refresh any independently held index.
    /// Cancellation is cooperative during copies and before other operations.
    pub fn execute(
        self: &Arc<Self>,
        operation: Operation,
        location: Location,
    ) -> io::Result<Task<()>> {
        use Operation::*;
        let (source, target) = match &operation {
            CopyVerified {
                source,
                destination,
            }
            | Move {
                source,
                destination,
            } => (source, Some(destination)),
            Rename { source, .. } | Delete { path: source } => (source, None),
        };
        if !source.is_absolute() || target.is_some_and(|p| !p.is_absolute()) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let lane = if remote(source, location) || target.is_some_and(|p| remote(p, location)) {
            self.lane(source, Location::Remote)
        } else {
            &self.writes
        };
        let engine = self.clone();
        lane.submit(move |flag| {
            match operation {
                CopyVerified {
                    source,
                    destination,
                } => {
                    copy_verified(&source, &destination, |_, _| flag.load(Ordering::Acquire))?;
                }
                Move {
                    source,
                    destination,
                } => move_entry(&source, &destination)?,
                Rename { source, name } => rename(&source, &name)?,
                Delete { path } => delete(&path)?,
            }
            engine.invalidate();
            Ok(())
        })
    }
}
use std::{
    ffi::OsStr,
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, Write},
    mem::{offset_of, size_of},
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawHandle},
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};
use windows_sys::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE};
use windows_sys::Win32::Storage::FileSystem::*;

/// Reject separators, streams, DOS devices and normalized aliases.
pub fn validate_name(name: &OsStr) -> io::Result<()> {
    let path = Path::new(name);
    let bytes = name.as_encoded_bytes();
    let stem = name.to_string_lossy();
    let stem = stem
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    let device = matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"))
        .is_some_and(|n| n.chars().count() == 1 && "0123456789¹²³".contains(n));
    if device
        || !matches!(path.components().next(),Some(Component::Normal(n)) if n==name)
        || bytes.iter().any(|b| b":*?\"<>|".contains(b) || *b < 32)
        || matches!(bytes.last(), Some(b'.' | b' '))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Expected one ordinary file name",
        ));
    }
    Ok(())
}

fn checked(path: &Path) -> io::Result<PathBuf> {
    let name = path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    // Path::file_name normalizes trailing separators and dot components.
    // A destructive request must identify the final component literally.
    if !path
        .as_os_str()
        .as_encoded_bytes()
        .ends_with(name.as_encoded_bytes())
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    validate_name(name)?;
    let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let parent = if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent
    };
    Ok(fs::canonicalize(parent)?.join(name))
}

pub(crate) fn open(path: &Path, modify: bool) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS);
    if modify {
        options.access_mode(DELETE | FILE_READ_ATTRIBUTES);
    } else {
        options.read(true);
    }
    let file = options.open(checked(path)?)?;
    let meta = file.metadata()?;
    if is_link(&meta) || !(meta.is_file() || meta.is_dir()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Links and special entries are unsupported",
        ));
    }
    Ok(file)
}

fn publish(file: &File, destination: &Path) -> io::Result<()> {
    let wide: Vec<_> = destination.as_os_str().encode_wide().collect();
    if wide.len() > 32767 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let bytes = wide.len() * 2;
    let size = size_of::<FILE_RENAME_INFO>() + bytes;
    // The first union field stays zero (no replacement). Use aligned storage for the flexible array.
    let mut storage = vec![0usize; size.div_ceil(size_of::<usize>())];
    let ptr = storage.as_mut_ptr().cast::<u8>();
    // SAFETY: FILE_RENAME_INFO is pointer-aligned. The allocation includes the entire
    // UTF-16 tail, and both buffers and the live file handle outlast this synchronous call.
    let ok = unsafe {
        (*ptr.cast::<FILE_RENAME_INFO>()).FileNameLength = bytes as u32;
        ptr.add(offset_of!(FILE_RENAME_INFO, FileName))
            .cast::<u16>()
            .copy_from_nonoverlapping(wide.as_ptr(), wide.len());
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileRenameInfo,
            ptr.cast(),
            size as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn dispose(file: &File) -> io::Result<()> {
    let info = FILE_DISPOSITION_INFO { DeleteFile: true };
    // SAFETY: the live handle and matching fixed-size disposition structure outlast the call.
    let ok = unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileDispositionInfo,
            (&raw const info).cast(),
            size_of::<FILE_DISPOSITION_INFO>() as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Volume and file identifiers plus creation time to guard against ID reuse.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Identity {
    volume: u64,
    id: [u8; 16],
    created: u64,
}

impl Identity {
    /// Stable little-endian session representation. Never use as authorization.
    pub fn to_bytes(self) -> [u8; 32] {
        let mut bytes = [0; 32];
        bytes[..8].copy_from_slice(&self.volume.to_le_bytes());
        bytes[8..24].copy_from_slice(&self.id);
        bytes[24..].copy_from_slice(&self.created.to_le_bytes());
        bytes
    }

    /// Restore a comparison token. A guarded move still opens and verifies the source.
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self {
            volume: u64::from_le_bytes(bytes[..8].try_into().unwrap()),
            id: bytes[8..24].try_into().unwrap(),
            created: u64::from_le_bytes(bytes[24..].try_into().unwrap()),
        }
    }
}

fn handle_identity(file: &File) -> io::Result<Identity> {
    use std::os::windows::fs::MetadataExt;
    let mut info = FILE_ID_INFO::default();
    // SAFETY: the live file handle and correctly sized output remain valid throughout.
    if unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileIdInfo,
            (&mut info as *mut FILE_ID_INFO).cast(),
            size_of::<FILE_ID_INFO>() as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    if info.FileId.Identifier == [0; 16] {
        return Err(io::ErrorKind::Unsupported.into());
    }
    Ok(Identity {
        volume: info.VolumeSerialNumber,
        id: info.FileId.Identifier,
        created: file.metadata()?.creation_time(),
    })
}

/// Capture a regular file or directory identity without following the final link.
pub fn identity(path: &Path) -> io::Result<Identity> {
    handle_identity(&open(path, true)?)
}

/// Check identity and move using the very same handle. Never replace a destination.
pub fn move_if_unchanged(source: &Path, destination: &Path, expected: Identity) -> io::Result<()> {
    let file = open(source, true)?;
    if handle_identity(&file)? != expected {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Source changed",
        ));
    }
    publish(&file, &checked(destination)?)
}

/// Move a file or directory within the same volume without overwriting the destination.
/// Moving to a caller-owned recovery directory is a reversible alternative to deletion.
pub fn move_entry(source: &Path, destination: &Path) -> io::Result<()> {
    let target = checked(destination)?;
    publish(&open(source, true)?, &target)
}

/// Rename an entry inside its current directory. Reject paths and stream names.
pub fn rename(source: &Path, new_name: &OsStr) -> io::Result<()> {
    validate_name(new_name)?;
    move_entry(source, &source.with_file_name(new_name))
}

/// Permanently remove a file or empty directory by handle. Never recurses.
/// Windows can defer the final removal until other open handles close.
pub fn delete(path: &Path) -> io::Result<()> {
    dispose(&open(path, true)?)
}

struct Pending {
    file: File,
    cleanup: bool,
}
impl Drop for Pending {
    fn drop(&mut self) {
        if self.cleanup {
            let _ = dispose(&self.file);
        }
    }
}

fn stage(target: &Path) -> io::Result<(Pending, PathBuf)> {
    let parent = target.parent().ok_or(io::ErrorKind::InvalidInput)?;
    static NEXT: AtomicU64 = AtomicU64::new(0);
    for _ in 0..128 {
        let path = parent.join(format!(
            ".irafiles-{}-{}.tmp",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        // A caller can request a destination matching the staging pattern.
        if path.as_os_str().eq_ignore_ascii_case(target.as_os_str()) {
            continue;
        }
        match OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .access_mode(DELETE | GENERIC_READ | GENERIC_WRITE)
            .share_mode(0)
            .open(&path)
        {
            Ok(file) => {
                return Ok((
                    Pending {
                        file,
                        cleanup: true,
                    },
                    path,
                ));
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

/// Copy the default data stream of a regular file. ACLs, timestamps and alternate
/// streams are not copied. The callback receives bytes copied and total bytes,
/// including during verification. Return true to cancel before publication.
pub fn copy_verified(
    source: &Path,
    destination: &Path,
    mut cancel: impl FnMut(u64, u64) -> bool,
) -> io::Result<u64> {
    copy_with_progress(source, destination, |phase, done, total| {
        cancel(
            if phase == CopyPhase::Verify {
                total
            } else {
                done
            },
            total,
        )
    })
}

/// Current pass over the default data stream.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum CopyPhase {
    Copy,
    Resume,
    Verify,
}

/// Same guarantees as copy_verified. Progress resets for the verification pass.
/// Returning true at any checkpoint cancels publication and removes the staged file.
pub fn copy_with_progress(
    source: &Path,
    destination: &Path,
    cancel: impl FnMut(CopyPhase, u64, u64) -> bool,
) -> io::Result<u64> {
    copy_stream(source, destination, None, None, cancel)
}

/// A trusted local checkpoint for one staged copy. The partial length comes
/// from the reopened file, never from a counter in the checkpoint.
#[derive(Clone, Debug)]
pub struct Resume {
    pub path: PathBuf,
    pub partial: Identity,
    pub source: Identity,
}

/// Persist a checkpoint before writing. Retain the staging file on I/O failure.
/// A cancelled copy removes its temporary file. On resume compare the entire
/// prefix before appending, then verify both streams again before publication.
pub fn copy_resumable(
    source: &Path,
    destination: &Path,
    resume: Option<&Resume>,
    mut persist: impl FnMut(&Resume) -> io::Result<()>,
    cancel: impl FnMut(CopyPhase, u64, u64) -> bool,
) -> io::Result<u64> {
    copy_stream(source, destination, resume, Some(&mut persist), cancel)
}

type SaveCheckpoint<'a> = &'a mut dyn FnMut(&Resume) -> io::Result<()>;

fn copy_stream(
    source: &Path,
    destination: &Path,
    resume: Option<&Resume>,
    persist: Option<SaveCheckpoint<'_>>,
    mut cancel: impl FnMut(CopyPhase, u64, u64) -> bool,
) -> io::Result<u64> {
    let mut input = open(source, false)?;
    let meta = input.metadata()?;
    if !meta.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let target = checked(destination)?;
    if target.try_exists()? {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    let len = meta.len();
    let recoverable = persist.is_some();
    let (mut pending, temp) = if let Some(record) = resume {
        let path = checked(&record.path)?;
        let name = path.file_name().unwrap().as_encoded_bytes();
        if path.parent() != target.parent()
            || !name.starts_with(b".irafiles-")
            || !name.ends_with(b".tmp")
            || handle_identity(&input)? != record.source
        {
            return Err(io::Error::other("Copy source or staging path changed"));
        }
        let file = OpenOptions::new()
            .access_mode(DELETE | GENERIC_READ | GENERIC_WRITE)
            .share_mode(0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(&path)?;
        let meta = file.metadata()?;
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: the open handle and writable structure live through the synchronous call.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
            return Err(io::Error::last_os_error());
        }
        if !meta.is_file()
            || is_link(&meta)
            || info.nNumberOfLinks != 1
            || meta.len() > len
            || handle_identity(&file)? != record.partial
        {
            return Err(io::Error::other("Staging file changed"));
        }
        (
            Pending {
                file,
                cleanup: false,
            },
            path,
        )
    } else {
        let (mut pending, path) = stage(&target)?;
        if let Some(save) = persist {
            save(&Resume {
                path: path.clone(),
                partial: handle_identity(&pending.file)?,
                source: handle_identity(&input)?,
            })?;
            pending.cleanup = false;
        }
        (pending, path)
    };
    let mut cancelled = false;
    let result = (|| {
        // Keep a nonempty read buffer even for an empty source so EOF is
        // observed rather than inferred from a zero-length read.
        let chunk = len.clamp(1, 256 * 1024) as usize;
        let mut storage = vec![0; 2 * chunk];
        let (left, right) = storage.split_at_mut(chunk);
        let mut copied = 0;
        let prefix = pending.file.metadata()?.len();
        while copied < prefix {
            if cancel(CopyPhase::Resume, copied, prefix) {
                cancelled = true;
                return Err(io::ErrorKind::Interrupted.into());
            }
            let n = (prefix - copied).min(chunk as u64) as usize;
            input.read_exact(&mut left[..n])?;
            pending.file.read_exact(&mut right[..n])?;
            if left[..n] != right[..n] {
                return Err(io::Error::other("Saved prefix differs from source"));
            }
            copied += n as u64;
        }
        loop {
            if cancel(CopyPhase::Copy, copied, len) {
                cancelled = true;
                return Err(io::ErrorKind::Interrupted.into());
            }
            let n = input.read(left)?;
            if n == 0 {
                break;
            }
            pending.file.write_all(&left[..n])?;
            copied += n as u64;
        }
        pending.file.sync_all()?;
        input.rewind()?;
        pending.file.rewind()?;
        if copied != len || pending.file.metadata()?.len() != len {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut verified = 0u64;
        loop {
            if cancel(CopyPhase::Verify, verified, len) {
                cancelled = true;
                return Err(io::ErrorKind::Interrupted.into());
            }
            let n = input.read(left)?;
            if n == 0 {
                break;
            }
            pending.file.read_exact(&mut right[..n])?;
            if left[..n] != right[..n] {
                return Err(io::ErrorKind::InvalidData.into());
            }
            verified += n as u64;
        }
        if verified != len {
            return Err(io::ErrorKind::InvalidData.into());
        }
        publish(&pending.file, &target)?;
        Ok(copied)
    })();
    // Disarm cleanup after publication. On unwind Pending still owns the staging handle.
    pending.cleanup = false;
    if let Err(error) = &result
        && (!recoverable || cancelled)
        && let Err(cleanup) = dispose(&pending.file)
    {
        return Err(io::Error::other(format!(
            "{error}; cleanup failed for {}: {cleanup}",
            temp.display()
        )));
    }
    result
}

/// Create a new empty file or directory in a trusted absolute directory.
/// Never truncate an existing file.
pub fn create(parent: &Path, name: &OsStr, directory: bool) -> io::Result<PathBuf> {
    validate_name(name)?;
    if !parent.is_absolute() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let path = parent.join(name);
    if directory {
        fs::create_dir(&path)?;
    } else {
        File::create_new(&path)?;
    }
    Ok(path)
}
