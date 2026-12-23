mod records {
    impl Directory {
        pub(super) fn block(
            &mut self,
            mut spare: Vec<u64>,
        ) -> io::Result<Option<(Vec<u64>, usize)>> {
            if self.offset == self.end && !self.finished {
                self.refill(false)?;
            }
            if self.finished {
                return Ok(None);
            }
            let used = self.end;
            spare.resize(self.storage.len(), 0);
            std::mem::swap(&mut self.storage, &mut spare);
            self.offset = self.end;
            Ok(Some((spare, used)))
        }
    }
    include!("../../src/scan/nt.rs");
}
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

type Batch = (Vec<u64>, usize);
fn convert((buffer, used): Batch) -> io::Result<(Vec<u64>, Vec<records::Item>)> {
    // SAFETY: block transfers initialized aligned words with a checked u16 count.
    let words = unsafe { std::slice::from_raw_parts(buffer.as_ptr().cast::<u16>(), used) };
    let mut items = Vec::new();
    let mut at = 0;
    while at < used {
        let (step, item) = records::parse(&words[at..])?;
        at += step;
        if let Some(item) = item {
            items.push(item)
        }
    }
    Ok((buffer, items))
}

pub fn experimental(
    root: &Path,
    workers: usize,
    mut visit: impl FnMut((OsString, Kind, Option<u64>)) -> bool,
) -> io::Result<()> {
    use std::sync::mpsc::sync_channel;
    let mut dir = records::Directory::open_format(root, 4096, 65536, false, workers == 0)?;
    let mut emit = |item: records::Item| -> io::Result<bool> {
        if item.reparse {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let kind = if item.directory {
            Kind::Directory
        } else {
            Kind::File
        };
        Ok(visit((
            item.name,
            kind,
            (!item.directory).then_some(item.size),
        )))
    };
    if workers == 0 {
        for item in dir {
            if !emit(item?)? {
                break;
            }
        }
        return Ok(());
    }
    std::thread::scope(|scope| {
        let mut queues = Vec::new();
        for _ in 0..workers {
            let (send, recv) = sync_channel(1);
            let (done, read) = sync_channel(1);
            scope.spawn(move || {
                while let Ok(block) = recv.recv() {
                    if done.send(convert(block)).is_err() {
                        break;
                    }
                }
            });
            queues.push((send, read));
        }
        let mut spare = Vec::new();
        let mut sent = 0;
        let mut received = 0;
        let mut eof = false;
        while !eof || received < sent {
            while !eof && sent - received < workers + 1 {
                if let Some(batch) = dir.block(std::mem::take(&mut spare))? {
                    queues[sent % workers]
                        .0
                        .send(batch)
                        .map_err(|_| io::ErrorKind::BrokenPipe)?;
                    sent += 1;
                } else {
                    eof = true
                }
            }
            if received < sent {
                let (buffer, items) = queues[received % workers]
                    .1
                    .recv()
                    .map_err(|_| io::ErrorKind::BrokenPipe)??;
                spare = buffer;
                received += 1;
                for item in items {
                    if !emit(item)? {
                        return Ok(());
                    }
                }
            }
        }
        Ok(())
    })
}
