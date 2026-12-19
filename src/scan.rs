use crate::Kind;
#[cfg(windows)]
mod nt;

/// Directory reader selection. Automatic selection never restarts a partial scan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    /// Try native batches on Windows, otherwise use the standard reader.
    Auto,
    /// Use std::fs::read_dir on every platform.
    Standard,
    /// Require synchronous NT directory queries without fallback.
    #[cfg(windows)]
    Native,
}
use std::{
    ffi::{OsStr, OsString},
    fs, io,
    path::{Path, PathBuf},
    time::SystemTime,
};

/// Information requested for accepted entries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Detail {
    /// Native name and file type.
    Basic,
    /// Include the size of regular files in bytes.
    Sizes,
}

/// Borrows the caller's root without keeping the directory open.
#[derive(Debug)]
pub struct ScanEntry<'a> {
    root: &'a Path,
    /// Name without parent directories.
    pub name: OsString,
    /// File type observed without following links.
    pub kind: Kind,
    /// Only available for regular files in [Detail::Sizes] mode.
    pub bytes: Option<u64>,
    /// Last modification time when provided by the directory reader.
    pub modified: Option<SystemTime>,
    /// Creation time when provided by the directory reader.
    pub created: Option<SystemTime>,
    /// Native Windows file attributes bitmask (0 on non-Windows or Basic mode).
    pub attributes: u32,
}

impl ScanEntry<'_> {
    /// Builds a relative or absolute path from the supplied root.
    pub fn path(&self) -> PathBuf {
        crate::child_path(self.root, self.name.as_ref())
    }
}

/// Read failure. The iterator may still yield more entries.
#[derive(Debug)]
pub struct ScanError {
    /// Entry path if the system provided its name.
    pub path: Option<PathBuf>,
    /// Original system error.
    pub source: io::Error,
}

impl From<ScanError> for io::Error {
    fn from(error: ScanError) -> Self {
        error.source
    }
}

/// Opens a directory and yields entries on demand in file system order.
/// Open errors are immediate. Dropping the iterator stops the scan.
pub fn scan(
    root: &Path,
    detail: Detail,
) -> io::Result<impl Iterator<Item = Result<ScanEntry<'_>, ScanError>>> {
    scan_filtered(root, detail, |_, _| true)
}

/// Like [scan], but applies the filter before requesting file sizes.
/// Read errors reach the caller even when the filter rejects every entry.
pub fn scan_filtered<'a>(
    root: &'a Path,
    detail: Detail,
    accept: impl FnMut(&OsStr, Kind) -> bool,
) -> io::Result<impl Iterator<Item = Result<ScanEntry<'a>, ScanError>>> {
    scan_filtered_with(root, detail, Backend::Auto, accept)
}

/// Select the directory reader explicitly for diagnostics or compatibility.
pub fn scan_with(
    root: &Path,
    detail: Detail,
    backend: Backend,
) -> io::Result<impl Iterator<Item = Result<ScanEntry<'_>, ScanError>>> {
    scan_filtered_with(root, detail, backend, |_, _| true)
}

/// Filter entries while selecting the reader. A batch read error ends the native
/// scan. Failure to classify one reparse point does not discard its siblings.
pub fn scan_filtered_with<'a>(
    root: &'a Path,
    detail: Detail,
    backend: Backend,
    accept: impl FnMut(&OsStr, Kind) -> bool,
) -> io::Result<impl Iterator<Item = Result<ScanEntry<'a>, ScanError>>> {
    scan_until(root, detail, backend, accept, || false)
}

/// Check cancellation before each entry, including entries rejected by the filter.
/// Cancellation closes the reader, yields one Interrupted error and ends the scan.
/// An in-flight synchronous system call cannot be interrupted by this callback.
pub fn scan_until<'a>(
    root: &'a Path,
    detail: Detail,
    backend: Backend,
    accept: impl FnMut(&OsStr, Kind) -> bool,
    cancelled: impl FnMut() -> bool,
) -> io::Result<impl Iterator<Item = Result<ScanEntry<'a>, ScanError>>> {
    #[cfg(windows)]
    {
        let native = match backend {
            Backend::Standard => None,
            Backend::Auto => nt::Directory::open(root, 4096, 32768, true).ok(),
            Backend::Native => Some(nt::Directory::open(root, 4096, 32768, true)?),
        };
        if let Some(dir) = native {
            return Ok(Reader::Native(native_entries(
                root,
                detail,
                accept,
                cancellable(dir, cancelled),
            )));
        }
        Ok(Reader::Standard(entries(
            root,
            detail,
            accept,
            cancellable(fs::read_dir(root)?, cancelled),
        )))
    }
    #[cfg(not(windows))]
    {
        let _ = backend;
        Ok(entries(
            root,
            detail,
            accept,
            cancellable(fs::read_dir(root)?, cancelled),
        ))
    }
}

