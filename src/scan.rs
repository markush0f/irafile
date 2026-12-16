use crate::Kind;
use std::{
    ffi::{OsStr, OsString},
    fs, io,
    path::{Path, PathBuf},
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
    Ok(entries(root, detail, accept, fs::read_dir(root)?))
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
        let bytes = if detail == Detail::Sizes && kind == Kind::File {
            // DirEntry::metadata does not follow a link that replaces the file.
            match item.metadata() {
                Ok(m) if m.is_file() => Some(m.len()),
                Ok(_) => {
                    return Some(Err(failure(io::Error::other("Entry type changed"))));
                }
                Err(source) => return Some(Err(failure(source))),
            }
        } else {
            None
        };
        Some(Ok(ScanEntry {
            root,
            name,
            kind,
            bytes,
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
