//! Optional, read-only NTFS volume primitives. Records identify candidate changes,
//! never authorized paths. Reconcile with a directory scan before publishing.
use std::{
    ffi::OsString,
    fs::File,
    io,
    os::windows::{ffi::OsStringExt, io::AsRawHandle},
    ptr,
};
use windows_sys::Win32::{
    Foundation::ERROR_HANDLE_EOF,
    System::{
        IO::DeviceIoControl,
        Ioctl::{
            FSCTL_ENUM_USN_DATA, FSCTL_QUERY_USN_JOURNAL, FSCTL_READ_FILE_USN_DATA,
            FSCTL_READ_USN_JOURNAL,
        },
    },
};

/// A cursor tied to a journal incarnation. Persist only alongside its volume identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cursor {
    pub journal: u64,
    pub next: i64,
}

/// A single USN V2 record. Names may be incomplete for hard links.
#[derive(Debug)]
pub struct Record {
    pub file: u64,
    pub parent: u64,
    pub usn: i64,
    pub reason: u32,
    pub attributes: u32,
    pub name: OsString,
}

/// Bounded enumeration result. Use next for the following request.
pub struct Page<T> {
    pub next: T,
    pub records: Vec<Record>,
}

/// A read-only local volume. Access may require elevation.
pub struct Volume(File, u32);

/// File identity and last journal sequence within a single NTFS volume.
/// Hard links share this identity. It cannot prove a path still exists.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FileStamp {
    pub reference: u64,
    pub usn: i64,
}

/// Read a single NTFS stamp without opening the volume. The file is opened
/// synchronously and the final reparse point is never followed.
pub fn file_stamp(path: &std::path::Path) -> io::Result<FileStamp> {
    stamp_handle(path).map(|(stamp, _)| stamp)
}

pub(crate) fn stamp_handle(path: &std::path::Path) -> io::Result<(FileStamp, File)> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
    };
    let file = File::options()
        .access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let mut data = [0u8; 4096];
    let mut returned = 0;
    // SAFETY: The synchronous handle and writable output live through the call.
    // Null input requests the default V2 format. Only the fixed prefix is used.
    if unsafe {
        DeviceIoControl(
            file.as_raw_handle(),
            FSCTL_READ_FILE_USN_DATA,
            ptr::null(),
            0,
            data.as_mut_ptr().cast(),
            data.len() as u32,
            &mut returned,
            ptr::null_mut(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let data = data.get(..returned as usize).ok_or_else(invalid)?;
    let length = u32::from_le_bytes(field(data, 0)?) as usize;
    if !(60..=data.len()).contains(&length) {
        return Err(invalid());
    }
    if u16::from_le_bytes(field(data, 4)?) != 2 {
        return Err(io::ErrorKind::Unsupported.into());
    }
    Ok((
        FileStamp {
            reference: u64::from_le_bytes(field(data, 8)?),
            usn: i64::from_le_bytes(field(data, 24)?),
        },
        file,
    ))
}

fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}
fn field<const N: usize>(data: &[u8], pos: usize) -> io::Result<[u8; N]> {
    data.get(pos..pos + N)
        .ok_or_else(invalid)?
        .try_into()
        .map_err(|_| invalid())
}

fn parse(data: &[u8]) -> io::Result<Page<u64>> {
    parse_page(data, false)
}

fn parse_page(data: &[u8], redacted: bool) -> io::Result<Page<u64>> {
    let next = u64::from_le_bytes(field(data, 0)?);
    let mut rest = &data[8..];
    let mut records = Vec::new();
    while !rest.is_empty() {
        let n = u32::from_le_bytes(field(rest, 0)?) as usize;
        if n < 60 || !n.is_multiple_of(8) || n > rest.len() {
            return Err(invalid());
        }
        let (row, tail) = rest.split_at(n);
        if u16::from_le_bytes(field(row, 4)?) != 2 {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let len = u16::from_le_bytes(field(row, 56)?) as usize;
        let offset = u16::from_le_bytes(field(row, 58)?) as usize;
        if (offset < 60 && !(redacted && len == 0 && offset == 0))
            || !offset.is_multiple_of(2)
            || (len == 0 && !redacted)
            || !len.is_multiple_of(2)
        {
            return Err(invalid());
        }
        let units: Vec<_> = row
            .get(offset..offset + len)
            .ok_or_else(invalid)?
            .chunks_exact(2)
            .map(|p| u16::from_le_bytes([p[0], p[1]]))
            .collect();
        records.push(Record {
            file: u64::from_le_bytes(field(row, 8)?),
            parent: u64::from_le_bytes(field(row, 16)?),
            usn: i64::from_le_bytes(field(row, 24)?),
            reason: u32::from_le_bytes(field(row, 40)?),
            attributes: u32::from_le_bytes(field(row, 52)?),
            name: OsString::from_wide(&units),
        });
        rest = tail;
    }
    Ok(Page { next, records })
}

fn check(cursor: Cursor, current: Cursor, first: i64) -> io::Result<()> {
    if cursor.journal != current.journal || cursor.next < first || cursor.next > current.next {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Journal gap; rebuild the index",
        ));
    }
    Ok(())
}

