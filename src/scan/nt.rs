use std::{
    ffi::OsString,
    fs::OpenOptions,
    io,
    mem::offset_of,
    os::windows::{ffi::OsStringExt, fs::OpenOptionsExt, io::AsRawHandle},
    path::Path,
    ptr,
};
use windows_sys::{
    Wdk::Storage::FileSystem::{
        FILE_DIRECTORY_INFORMATION as Record, FileDirectoryInformation, NtQueryDirectoryFile,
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
pub struct Item {
    pub name: OsString,
    pub directory: bool,
    pub reparse: bool,
    pub size: u64,
}

fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

// Parse only the bytes the kernel reported. The flexible UTF-16 tail has no terminator.
pub(super) fn parse(data: &[u16]) -> io::Result<(usize, Option<Item>)> {
    const HEADER: usize = offset_of!(Record, FileName) / 2;
    if data.len() < HEADER {
        return Err(invalid());
    }
    let field =
        |offset: usize| u32::from(data[offset / 2]) | (u32::from(data[offset / 2 + 1]) << 16);
    let next = field(offset_of!(Record, NextEntryOffset)) as usize;
    let length = field(offset_of!(Record, FileNameLength)) as usize;
    let attrs = field(offset_of!(Record, FileAttributes));
    let size = u64::from(field(offset_of!(Record, EndOfFile)))
        | (u64::from(field(offset_of!(Record, EndOfFile) + 4)) << 32);
    if length == 0 || !length.is_multiple_of(2) {
        return Err(invalid());
    }
    let end = HEADER + length / 2;
    let name = data.get(HEADER..end).ok_or_else(invalid)?;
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
        })
    };
    Ok((if next == 0 { data.len() } else { next / 2 }, item))
}

pub struct Directory {
    dir: std::fs::File,
    storage: Vec<u64>,
    rest: usize,
    offset: usize,
    end: usize,
    finished: bool,
}

impl Directory {
    pub fn open(root: &Path, first: usize, rest: usize) -> io::Result<Self> {
        if [first, rest]
            .iter()
            .any(|&n| !(4096..=65536).contains(&n) || !n.is_multiple_of(8))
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
            offset: 0,
            end: 0,
            finished: false,
        };
        // Probe once while falling back is still safe. Never restart after returning a name.
        directory.refill(true)?;
        Ok(directory)
    }

    fn refill(&mut self, restart: bool) -> io::Result<()> {
        if !restart {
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
                FileDirectoryInformation,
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
            let (step, item) = parse(&words[self.offset..])?;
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
