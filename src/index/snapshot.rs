use super::*;
use std::{
    ffi::OsString,
    io::{Read, Write},
    os::windows::ffi::{OsStrExt, OsStringExt},
    time::{Duration, UNIX_EPOCH},
};

const MAGIC: &[u8; 8] = b"IRAFIDX1";
const MAX_BYTES: u64 = 1 << 30;
const BLOCK: usize = 64 * 1024;

struct Output<'a> {
    file: &'a mut fs::File,
    hash: crc32fast::Hasher,
    written: u64,
}

impl Output<'_> {
    fn drain(&mut self, bytes: &mut Vec<u8>) -> io::Result<()> {
        self.written += bytes.len() as u64;
        if self.written + 4 > MAX_BYTES {
            return Err(invalid());
        }
        self.hash.update(bytes);
        self.file.write_all(bytes)?;
        bytes.clear();
        Ok(())
    }

    fn finish(mut self, bytes: &mut Vec<u8>) -> io::Result<()> {
        self.drain(bytes)?;
        self.file.write_all(&self.hash.finalize().to_le_bytes())?;
        self.file.sync_all()
    }
}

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

struct Cursor<R> {
    file: R,
    buffer: Vec<u8>,
    position: usize,
    end: usize,
    remaining: usize,
    hash: crc32fast::Hasher,
}
impl<R: Read> Cursor<R> {
    #[cold]
    fn refill(&mut self, n: usize) -> io::Result<()> {
        if n > self.remaining {
            return Err(invalid());
        }
        // A field may straddle blocks. Keep only its unread prefix and
        // include each newly read byte exactly once in the running checksum.
        self.buffer.copy_within(self.position..self.end, 0);
        let kept = self.end - self.position;
        if n > self.buffer.len() {
            self.buffer.resize(n, 0);
        }
        self.position = 0;
        self.end = self.remaining.min(self.buffer.len());
        let fresh = &mut self.buffer[kept..self.end];
        self.file.read_exact(fresh)?;
        self.hash.update(fresh);
        Ok(())
    }

