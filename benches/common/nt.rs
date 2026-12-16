#[path = "../../src/scan/nt.rs"]
mod records;
use irafiles::Kind;
use std::{ffi::OsString, io, path::Path};

pub fn walk(
    root: &Path,
    first: usize,
    rest: usize,
    mut visit: impl FnMut((OsString, Kind, Option<u64>)) -> bool,
) -> io::Result<()> {
    for item in records::Directory::open(root, first, rest, false)? {
        let item = item?;
        if item.reparse {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let kind = if item.directory {
            Kind::Directory
        } else {
            Kind::File
        };
        if !visit((item.name, kind, (!item.directory).then_some(item.size))) {
            break;
        }
    }
    Ok(())
}
