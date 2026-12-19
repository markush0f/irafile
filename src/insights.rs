//! Read-only reports for trusted directory trees. File comparisons cover only the
//! default stream. These reports never authorize deletion or replacement.
use crate::{Index, Kind, Query, operations::open};
use std::{
    collections::BTreeMap,
    io::{self, Read},
    path::{Path, PathBuf},
};

/// Logical bytes per top-level item, largest first. Hard links count per path.
pub fn usage(index: &Index) -> io::Result<Vec<(PathBuf, u64)>> {
    let mut totals = BTreeMap::<PathBuf, u64>::new();
    for hit in index.search(Query {
        kind: Some(Kind::File),
        ..Default::default()
    }) {
        let path = hit.path();
        let top = path
            .strip_prefix(index.root())
            .unwrap()
            .iter()
            .next()
            .unwrap();
        let total = totals.entry(index.root().join(top)).or_default();
        *total = total
            .checked_add(hit.bytes().unwrap())
            .ok_or(io::ErrorKind::InvalidData)?;
    }
    let mut result: Vec<_> = totals.into_iter().collect();
    result.sort_by_key(|(_, size)| std::cmp::Reverse(*size));
    Ok(result)
}

fn equal(a: &Path, b: &Path) -> io::Result<bool> {
    let mut left = open(a, false)?;
    let mut right = open(b, false)?;
    if left.metadata()?.len() != right.metadata()?.len() {
        return Ok(false);
    }
    let mut buf = vec![0; 128 * 1024];
    let (a, b) = buf.split_at_mut(64 * 1024);
    loop {
        let n = left.read(a)?;
        if n == 0 {
            return Ok(right.read(b)? == 0);
        }
        right.read_exact(&mut b[..n])?;
        if a[..n] != b[..n] {
            return Ok(false);
        }
    }
}

/// Group equal nonempty streams by size, CRC and exact comparison. Hard links
/// may share storage. A failed read aborts the report.
pub fn duplicates(index: &Index) -> io::Result<Vec<Vec<PathBuf>>> {
    let mut sizes = BTreeMap::<u64, Vec<_>>::new();
    for hit in index.search(Query {
        kind: Some(Kind::File),
        min_bytes: Some(1),
        ..Default::default()
    }) {
        sizes.entry(hit.bytes().unwrap()).or_default().push(hit);
    }
    let mut result = vec![];
    let mut buffer = vec![0; 64 * 1024];
    for hits in sizes.into_values().filter(|v| v.len() > 1) {
        let mut buckets = BTreeMap::<u32, Vec<Vec<PathBuf>>>::new();
        for hit in hits {
            let path = hit.path();
            let mut input = open(&path, false)?;
            let mut crc = crc32fast::Hasher::new();
            loop {
                let n = input.read(&mut buffer)?;
                if n == 0 {
                    break;
                }
                crc.update(&buffer[..n]);
            }
            let groups = buckets.entry(crc.finalize()).or_default();
            let mut matched = false;
            for group in groups.iter_mut() {
                if equal(&group[0], &path)? {
                    group.push(path.clone());
                    matched = true;
                    break;
                }
            }
            if !matched {
                groups.push(vec![path]);
            }
        }
        result.extend(buckets.into_values().flatten().filter(|g| g.len() > 1));
    }
    Ok(result)
}

/// Direct regular files only. Missing paths are candidates for a no-replace
/// copy. Treat all existing names, including directories and links, as occupied.
pub fn missing(source: &Path, target: &Path) -> io::Result<Vec<PathBuf>> {
    let mut paths = vec![];
    for entry in crate::list(source)? {
        if entry.kind != Kind::File {
            continue;
        }
        let dest = target.join(entry.path.file_name().unwrap());
        match dest.symlink_metadata() {
            Err(e) if e.kind() == io::ErrorKind::NotFound => paths.push(entry.path),
            Err(e) => return Err(e),
            Ok(_) => {}
        }
    }
    Ok(paths)
}

/// Relative names with different contents or types in both panels. Missing
/// names are reported separately by missing(). Skip subdirectories.
pub fn conflicts(source: &Path, target: &Path) -> io::Result<Vec<PathBuf>> {
    let mut paths = vec![];
    for entry in crate::list(source)? {
        if entry.kind != Kind::File {
            continue;
        }
        let name = entry.path.file_name().unwrap();
        let dest = target.join(name);
        match dest.symlink_metadata() {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
            Ok(meta)
                if !meta.is_file()
                    || crate::index::is_link(&meta)
                    || !equal(&entry.path, &dest)? =>
            {
                paths.push(name.into())
            }
            Ok(_) => {}
        }
    }
    Ok(paths)
}

/// Reject overlapping trees and untrusted reparse points. Directory parents
/// are assumed stable while a job runs. Never descend into a link.
pub fn sync_roots(source: &Path, target: &Path) -> io::Result<()> {
    for root in [source, target] {
        crate::index::check_directory(root)?;
    }
    let a = std::fs::canonicalize(source)?;
    let b = std::fs::canonicalize(target)?;
    if a.starts_with(&b) || b.starts_with(&a) {
        return Err(io::Error::other("Choose two separate directory trees"));
    }
    Ok(())
}

/// Resolve a relative file under the two roots. Reject links and aliases at
/// every level, including during recovery. Create only missing target folders.
pub fn sync_destination(source: &Path, target: &Path, path: &Path) -> io::Result<PathBuf> {
    crate::index::check_directory(source)?;
    crate::index::check_directory(target)?;
    let relative = path
        .strip_prefix(source)
        .map_err(|_| io::ErrorKind::InvalidInput)?;
    let mut from = source.to_owned();
    let mut to = target.to_owned();
    let mut parts = relative.iter().peekable();
    while let Some(part) = parts.next() {
        crate::operations::validate_name(part)?;
        from.push(part);
        to.push(part);
        if parts.peek().is_some() {
            crate::index::check_directory(&from)?;
            ensure_directory(&to)?;
        }
    }
    if to == target {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(to)
}

fn ensure_directory(path: &Path) -> io::Result<()> {
    match std::fs::create_dir(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            crate::index::check_directory(path).map(|_| ())
        }
        Err(e) => Err(e),
    }
}

/// One-way additive synchronization plan. Create missing folders (including
/// empty ones) and return regular files still to copy. No replacement or deletion.
/// An error may leave already created empty directories in place.
pub fn sync_missing(source: &Path, target: &Path) -> io::Result<Vec<PathBuf>> {
    sync_roots(source, target)?;
    let mut todo = vec![(source.to_owned(), target.to_owned())];
    let mut files = vec![];
    while let Some((from, to)) = todo.pop() {
        crate::index::check_directory(&from)?;
        crate::index::check_directory(&to)?;
        for entry in crate::list(&from)? {
            let name = entry.path.file_name().unwrap();
            crate::operations::validate_name(name)?;
            let dest = to.join(name);
            match entry.kind {
                Kind::Directory => {
                    ensure_directory(&dest)?;
                    todo.push((entry.path, dest));
                }
                Kind::File => match dest.symlink_metadata() {
                    Ok(_) => {}
                    Err(e) if e.kind() == io::ErrorKind::NotFound => files.push(entry.path),
                    Err(e) => return Err(e),
                },
                _ => {}
            }
        }
    }
    Ok(files)
}