impl Volume {
    /// Open a drive letter without creating or changing its journal.
    pub fn open(drive: char) -> io::Result<Self> {
        if !drive.is_ascii_alphabetic() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        File::open(format!(r"\\.\{drive}:")).map(|f| Self(f, FSCTL_READ_USN_JOURNAL))
    }
    /// Open with zero desired access for the unprivileged journal API.
    /// Returned names can be redacted. Only references are used for invalidation.
    pub fn journal(drive: char) -> io::Result<Self> {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::System::Ioctl::FSCTL_READ_UNPRIVILEGED_USN_JOURNAL;
        if !drive.is_ascii_alphabetic() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS;
        let file = File::options()
            .access_mode(0)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(format!(r"{drive}:\"))?;
        Ok(Self(file, FSCTL_READ_UNPRIVILEGED_USN_JOURNAL))
    }

    fn request(&self, code: u32, input: &[u8], capacity: usize) -> io::Result<Vec<u8>> {
        let mut out = vec![0u8; capacity];
        let mut returned = 0;
        let p = if input.is_empty() {
            ptr::null()
        } else {
            input.as_ptr().cast()
        };
        // SAFETY: All buffers are bounded, initialized and live for this synchronous
        // request. The handle is borrowed and the control codes only read metadata.
        if unsafe {
            DeviceIoControl(
                self.0.as_raw_handle(),
                code,
                p,
                input.len() as u32,
                out.as_mut_ptr().cast(),
                capacity as u32,
                &mut returned,
                ptr::null_mut(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        out.truncate(returned as usize);
        Ok(out)
    }
    fn bounds(&self) -> io::Result<(Cursor, i64)> {
        let data = self.request(FSCTL_QUERY_USN_JOURNAL, &[], 128)?;
        Ok((
            Cursor {
                journal: u64::from_le_bytes(field(&data, 0)?),
                next: i64::from_le_bytes(field(&data, 16)?),
            },
            i64::from_le_bytes(field(&data, 8)?).max(i64::from_le_bytes(field(&data, 24)?)),
        ))
    }
    /// Capture before the initial scan to avoid losing concurrent changes.
    pub fn checkpoint(&self) -> io::Result<Cursor> {
        Ok(self.bounds()?.0)
    }
    /// Read one page without waiting for new records. On any failure rescan.
    pub fn changes(&self, cursor: Cursor) -> io::Result<Page<Cursor>> {
        let (current, first) = self.bounds()?;
        check(cursor, current, first)?;
        let mut input = [0u8; 40];
        input[..8].copy_from_slice(&cursor.next.to_le_bytes());
        input[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        input[32..].copy_from_slice(&cursor.journal.to_le_bytes());
        let page = parse_page(
            &self.request(self.1, &input, 65536)?,
            self.1 != FSCTL_READ_USN_JOURNAL,
        )?;
        let next = i64::try_from(page.next).map_err(|_| invalid())?;
        if next < cursor.next || (next == cursor.next && !page.records.is_empty()) {
            return Err(invalid());
        }
        Ok(Page {
            next: Cursor { next, ..cursor },
            records: page.records,
        })
    }
    /// Enumerate one MFT page starting at zero or a previous next reference.
    /// None means EOF. This does not resolve paths or validate per-file access.
    pub fn enumerate(&self, start: u64) -> io::Result<Option<Page<u64>>> {
        let mut input = [0u8; 24];
        input[..8].copy_from_slice(&start.to_le_bytes());
        input[16..].copy_from_slice(&i64::MAX.to_le_bytes());
        match self.request(FSCTL_ENUM_USN_DATA, &input, 65536) {
            Err(e) if e.raw_os_error() == Some(ERROR_HANDLE_EOF as i32) => Ok(None),
            data => {
                let page = parse(&data?)?;
                if page.next <= start {
                    return Err(invalid());
                }
                Ok(Some(page))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_gaps_and_malformed_pages() {
        let cursor = Cursor {
            journal: 1,
            next: 5,
        };
        assert!(check(cursor, cursor, 6).is_err());
        assert!(
            check(
                cursor,
                Cursor {
                    journal: 2,
                    ..cursor
                },
                0
            )
            .is_err()
        );
        assert!(Volume::open('/').is_err());
        let mut buf = [0u8; 72];
        buf[8] = 64;
        buf[12] = 2;
        buf[64] = 2;
        buf[66] = 60;
        buf[68] = b'x';
        assert_eq!(parse(&buf).unwrap().records[0].name, "x");
        for n in (0..72).filter(|n| *n != 8) {
            assert!(parse(&buf[..n]).is_err());
        }
        let mut hidden = buf;
        hidden[64..].fill(0);
        assert!(parse(&hidden).is_err());
        assert!(
            parse_page(&hidden, true).unwrap().records[0]
                .name
                .is_empty()
        );
        buf[66] = 64;
        assert!(parse(&buf).is_err());
        buf[12] = 3;
        assert!(parse(&buf).is_err());
    }
}
