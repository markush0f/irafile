use crate::{analysis::paired_change, fixtures::Fixture};
use irafiles::{Detail, Entry, Index, Kind, Query, list, scan};
use std::{
    ffi::OsString,
    fmt::Write,
    hint::black_box,
    io,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::Path,
    ptr,
    time::Instant,
};
use windows_sys::Win32::{
    Foundation::{ERROR_NO_MORE_FILES, HANDLE, INVALID_HANDLE_VALUE},
    Storage::FileSystem::*,
};

struct Search(HANDLE);
impl Drop for Search {
    fn drop(&mut self) {
        // SAFETY: only a successful FindFirstFileExW creates this unique owner.
        unsafe {
            FindClose(self.0);
        }
    }
}

type Item = (OsString, Kind, Option<u64>);

// This reference handles only the controlled fixture: no reparse points or special files.
fn native(
    root: &Path,
    pattern: &str,
    flags: u32,
    mut visit: impl FnMut(Item) -> bool,
) -> io::Result<()> {
    let pattern: Vec<_> = root
        .join(pattern)
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect();
    let mut data = WIN32_FIND_DATAW::default();
    // SAFETY: the pattern is NUL terminated, the output is a writable WIN32_FIND_DATAW,
    // and FindExSearchNameMatch accepts a null search filter.
    let handle = unsafe {
        FindFirstFileExW(
            pattern.as_ptr(),
            FindExInfoBasic,
            (&raw mut data).cast(),
            FindExSearchNameMatch,
            ptr::null(),
            flags,
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    let search = Search(handle);
    loop {
        let end = data
            .cFileName
            .iter()
            .position(|&c| c == 0)
            .ok_or(io::ErrorKind::InvalidData)?;
        let name = &data.cFileName[..end];
        if name != [46] && name != [46, 46] {
            if data.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let is_dir = data.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0;
            let size = ((data.nFileSizeHigh as u64) << 32) | data.nFileSizeLow as u64;
            if !visit((
                OsString::from_wide(name),
                if is_dir { Kind::Directory } else { Kind::File },
                (!is_dir).then_some(size),
            )) {
                break;
            }
        }
        // SAFETY: search owns a live enumeration handle and data stays writable.
        if unsafe { FindNextFileW(search.0, &mut data) } == 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(ERROR_NO_MORE_FILES as i32) {
                return Err(error);
            }
            break;
        }
    }
    Ok(())
}

fn stream(root: &Path, flags: Option<u32>, first: bool) -> io::Result<usize> {
    let mut count = 0;
    let mut visit = |item: Item| {
        black_box(item);
        count += 1;
        !first
    };
    if let Some(flags) = flags {
        native(root, "*", flags, visit)?;
    } else {
        for entry in scan(root, Detail::Sizes)? {
            let e = entry?;
            if !visit((e.name, e.kind, e.bytes)) {
                break;
            }
        }
    }
    Ok(count)
}

fn sorted(root: &Path, flags: u32) -> io::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    native(root, "*", flags, |(name, kind, bytes)| {
        entries.push(Entry {
            path: name.into(),
            kind,
            bytes,
            modified: None,
            created: None,
            attributes: 0,
        });
        true
    })?;
    entries.sort_unstable_by(|a, b| {
        a.kind
            .cmp(&b.kind)
            .then_with(|| a.path.as_os_str().cmp(b.path.as_os_str()))
    });
    for entry in &mut entries {
        entry.path = root.join(&entry.path);
    }
    Ok(entries)
}

fn compare<T>(
    csv: &mut String,
    label: &str,
    n: usize,
    work: impl Fn(Option<u32>) -> io::Result<T>,
    check: impl Fn(&T),
) -> io::Result<()> {
    let mut series = [[0u128; 31]; 3];
    for round in 0..32 {
        for j in 0..3 {
            let id = (round + j) % 3;
            let flags = [None, Some(0), Some(FIND_FIRST_EX_LARGE_FETCH)][id];
            let start = Instant::now();
            let value = black_box(work(flags)?);
            let elapsed = start.elapsed().as_nanos();
            check(&value);
            drop(value);
            if round != 0 {
                series[id][round - 1] = elapsed;
            }
        }
    }
    for (i, key) in ["ira", "win", "large"].iter().enumerate() {
        let change = paired_change(&series[i], &series[0])?;
        let mut row = series[i];
        row.sort_unstable();
        writeln!(csv, "{label}_{key},{n},{},{},{change:.3}", row[15], row[29]).unwrap();
    }
    Ok(())
}

