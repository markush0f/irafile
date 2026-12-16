use irafiles::Kind;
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
        Foundation::STATUS_NO_MORE_FILES,
        Storage::FileSystem::{
            FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
            FILE_LIST_DIRECTORY,
        },
        System::IO::IO_STATUS_BLOCK,
    },
};

pub type Item = (OsString, Kind, Option<u64>);

fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

// Parse only the bytes the kernel reported. The flexible UTF-16 tail has no terminator.
fn parse(mut data: &[u16], visit: &mut impl FnMut(Item) -> bool) -> io::Result<bool> {
    const HEADER: usize = offset_of!(Record, FileName) / 2;
    loop {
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
        if length == 0 || !length.is_multiple_of(2) || attrs & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(invalid());
        }
        let end = HEADER + length / 2;
        let name = data.get(HEADER..end).ok_or_else(invalid)?;
        if next != 0 && (!next.is_multiple_of(8) || next / 2 < end || next / 2 >= data.len()) {
            return Err(invalid());
        }
        if name != [46] && name != [46, 46] {
            let directory = attrs & FILE_ATTRIBUTE_DIRECTORY != 0;
            if !visit((
                OsString::from_wide(name),
                if directory {
                    Kind::Directory
                } else {
                    Kind::File
                },
                (!directory).then_some(size),
            )) {
                return Ok(false);
            }
        }
        if next == 0 {
            return Ok(true);
        }
        data = &data[next / 2..];
    }
}

/// Enumerate a controlled local fixture. No fallback for partial records or reparse points.
pub fn walk(
    root: &Path,
    first: usize,
    rest: usize,
    mut visit: impl FnMut(Item) -> bool,
) -> io::Result<()> {
    if [first, rest]
        .iter()
        .any(|&n| !(4096..=65536).contains(&n) || !n.is_multiple_of(8))
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut storage = vec![0u64; first / 8];
    let dir = OpenOptions::new()
        .access_mode(FILE_LIST_DIRECTORY)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(root)?;
    let mut restart = true;
    loop {
        let length = if restart { first } else { rest };
        // Grow only after the caller has consumed the first batch.
        storage.resize(length / 8, 0);
        let mut status = IO_STATUS_BLOCK::default();
        // SAFETY: OpenOptions creates a synchronous handle without FILE_FLAG_OVERLAPPED.
        // No APC or event is requested. Both outputs live until completion and the
        // initialized allocation is 8-byte aligned with at least length writable bytes.
        let result = unsafe {
            NtQueryDirectoryFile(
                dir.as_raw_handle(),
                ptr::null_mut(),
                None,
                ptr::null(),
                &mut status,
                storage.as_mut_ptr().cast(),
                length as u32,
                FileDirectoryInformation,
                false,
                ptr::null(),
                restart,
            )
        };
        if result == STATUS_NO_MORE_FILES {
            return Ok(());
        }
        if result != 0 {
            return Err(io::Error::other(format!(
                "NtQueryDirectoryFile status {result:#x}"
            )));
        }
        let used = status.Information;
        if used == 0 || used > length || !used.is_multiple_of(2) {
            return Err(invalid());
        }
        // SAFETY: all u16 bit patterns are valid, the buffer is initialized and aligned,
        // and the checked slice is consumed before the next write.
        let words = unsafe { std::slice::from_raw_parts(storage.as_ptr().cast::<u16>(), used / 2) };
        if !parse(words, &mut visit)? {
            return Ok(());
        }
        restart = false;
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn refuses_reparse_records_and_skips_dot_entries() {
        use super::*;
        let mut words = [0; offset_of!(Record, FileName) / 2 + 2];
        let start = offset_of!(Record, FileName) / 2;
        words[offset_of!(Record, FileNameLength) / 2] = 4;
        words[start..].copy_from_slice(&[46, 46]);
        assert!(parse(&words, &mut |_| panic!("Unexpected parent entry")).unwrap());
        words[start] = 97;
        words[offset_of!(Record, FileAttributes) / 2] = FILE_ATTRIBUTE_REPARSE_POINT as u16;
        assert_eq!(
            parse(&words, &mut |_| panic!("Unexpected link"))
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[test]
    fn rejects_partial_misaligned_and_overlapping_records() {
        use super::*;
        const START: usize = offset_of!(Record, FileName) / 2;
        const LEN: usize = offset_of!(Record, FileNameLength) / 2;
        for (next, len) in [(0, 0), (0, 1), (0, 4), (8, 2), (65, 2), (128, 2)] {
            let mut words = [0; START + 1];
            words[0] = next;
            words[LEN] = len;
            assert_eq!(
                parse(&words, &mut |_| panic!("Unexpected entry"))
                    .unwrap_err()
                    .kind(),
                io::ErrorKind::InvalidData
            );
        }
        assert!(parse(&[0; 2], &mut |_| true).is_err());
    }

    #[test]
    fn reads_full_size_and_preserves_unpaired_surrogates() {
        use super::*;
        const START: usize = offset_of!(Record, FileName) / 2;
        const LEN: usize = offset_of!(Record, FileNameLength) / 2;
        use std::os::windows::ffi::OsStrExt;
        let mut words = [0; START + 1];
        words[LEN] = 2;
        words[START] = 0xd800;
        words[offset_of!(Record, EndOfFile) / 2 + 2] = 1;
        let mut items = Vec::new();
        assert!(
            parse(&words, &mut |item| {
                items.push(item);
                true
            })
            .unwrap()
        );
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].0.encode_wide().collect::<Vec<_>>(), [0xd800]);
        assert_eq!(items[0].2, Some(1u64 << 32));
    }
}
