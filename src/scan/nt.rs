use std::{
    ffi::OsString,
    fs::OpenOptions,
    io,
    mem::offset_of,
    os::windows::{ffi::OsStringExt, fs::OpenOptionsExt, io::AsRawHandle},
    path::Path,
    ptr,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use windows_sys::{
    Wdk::Storage::FileSystem::{
        FILE_DIRECTORY_INFORMATION as Record, FileDirectoryInformation,
        FileFullDirectoryInformation, NtQueryDirectoryFile,
    },
    Win32::{
        Foundation::{RtlNtStatusToDosError, STATUS_NO_MORE_FILES},
        Storage::FileSystem::{
            FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
            FILE_LIST_DIRECTORY,
        },
        System::IO::IO_STATUS_BLOCK,
    },
};

#[derive(Debug)]
#[allow(dead_code)]
pub struct Item {
    pub name: OsString,
    pub directory: bool,
    pub reparse: bool,
    pub size: u64,
    pub created: Option<SystemTime>,
    pub modified: Option<SystemTime>,
    pub attributes: u32,
}

fn filetime(ticks: i64) -> Option<SystemTime> {
    const EPOCH_DIFF: i64 = 116_444_736_000_000_000;
    if ticks <= 0 {
        return None;
    }
    let delta = ticks.checked_sub(EPOCH_DIFF)?;
    if delta >= 0 {
        let d = delta as u64;
        UNIX_EPOCH.checked_add(Duration::new(
            d / 10_000_000,
            ((d % 10_000_000) * 100) as u32,
        ))
    } else {
        let d = delta.unsigned_abs();
        UNIX_EPOCH.checked_sub(Duration::new(
            d / 10_000_000,
            ((d % 10_000_000) * 100) as u32,
        ))
    }
}

fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

// Parse only the bytes the kernel reported. The flexible UTF-16 tail has no terminator.
pub(super) fn parse(data: &[u16]) -> io::Result<(usize, Option<Item>)> {
    parse_record(data, false)
}

// FILE_FULL_DIR_INFORMATION inserts EaSize before the variable-length name.
pub(super) fn parse_record(data: &[u16], full: bool) -> io::Result<(usize, Option<Item>)> {
    let header = offset_of!(Record, FileName) / 2 + if full { 2 } else { 0 };
    if data.len() < header {
        return Err(invalid());
    }
    let field =
        |offset: usize| u32::from(data[offset / 2]) | (u32::from(data[offset / 2 + 1]) << 16);
    let next = field(offset_of!(Record, NextEntryOffset)) as usize;
    let length = field(offset_of!(Record, FileNameLength)) as usize;
    let attrs = field(offset_of!(Record, FileAttributes));
    let field64 = |offset: usize| u64::from(field(offset)) | (u64::from(field(offset + 4)) << 32);
    let size = field64(offset_of!(Record, EndOfFile));
    let created = filetime(field64(offset_of!(Record, CreationTime)) as i64);
    let modified = filetime(field64(offset_of!(Record, LastWriteTime)) as i64);
    if length == 0 || !length.is_multiple_of(2) {
        return Err(invalid());
    }
    let end = header + length / 2;
    let name = data.get(header..end).ok_or_else(invalid)?;
    if next != 0 && (!next.is_multiple_of(8) || next / 2 < end || next / 2 >= data.len()) {
        return Err(invalid());
    }
    let item = if name == [46] || name == [46, 46] {
        None
    } else {
        if name.iter().any(|&c| matches!(c, 0 | 47 | 92 | 58)) {
            return Err(invalid());
        }
        Some(Item {
            name: OsString::from_wide(name),
            directory: attrs & FILE_ATTRIBUTE_DIRECTORY != 0,
            reparse: attrs & FILE_ATTRIBUTE_REPARSE_POINT != 0,
            size,
            created,
            modified,
            attributes: attrs,
        })
    };
    Ok((if next == 0 { data.len() } else { next / 2 }, item))
}

pub struct Directory {
    dir: std::fs::File,
    storage: Vec<u64>,
    rest: usize,
    adaptive: bool,
    full: bool,
    offset: usize,
    end: usize,
    finished: bool,
}

impl Directory {
    pub fn open(root: &Path, first: usize, rest: usize, adaptive: bool) -> io::Result<Self> {
        Self::open_format(root, first, rest, adaptive, false)
    }
    pub(super) fn open_format(
        root: &Path,
        first: usize,
        rest: usize,
        adaptive: bool,
        full: bool,
    ) -> io::Result<Self> {
        if [first, rest]
            .iter()
            .any(|&n| !(4096..=262144).contains(&n) || !n.is_multiple_of(8))
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }

        let dir = OpenOptions::new()
            .access_mode(FILE_LIST_DIRECTORY)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(root)?;
        let mut directory = Self {
            dir,
            storage: vec![0u64; first / 8],
            rest,
            adaptive,
            full,
            offset: 0,
            end: 0,
            finished: false,
        };
        // Probe once while falling back is still safe. Never restart after returning a name.
        directory.refill(true)?;
        Ok(directory)
    }

    fn refill(&mut self, restart: bool) -> io::Result<()> {
        // A sparse batch often precedes EOF. Keep probing with the current
        // buffer until a dense batch justifies growing it. Only NT signals EOF.
        let current = self.storage.len() * 8;
        if !restart && (!self.adaptive || (current < self.rest && self.end * 2 >= current * 3 / 4))
        {
            self.storage.resize(self.rest / 8, 0);
        }
        let length = self.storage.len() * 8;
        let mut status = IO_STATUS_BLOCK::default();
        // SAFETY: OpenOptions creates a synchronous handle without FILE_FLAG_OVERLAPPED.
        // No APC or event is requested. Both outputs live until completion and the
        // initialized allocation is 8-byte aligned with at least length writable bytes.
        let result = unsafe {
            NtQueryDirectoryFile(
                self.dir.as_raw_handle(),
                ptr::null_mut(),
                None,
                ptr::null(),
                &mut status,
                self.storage.as_mut_ptr().cast(),
                length as u32,
                if self.full {
                    FileFullDirectoryInformation
                } else {
                    FileDirectoryInformation
                },
                false,
                ptr::null(),
                restart,
            )
        };
        if result == STATUS_NO_MORE_FILES {
            self.finished = true;
            return Ok(());
        }
        if result != 0 {
            // SAFETY: conversion accepts a scalar NTSTATUS without pointer arguments.
            let code = unsafe { RtlNtStatusToDosError(result) };
            return Err(io::Error::from_raw_os_error(code as i32));
        }
        let used = status.Information;
        if used == 0 || used > length || !used.is_multiple_of(2) {
            return Err(invalid());
        }
        self.offset = 0;
        self.end = used / 2;
        Ok(())
    }

    fn read(&mut self) -> io::Result<Option<Item>> {
        while !self.finished {
            if self.offset == self.end {
                self.refill(false)?;
                continue;
            }
            // SAFETY: the initialized u64 allocation is aligned for u16, every bit
            // pattern is valid and refill checked the returned byte count. No borrow
            // escapes parse or survives a resize of the allocation.
            let words = unsafe {
                std::slice::from_raw_parts(self.storage.as_ptr().cast::<u16>(), self.end)
            };
            let (step, item) = if self.full {
                parse_record(&words[self.offset..], true)?
            } else {
                parse(&words[self.offset..])?
            };
            self.offset += step;
            if item.is_some() {
                return Ok(item);
            }
        }
        Ok(None)
    }
}

impl Iterator for Directory {
    type Item = io::Result<Item>;
    fn next(&mut self) -> Option<Self::Item> {
        let result = self.read();
        if result.is_err() {
            self.finished = true;
        }
        result.transpose()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn sparse_batches_keep_small_storage_and_dense_batches_grow() -> std::io::Result<()> {
        let root = tempfile::tempdir()?;
        for count in [0, 1, 128] {
            for i in 0..count {
                std::fs::write(root.path().join(format!("entry-{i}")), [])?;
            }
            let mut reader = super::Directory::open(root.path(), 4096, 32768, true)?;
            assert_eq!(reader.storage.len() * 8, 4096);
            let total = reader
                .by_ref()
                .try_fold(0, |n, entry| entry.map(|_| n + 1))?;
            assert_eq!(total, count);
            assert_eq!(
                reader.storage.len() * 8,
                if count < 2 { 4096 } else { 32768 }
            );
        }
        Ok(())
    }
}