pub fn run(full: bool) -> io::Result<String> {
    let mut csv = String::from("case,n,median_ns,p95_ns,ira_vs_case_pct\n");
    let sizes: &[usize] = if full { &[10_000, 100_000] } else { &[100] };
    for &n in sizes {
        let mut fixture = Fixture::new(n)?;
        let root = &fixture.root;
        assert_eq!(
            native(root, "missing", 0, |_| false).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        let expected = list(root)?;
        assert_eq!(expected.len(), n);
        for flags in [0, FIND_FIRST_EX_LARGE_FETCH] {
            let reference = sorted(root, flags)?;
            assert_eq!(reference.len(), n);
            for (a, b) in reference.iter().zip(&expected) {
                assert_eq!((&a.path, a.kind, a.bytes), (&b.path, b.kind, b.bytes));
            }
        }
        drop(expected);
        compare(
            &mut csv,
            "first",
            n,
            |flags| stream(root, flags, true),
            |&count| assert_eq!(count, 1),
        )?;
        compare(
            &mut csv,
            "sizes",
            n,
            |flags| stream(root, flags, false),
            |&count| assert_eq!(count, n),
        )?;
        compare(
            &mut csv,
            "list",
            n,
            |flags| match flags {
                None => list(root),
                Some(f) => sorted(root, f),
            },
            |v| assert_eq!(v.len(), n),
        )?;
        // Compare an already built snapshot with live exact-name lookups.
        // This is a separate workload, never a substitute for the enumeration results.
        let target = crate::fixtures::name(n - 1);
        let start = Instant::now();
        let index = Index::build(root)?;
        let build = start.elapsed().as_nanos();
        assert_eq!(index.len(), n);
        eprintln!("Index build ({n} entries, one pass): {build} ns");
        compare(
            &mut csv,
            "lookup",
            n,
            |flags| {
                let mut found = None;
                if let Some(flags) = flags {
                    native(root, &target, flags, |item| {
                        found = Some(item);
                        false
                    })?;
                } else {
                    found = index
                        .search(Query {
                            name: Some(target.as_ref()),
                            ..Default::default()
                        })
                        .next()
                        .map(|hit| (hit.name().to_owned(), hit.kind(), hit.bytes()));
                }
                found.ok_or_else(|| io::ErrorKind::NotFound.into())
            },
            |item| assert_eq!(item, &(OsString::from(&target), Kind::File, Some(3))),
        )?;
        fixture.clean()?;
    }
    Ok(csv)
}
#[path = "nt.rs"]
mod nt;

#[derive(Clone, Copy)]
enum Backend {
    Standard,
    Production,
    Win32,
    Batch(usize, usize),
    Experimental(usize),
}

impl Backend {
    fn walk(self, root: &Path, mut visit: impl FnMut(Item) -> bool) -> io::Result<()> {
        match self {
            Self::Win32 => native(root, "*", 0, visit),
            Self::Experimental(n) => nt::experimental(root, n, visit),
            Self::Batch(first, rest) => nt::walk(root, first, rest, visit),
            Self::Standard | Self::Production => {
                let backend = if matches!(self, Self::Production) {
                    irafiles::Backend::Auto
                } else {
                    irafiles::Backend::Standard
                };
                for e in irafiles::scan_with(root, Detail::Sizes, backend)? {
                    let e = e?;
                    if !visit((e.name, e.kind, e.bytes)) {
                        break;
                    }
                }
                Ok(())
            }
        }
    }
}

// Use the same grouping and path strategy for Win32 and the NT experiment.
fn batch_listing(backend: Backend, root: &Path) -> io::Result<Vec<Entry>> {
    if matches!(backend, Backend::Production) {
        return list(root);
    }
    if matches!(backend, Backend::Standard) {
        return irafiles::list_with(root, irafiles::Backend::Standard);
    }
    let mut entries = Vec::new();
    let mut directories = Vec::new();
    backend.walk(root, |(name, kind, bytes)| {
        let group = if kind == Kind::Directory {
            &mut directories
        } else {
            &mut entries
        };
        group.push(Entry {
            path: name.into(),
            kind,
            bytes,
            modified: None,
            created: None,
            attributes: 0,
        });
        true
    })?;
    directories.sort_unstable_by(|a, b| a.path.as_os_str().cmp(b.path.as_os_str()));
    entries.sort_unstable_by(|a, b| {
        a.kind
            .cmp(&b.kind)
            .then_with(|| a.path.as_os_str().cmp(b.path.as_os_str()))
    });
    let count = directories.len();
    entries.extend(directories);
    entries.rotate_right(count);
    for entry in &mut entries {
        let mut path = std::path::PathBuf::with_capacity(
            root.as_os_str().len() + entry.path.as_os_str().len() + 1,
        );
        path.push(root);
        path.push(&entry.path);
        entry.path = path;
    }
    Ok(entries)
}

fn series<T, const N: usize>(
    csv: &mut String,
    n: usize,
    label: &str,
    modes: [(&str, Backend); N],
    work: impl Fn(Backend) -> io::Result<T>,
    check: impl Fn(&T),
) -> io::Result<()> {
    let mut samples = [[0u128; 31]; N];
    for round in 0..32 {
        for j in 0..N {
            let id = (round + j) % N;
            let start = Instant::now();
            let value = black_box(work(modes[id].1)?);
            let elapsed = start.elapsed().as_nanos();
            check(&value);
            drop(value);
            if round > 0 {
                samples[id][round - 1] = elapsed;
            }
        }
    }
    let control = modes
        .iter()
        .position(|(_, backend)| matches!(backend, Backend::Win32))
        .unwrap();
    for (i, (key, _)) in modes.iter().enumerate() {
        let change = paired_change(&samples[control], &samples[i])?;
        let mut row = samples[i];
        row.sort_unstable();
        writeln!(csv, "{label}_{key},{n},{},{},{change:.3}", row[15], row[29]).unwrap();
    }
    Ok(())
}

pub fn batches(full: bool) -> io::Result<String> {
    use Backend::*;
    const MODES: [(&str, Backend); 17] = [
        ("std", Standard),
        ("win", Win32),
        ("nt4", Batch(4096, 4096)),
        ("nt16", Batch(16384, 16384)),
        ("nt64", Batch(65536, 65536)),
        ("nt128", Batch(131072, 131072)),
        ("nt256", Batch(262144, 262144)),
        ("full64", Experimental(0)),
        ("pipe1", Experimental(1)),
        ("pipe2", Experimental(2)),
        ("pipe4", Experimental(4)),
        ("adaptive", Batch(4096, 65536)),
        ("nt8", Batch(8192, 8192)),
        ("nt32", Batch(32768, 32768)),
        ("fast", Batch(4096, 16384)),
        ("split32", Batch(4096, 32768)),
        ("ira", Production),
    ];
    let mut csv = String::from("case,n,median_ns,p95_ns,vs_win_pct\n");
    let sizes: &[usize] = if full { &[10_000, 100_000] } else { &[100] };
    for &n in sizes {
        let mut fixture = Fixture::new(n)?;
        let root = &fixture.root;
        let mut expected = Vec::new();
        Standard.walk(root, |item| {
            expected.push(item);
            true
        })?;
        expected.sort_unstable();
        assert_eq!(expected.len(), n);
        for (_, mode) in MODES {
            let mut rows = Vec::new();
            mode.walk(root, |item| {
                rows.push(item);
                true
            })?;
            rows.sort_unstable();
            assert_eq!(rows, expected);
        }
        drop(expected);
        for (label, limit) in [("first", 1), ("sizes", usize::MAX)] {
            series(
                &mut csv,
                n,
                label,
                MODES,
                |backend| {
                    let mut count = 0;
                    backend.walk(root, |item| {
                        black_box(item);
                        count += 1;
                        count < limit
                    })?;
                    Ok(count)
                },
                |&count| assert_eq!(count, n.min(limit)),
            )?;
        }
        let listings = MODES;
        let reference = list(root)?;
        for (_, backend) in listings {
            let result = batch_listing(backend, root)?;
            assert_eq!(result.len(), n);
            for (a, b) in reference.iter().zip(result) {
                assert_eq!(
                    (a.path.as_os_str(), a.kind, a.bytes),
                    (b.path.as_os_str(), b.kind, b.bytes)
                );
            }
        }
        drop(reference);
        series(
            &mut csv,
            n,
            "list",
            listings,
            |backend| batch_listing(backend, root),
            |v| assert_eq!(v.len(), n),
        )?;
        fixture.clean()?;
    }
    Ok(csv)
}