fn cancellable<T>(
    dir: impl Iterator<Item = io::Result<T>>,
    mut cancelled: impl FnMut() -> bool,
) -> impl Iterator<Item = io::Result<T>> {
    let mut reader = Some(dir);
    std::iter::from_fn(move || {
        let current = reader.as_mut()?;
        if cancelled() {
            reader = None;
            return Some(Err(io::ErrorKind::Interrupted.into()));
        }
        let next = current.next();
        if next.is_none() {
            reader = None;
        }
        next
    })
}

#[cfg(windows)]
fn native_entries(
    root: &Path,
    detail: Detail,
    mut accept: impl FnMut(&OsStr, Kind) -> bool,
    dir: impl Iterator<Item = io::Result<nt::Item>>,
) -> impl Iterator<Item = Result<ScanEntry<'_>, ScanError>> {
    dir.filter_map(move |result| {
        let entry = match result {
            Ok(e) => e,
            Err(source) => return Some(Err(ScanError { path: None, source })),
        };
        let kind = if entry.reparse {
            // FileDirectoryInformation does not include the reparse tag.
            let path = crate::child_path(root, entry.name.as_ref());
            match fs::symlink_metadata(&path) {
                Ok(m) if m.is_symlink() => Kind::Symlink,
                Ok(m) if m.is_dir() => Kind::Directory,
                Ok(m) if m.is_file() => Kind::File,
                Ok(_) => Kind::Other,
                Err(source) => {
                    return Some(Err(ScanError {
                        path: Some(path),
                        source,
                    }));
                }
            }
        } else if entry.directory {
            Kind::Directory
        } else {
            Kind::File
        };
        if !accept(&entry.name, kind) {
            return None;
        }
        Some(Ok(ScanEntry {
            root,
            name: entry.name,
            kind,
            bytes: (detail == Detail::Sizes && kind == Kind::File).then_some(entry.size),
            modified: (detail == Detail::Sizes)
                .then_some(entry.modified)
                .flatten(),
            created: (detail == Detail::Sizes).then_some(entry.created).flatten(),
            attributes: if detail == Detail::Sizes {
                entry.attributes
            } else {
                0
            },
        }))
    })
}

#[cfg(windows)]
enum Reader<N, S> {
    Native(N),
    Standard(S),
}
#[cfg(windows)]
impl<T, N: Iterator<Item = T>, S: Iterator<Item = T>> Iterator for Reader<N, S> {
    type Item = T;
    fn next(&mut self) -> Option<T> {
        match self {
            Self::Native(it) => it.next(),
            Self::Standard(it) => it.next(),
        }
    }
}

