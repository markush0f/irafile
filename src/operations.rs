//! Windows operations on trusted parent directories. Final links and streams are rejected.
//! Destinations never replace existing entries. Cross-volume moves fail without copying.
use crate::index::is_link;
use crate::{Engine, Location, Task, engine::remote};
use std::{ffi::OsString, sync::Arc};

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

fn validate_name(name: &OsStr) -> io::Result<()> {
    let path = Path::new(name);
    let bytes = name.as_encoded_bytes();
    if !matches!(path.components().next(),Some(Component::Normal(n)) if n==name)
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

fn open(path: &Path, modify: bool) -> io::Result<File> {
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
    let (mut pending, temp) = stage(&target)?;
    let result = (|| {
        // Keep a nonempty read buffer even for an empty source so EOF is
        // observed rather than inferred from a zero-length read.
        let chunk = len.clamp(1, 256 * 1024) as usize;
        let mut storage = vec![0; 2 * chunk];
        let (left, right) = storage.split_at_mut(chunk);
        let mut copied = 0;
        loop {
            if cancel(copied, len) {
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
            if cancel(copied, len) {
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
        && let Err(cleanup) = dispose(&pending.file)
    {
        return Err(io::Error::other(format!(
            "{error}; cleanup failed for {}: {cleanup}",
            temp.display()
        )));
    }
    result
}