    #[inline]
    fn take(&mut self, n: usize) -> io::Result<&[u8]> {
        if self.end - self.position < n {
            self.refill(n)?;
        }
        let start = self.position;
        self.position += n;
        self.remaining -= n;
        Ok(&self.buffer[start..self.position])
    }
    fn word<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        self.take(N)?.try_into().map_err(|_| invalid())
    }
    fn u32(&mut self) -> io::Result<u32> {
        Ok(u32::from_le_bytes(self.word()?))
    }
    fn name(&mut self) -> io::Result<std::borrow::Cow<'_, OsStr>> {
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
        self.save_until(path.as_ref(), || false)
    }

    pub(crate) fn save_until(
        &self,
        path: &Path,
        mut cancelled: impl FnMut() -> bool,
    ) -> io::Result<()> {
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
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut temp = tempfile::NamedTempFile::new_in(parent)?;
        let mut output = Output {
            file: temp.as_file_mut(),
            hash: crc32fast::Hasher::new(),
            written: 0,
        };
        // Keep one spare NTFS component so a row crossing the block limit
        // does not double the allocation. CRC covers exactly the original format.
        let estimate = self
            .names
            .len()
            .saturating_add(self.rows.len().saturating_mul(38));
        let mut data = Vec::with_capacity(estimate.min(BLOCK) + 1024);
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
            if data.len() >= BLOCK {
                if cancelled() {
                    return Err(io::ErrorKind::Interrupted.into());
                }
                output.drain(&mut data)?;
            }
        }
        for id in &self.by_name {
            data.extend(id.to_le_bytes());
            if data.len() >= BLOCK {
                if cancelled() {
                    return Err(io::ErrorKind::Interrupted.into());
                }
                output.drain(&mut data)?;
            }
        }
        output.finish(&mut data)?;
        if cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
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
        Self::load_until(root.as_ref(), path.as_ref(), || false)
    }

    pub(crate) fn load_until(
        root: &Path,
        path: &Path,
        cancelled: impl FnMut() -> bool,
    ) -> io::Result<Self> {
        let file = fs::File::open(path)?;
        let len = file.metadata()?.len();
        Self::decode(root, file, len, cancelled)
    }

    /// Validate and load an entire saved snapshot, including its root and checksum.
    pub fn from_snapshot(root: &Path, bytes: &[u8]) -> io::Result<Self> {
        Self::decode(root, bytes, bytes.len() as u64, || false)
    }

    fn decode(
        root: &Path,
        file: impl Read,
        len: u64,
        mut cancelled: impl FnMut() -> bool,
    ) -> io::Result<Self> {
        if !(20..=MAX_BYTES).contains(&len) {
            return Err(invalid());
        }
        let root = std::path::absolute(root)?;
        let remaining = len as usize - 4;
        let mut cur = Cursor {
            file,
            buffer: vec![0; remaining.min(BLOCK)],
            position: 0,
            end: 0,
            remaining,
            hash: crc32fast::Hasher::new(),
        };
        if cur.take(8)? != MAGIC || &*cur.name()? != root.as_os_str() {
            return Err(invalid());
        }
        let count = cur.u32()? as usize;
        let size = cur.u32()? as usize;
        if count > cur.remaining / 39 || size > (cur.remaining - count * 38).saturating_mul(2) {
            return Err(invalid());
        }
        let mut rows: Vec<Row> = Vec::new();
        let mut names = Vec::new();
        rows.try_reserve_exact(count).map_err(io::Error::other)?;
        names.try_reserve_exact(size).map_err(io::Error::other)?;
        for id in 0..count {
            if id % 1024 == 0 && cancelled() {
                return Err(io::ErrorKind::Interrupted.into());
            }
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
        let mut by_name = Vec::new();
        by_name.try_reserve_exact(count).map_err(io::Error::other)?;
        let mut previous = None;
        for i in 0..count {
            if i % 1024 == 0 && cancelled() {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let id = cur.u32()?;
            let key = (rows.get(id as usize).ok_or_else(invalid)?.name(&names), id);
            if previous.is_some_and(|p| p >= key) {
                return Err(invalid());
            }
            previous = Some(key);
            by_name.push(id);
        }
        if cur.remaining != 0 {
            return Err(invalid());
        }
        let mut checksum = [0; 4];
        cur.file.read_exact(&mut checksum)?;
        if cur.hash.finalize().to_le_bytes() != checksum {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_streams_across_blocks_and_cancellation_preserves_cache() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("cache");
        let mut index = Index::build(root.path())?;
        index.save(&path)?;
        let original = fs::read(&path)?;
        for id in 0..5000u32 {
            let mut name = OsString::from(format!("record-{id:06}"));
            if id % 3 == 0 {
                name.push(OsString::from_wide(&[0xd800]));
            }
            let (start, end) = push_name(&mut index.names, &name)?;
            index.rows.push(Row {
                parent: ROOT,
                start,
                end,
                kind: Kind::File,
                modified: UNIX_EPOCH,
                size: id.into(),
            });
            index.by_name.push(id);
        }
        let mut ticks = 0;
        let error = index
            .save_until(&path, || {
                ticks += 1;
                ticks == 2
            })
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Interrupted);
        assert_eq!(fs::read(&path)?, original);
        assert_eq!(fs::read_dir(dir.path())?.count(), 1);
        index.save(&path)?;
        let loaded = Index::load(root.path(), &path)?;
        assert_eq!(index.rows, loaded.rows);
        assert_eq!(index.names, loaded.names);
        assert_eq!(index.by_name, loaded.by_name);
        let mut ticks = 0;
        let error = Index::load_until(root.path(), &path, || {
            ticks += 1;
            ticks == 3
        })
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Interrupted);
        let mut data = fs::read(&path)?;
        let end = data.len() - 4;
        assert_eq!(crc32fast::hash(&data[..end]).to_le_bytes(), data[end..]);
        data[end] ^= 1;
        fs::write(&path, &data)?;
        assert!(Index::load(root.path(), &path).is_err());
        fs::write(&path, &data[..BLOCK + 1])?;
        assert!(Index::load(root.path(), &path).is_err());
        Ok(())
    }
}
