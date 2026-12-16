use super::*;
use std::{
    ffi::OsString,
    io::Write,
    os::windows::ffi::{OsStrExt, OsStringExt},
    time::{Duration, UNIX_EPOCH},
};

const MAGIC: &[u8; 8] = b"IRAFIDX1";
const MAX_BYTES: u64 = 1 << 30;

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Invalid index snapshot")
}

fn encode_name(out: &mut Vec<u8>, name: &OsStr) -> io::Result<()> {
    if let Some(text) = name.to_str() {
        out.push(0);
        out.extend(packed(text.len())?.to_le_bytes());
        out.extend(text.as_bytes());
    } else {
        out.push(1);
        let wide: Vec<_> = name.encode_wide().collect();
        out.extend(packed(wide.len() * 2)?.to_le_bytes());
        for word in wide {
            out.extend(word.to_le_bytes());
        }
    }
    Ok(())
}

struct Cursor<'a>(&'a [u8]);
impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> io::Result<&'a [u8]> {
        let (head, rest) = self.0.split_at_checked(n).ok_or_else(invalid)?;
        self.0 = rest;
        Ok(head)
    }
    fn word<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        self.take(N)?.try_into().map_err(|_| invalid())
    }
    fn u32(&mut self) -> io::Result<u32> {
        Ok(u32::from_le_bytes(self.word()?))
    }
    fn name(&mut self) -> io::Result<std::borrow::Cow<'a, OsStr>> {
        let encoding = self.take(1)?[0];
        let n = self.u32()? as usize;
        if n > 131072 {
            return Err(invalid());
        }
        let bytes = self.take(n)?;
        match encoding {
            0 => Ok(std::borrow::Cow::Borrowed(OsStr::new(
                std::str::from_utf8(bytes).map_err(|_| invalid())?,
            ))),
            1 if n.is_multiple_of(2) => {
                let words: Vec<_> = bytes
                    .chunks_exact(2)
                    .map(|p| u16::from_le_bytes([p[0], p[1]]))
                    .collect();
                Ok(std::borrow::Cow::Owned(OsString::from_wide(&words)))
            }
            _ => Err(invalid()),
        }
    }
}

impl Index {
    /// Atomically publish a complete snapshot to a dedicated, trusted cache path
    /// outside the indexed tree. Reject unrelated files and partial indexes.
    pub fn save(&self, path: impl AsRef<Path>) -> io::Result<()> {
        use std::io::Read;
        let path = path.as_ref();
        if !self.skipped.is_empty() {
            return Err(io::Error::other("Cannot save an incomplete snapshot"));
        }
        let existing = match fs::File::open(path) {
            Ok(mut file) => {
                let mut header = [0; 8];
                file.read_exact(&mut header)?;
                if &header != MAGIC {
                    return Err(io::ErrorKind::AlreadyExists.into());
                }
                true
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => false,
            Err(e) => return Err(e),
        };
        let mut data = Vec::new();
        data.extend(MAGIC);
        encode_name(&mut data, self.root.as_os_str())?;
        data.extend(packed(self.len())?.to_le_bytes());
        data.extend(packed(self.names.len())?.to_le_bytes());
        for row in &self.rows {
            data.extend(row.parent.to_le_bytes());
            data.push(match row.kind {
                Kind::Directory => 0,
                Kind::File => 1,
                Kind::Symlink => 2,
                Kind::Other => 3,
            });
            data.extend(row.size.to_le_bytes());
            let nanos = match row.modified.duration_since(UNIX_EPOCH) {
                Ok(d) => d.as_nanos() as i128,
                Err(e) => -(e.duration().as_nanos() as i128),
            };
            data.extend(nanos.to_le_bytes());
            encode_name(&mut data, row.name(&self.names))?;
            if data.len() as u64 > MAX_BYTES {
                return Err(invalid());
            }
        }
        for id in &self.by_name {
            data.extend(id.to_le_bytes());
        }
        data.extend(crc32fast::hash(&data).to_le_bytes());
        if data.len() as u64 > MAX_BYTES {
            return Err(invalid());
        }
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut temp = tempfile::NamedTempFile::new_in(parent)?;
        temp.write_all(&data)?;
        temp.as_file().sync_all()?;
        if existing {
            temp.persist(path)
        } else {
            temp.persist_noclobber(path)
        }
        .map_err(|e| e.error)?;
        Ok(())
    }

    /// Load a potentially stale snapshot without traversing the tree. Never use
    /// cached results as authorization to write. The checksum detects accidental damage.
    pub fn load(root: impl AsRef<Path>, path: impl AsRef<Path>) -> io::Result<Self> {
        use std::io::Read;
        let file = fs::File::open(path)?;
        let len = file.metadata()?.len();
        if !(20..=MAX_BYTES).contains(&len) {
            return Err(invalid());
        }
        let mut bytes = vec![0; len as usize];
        file.take(len).read_exact(&mut bytes)?;
        let (payload, checksum) = bytes.split_at(bytes.len() - 4);
        if crc32fast::hash(payload).to_le_bytes() != checksum {
            return Err(invalid());
        }
        let root = std::path::absolute(root)?;
        let mut cur = Cursor(payload);
        if cur.take(8)? != MAGIC || &*cur.name()? != root.as_os_str() {
            return Err(invalid());
        }
        let count = cur.u32()? as usize;
        let size = cur.u32()? as usize;
        if count > cur.0.len() / 39 || size > cur.0.len().saturating_mul(2) {
            return Err(invalid());
        }
        let mut rows: Vec<Row> = Vec::with_capacity(count);
        let mut names = Vec::with_capacity(size);
        for id in 0..count {
            let parent = cur.u32()?;
            if parent != ROOT
                && (parent as usize >= id || rows[parent as usize].kind != Kind::Directory)
            {
                return Err(invalid());
            }
            let kind = match cur.take(1)?[0] {
                0 => Kind::Directory,
                1 => Kind::File,
                2 => Kind::Symlink,
                3 => Kind::Other,
                _ => return Err(invalid()),
            };
            let size = u64::from_le_bytes(cur.word()?);
            let ns = i128::from_le_bytes(cur.word()?);
            let value = ns.unsigned_abs();
            let duration = Duration::new(
                u64::try_from(value / 1_000_000_000).map_err(|_| invalid())?,
                (value % 1_000_000_000) as u32,
            );
            let modified = if ns < 0 {
                UNIX_EPOCH.checked_sub(duration)
            } else {
                UNIX_EPOCH.checked_add(duration)
            }
            .ok_or_else(invalid)?;
            let name = cur.name()?;
            let raw = name.as_encoded_bytes();
            if raw.is_empty()
                || raw == b"."
                || raw == b".."
                || raw.iter().any(|b| matches!(*b, 0 | 47 | 58 | 92))
            {
                return Err(invalid());
            }
            let (start, end) = push_name(&mut names, &name)?;
            rows.push(Row {
                parent,
                kind,
                size,
                modified,
                start,
                end,
            });
        }
        if size != names.len() {
            return Err(invalid());
        }
        let mut by_name = Vec::with_capacity(count);
        let mut previous = None;
        for _ in 0..count {
            let id = cur.u32()?;
            let key = (rows.get(id as usize).ok_or_else(invalid)?.name(&names), id);
            if previous.is_some_and(|p| p >= key) {
                return Err(invalid());
            }
            previous = Some(key);
            by_name.push(id);
        }
        if !cur.0.is_empty() {
            return Err(invalid());
        }
        Ok(Self {
            root,
            rows,
            names,
            by_name,
            skipped: Vec::new(),
        })
    }
}