fn entries(
    root: &Path,
    detail: Detail,
    mut accept: impl FnMut(&OsStr, Kind) -> bool,
    dir: impl Iterator<Item = io::Result<fs::DirEntry>>,
) -> impl Iterator<Item = Result<ScanEntry<'_>, ScanError>> {
    dir.filter_map(move |item| {
        let item = match item {
            Ok(item) => item,
            Err(source) => return Some(Err(ScanError { path: None, source })),
        };
        let failure = |source| ScanError {
            path: Some(item.path()),
            source,
        };
        let kind = match item.file_type() {
            Ok(t) if t.is_symlink() => Kind::Symlink,
            Ok(t) if t.is_dir() => Kind::Directory,
            Ok(t) if t.is_file() => Kind::File,
            Ok(_) => Kind::Other,
            Err(source) => return Some(Err(failure(source))),
        };
        let name = item.file_name();
        if !accept(&name, kind) {
            return None;
        }
        let (bytes, modified, created, attributes) = if detail == Detail::Sizes {
            // DirEntry::metadata does not follow a link that replaces the file.
            match item.metadata() {
                Ok(m) => {
                    if kind == Kind::File && !m.is_file() {
                        return Some(Err(failure(io::Error::other("Entry type changed"))));
                    }
                    #[cfg(windows)]
                    let attrs = std::os::windows::fs::MetadataExt::file_attributes(&m);
                    #[cfg(not(windows))]
                    let attrs = 0;
                    (
                        (kind == Kind::File).then_some(m.len()),
                        m.modified().ok(),
                        m.created().ok(),
                        attrs,
                    )
                }
                Err(source) if kind == Kind::File => return Some(Err(failure(source))),
                Err(_) => (None, None, None, 0),
            }
        } else {
            (None, None, None, 0)
        };
        Some(Ok(ScanEntry {
            root,
            name,
            kind,
            bytes,
            modified,
            created,
            attributes,
        }))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_preserves_read_errors_and_iteration_continues() {
        let errors = [io::ErrorKind::PermissionDenied, io::ErrorKind::Interrupted];
        let dir = errors.into_iter().map(|kind| Err(io::Error::from(kind)));
        let mut it = entries(Path::new("."), Detail::Sizes, |_, _| false, dir);
        for kind in errors {
            let error = it.next().unwrap().unwrap_err();
            assert!(error.path.is_none());
            assert_eq!(error.source.kind(), kind);
        }
        assert!(it.next().is_none());
    }
}

#[cfg(all(test, windows))]
mod native_tests {
    use super::*;
    use std::{mem::offset_of, os::windows::ffi::OsStrExt};
    use windows_sys::{
        Wdk::Storage::FileSystem::FILE_DIRECTORY_INFORMATION as Record,
        Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT,
    };

    const START: usize = offset_of!(Record, FileName) / 2;
    const LEN: usize = offset_of!(Record, FileNameLength) / 2;

    #[test]
    fn rejects_partial_misaligned_and_overlapping_records() {
        for (next, len) in [(0, 0), (0, 1), (0, 4), (8, 2), (65, 2), (128, 2)] {
            let mut words = [0; START + 1];
            words[0] = next;
            words[LEN] = len;
            words[START] = 97;
            assert_eq!(
                nt::parse(&words).unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
        }
        assert!(nt::parse(&[0; 2]).is_err());
    }

    #[test]
    fn parser_skips_dot_names_and_preserves_reparse_flags() {
        let mut words = [0; START + 2];
        words[LEN] = 4;
        words[START..].copy_from_slice(&[46, 46]);
        assert!(nt::parse(&words).unwrap().1.is_none());
        words[START] = 97;
        words[offset_of!(Record, FileAttributes) / 2] = FILE_ATTRIBUTE_REPARSE_POINT as u16;
        assert!(nt::parse(&words).unwrap().1.unwrap().reparse);
        for bad in [0, 47, 58, 92] {
            words[START] = bad;
            assert!(nt::parse(&words).is_err());
        }
    }

    #[test]
    fn full_size_and_unpaired_surrogates_survive_parsing() {
        let mut words = [0; START + 1];
        words[LEN] = 2;
        words[START] = 0xd800;
        words[offset_of!(Record, EndOfFile) / 2 + 2] = 1;
        let item = nt::parse(&words).unwrap().1.unwrap();
        assert_eq!(item.name.encode_wide().collect::<Vec<_>>(), [0xd800]);
        assert_eq!(item.size, 1u64 << 32);
    }

    #[test]
    fn vanished_reparse_point_and_read_failure_are_visible_between_matches() -> io::Result<()> {
        let dir = crate::test_support::TestDir::new()?;
        let item = |name: &str, reparse| {
            Ok(nt::Item {
                name: name.into(),
                directory: false,
                reparse,
                size: 4,
                created: None,
                modified: None,
                attributes: 0,
            })
        };
        let rows = [
            item("first", false),
            item("gone", true),
            item("last", false),
            Err(io::ErrorKind::PermissionDenied.into()),
        ];
        let mut it = native_entries(
            &dir.0,
            Detail::Sizes,
            |_, kind| kind == Kind::File,
            rows.into_iter(),
        );
        assert_eq!(it.next().unwrap()?.name, "first");
        let failure = it.next().unwrap().unwrap_err();
        assert_eq!(failure.path, Some(dir.0.join("gone")));
        assert_eq!(failure.source.kind(), io::ErrorKind::NotFound);
        assert_eq!(it.next().unwrap()?.name, "last");
        let failure = it.next().unwrap().unwrap_err();
        assert!(failure.path.is_none());
        assert_eq!(failure.source.kind(), io::ErrorKind::PermissionDenied);
        Ok(())
    }

    #[test]
    fn native_and_standard_report_matching_metadata() -> io::Result<()> {
        let dir = crate::test_support::TestDir::new()?;
        let file = dir.0.join("sample.txt");
        std::fs::write(&file, b"hello")?;
        let native = crate::list_with(&dir.0, Backend::Native)?;
        let standard = crate::list_with(&dir.0, Backend::Standard)?;
        assert_eq!(native.len(), 1);
        assert_eq!(standard.len(), 1);
        assert_eq!(native[0].modified, standard[0].modified);
        assert_eq!(native[0].created, standard[0].created);
        assert_eq!(native[0].attributes, standard[0].attributes);
        assert!(native[0].modified.is_some());
        assert!(native[0].attributes != 0);
        Ok(())
    }
}
