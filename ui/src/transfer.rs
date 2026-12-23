//! Optional verified stream copies. Ordinary transfers use the Windows shell.
use super::session::{cache_path, encode, paths as decode};
use super::{Explorer, Kind, Outcome, browser};
use irafiles::operations::{CopyPhase, Identity, Resume, copy_resumable};
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicU8, AtomicU64, Ordering::Relaxed},
};
use std::time::{Duration, Instant};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

fn journal_dir() -> io::Result<PathBuf> {
    let dir = cache_path()?.with_file_name("transfers");
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

// The journal records intent only. A crash leaves the complete manifest on disk.
// Recovery must be requested from the same two panes and never overwrites a file.
fn journal(dir: &Path, root: &Path, paths: &[PathBuf], target: &Path) -> io::Result<PathBuf> {
    let mut file = tempfile::Builder::new()
        .prefix("irafiles-")
        .tempfile_in(dir)?;
    let value = json!({"version":2,"root":encode(root), "target":encode(target), "paths":paths.iter().map(|p|encode(p)).collect::<Vec<_>>()});
    serde_json::to_writer(&mut file, &value)?;
    file.as_file().sync_all()?;
    let path = file.path().with_extension("pending");
    file.persist_noclobber(&path)?;
    Ok(path)
}

pub fn retry(root: &Path, target: &Path) -> io::Result<(Vec<PathBuf>, Option<PathBuf>)> {
    pending(&journal_dir()?, root, target)
}

fn pending(dir: &Path, root: &Path, target: &Path) -> io::Result<(Vec<PathBuf>, Option<PathBuf>)> {
    let mut missing = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if !entry
            .file_name()
            .as_encoded_bytes()
            .starts_with(b"irafiles-")
            || path.extension().is_none_or(|e| e != "pending")
            || !entry.file_type()?.is_file()
        {
            continue;
        }
        let data: Value = serde_json::from_slice(&fs::read(&path)?)?;
        if data["target"] != json!(encode(target)) {
            continue;
        }
        let recursive = !data["root"].is_null();
        if recursive && data["root"] != json!(encode(root)) {
            continue;
        }
        let items = decode(&data["paths"]);
        if items.is_empty()
            || items.len() != data["paths"].as_array().map_or(0, Vec::len)
            || items
                .iter()
                .any(|p| !p.starts_with(root) || (!recursive && p.parent() != Some(root)))
        {
            continue;
        }
        for item in items {
            let name = item.file_name().ok_or(io::ErrorKind::InvalidData)?;
            irafiles::operations::validate_name(name)?;
            let dest = irafiles::insights::sync_destination(root, target, &item)?;
            match dest.symlink_metadata() {
                Ok(_) => {}
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    missing.push(item);
                }
                Err(e) => return Err(e),
            }
        }
        if !missing.is_empty() {
            // The interrupted file must run before any new checkpoint replaces it.
            let sidecar = path.with_extension("resume");
            if sidecar.try_exists()? {
                let state: Value = serde_json::from_slice(&fs::read(sidecar)?)?;
                if let Some(i) = missing
                    .iter()
                    .position(|p| state["source"] == json!(encode(p)))
                {
                    missing.swap(0, i);
                }
            }
            return Ok((missing, Some(path)));
        }
        // Every name is already occupied. Never replay this batch on later deletions.
        finish(&path)?;
    }
    Ok((vec![], None))
}

fn finish(record: &Path) -> io::Result<()> {
    let sidecar = record.with_extension("resume");
    if sidecar.try_exists()? {
        fs::remove_file(sidecar)?;
    }
    fs::remove_file(record)
}

fn checkpoint(record: &Path, source: &Path, resume: &Resume) -> io::Result<()> {
    let mut file = tempfile::NamedTempFile::new_in(record.parent().unwrap())?;
    let value = json!({"source": encode(source), "temp": [encode(&resume.path)],
        "input": resume.source.to_bytes(), "partial": resume.partial.to_bytes()});
    serde_json::to_writer(&mut file, &value)?;
    file.as_file().sync_all()?;
    file.persist(record.with_extension("resume"))?;
    Ok(())
}

fn restore(record: &Path, source: &Path) -> io::Result<Option<Resume>> {
    let path = record.with_extension("resume");
    if !path.try_exists()? {
        return Ok(None);
    }
    let data: Value = serde_json::from_slice(&fs::read(path)?)?;
    if data["source"] != json!(encode(source)) {
        return Ok(None);
    }
    let path = decode(&data["temp"])
        .pop()
        .ok_or(io::ErrorKind::InvalidData)?;
    if !path.try_exists()? {
        return Ok(None);
    }
    Ok(Some(Resume {
        path,
        source: Identity::from_bytes(serde_json::from_value(data["input"].clone())?),
        partial: Identity::from_bytes(serde_json::from_value(data["partial"].clone())?),
    }))
}

const RUN: u8 = 0;
const PAUSE: u8 = 1;
const CANCEL: u8 = 2;

#[derive(Default)]
pub struct Progress {
    state: AtomicU8,
    done: AtomicU64,
    total: AtomicU64,
    index: AtomicU64,
    phase: AtomicU8,
    parallel: std::sync::atomic::AtomicBool,
}

impl Progress {
    pub fn paused(&self) -> bool {
        self.state.load(Relaxed) == PAUSE
    }
    pub fn control(&self, cancel: bool) {
        let _ = self
            .state
            .fetch_update(Relaxed, Relaxed, |state| match state {
                CANCEL => None,
                _ if cancel => Some(CANCEL),
                PAUSE => Some(RUN),
                _ => Some(PAUSE),
            });
    }
    fn checkpoint(&self, phase: CopyPhase, done: u64, total: u64) -> bool {
        self.phase.store(phase as u8, Relaxed);
        self.total.store(total, Relaxed);
        self.done.store(done, Relaxed);
        while self.paused() {
            std::thread::sleep(Duration::from_millis(80));
        }
        self.state.load(Relaxed) == CANCEL
    }
}

pub struct Transfer {
    pub progress: Arc<Progress>,
    count: usize,
    queued: Option<(Vec<PathBuf>, PathBuf, PathBuf)>,
    journal: Option<PathBuf>,
    last: (Instant, u64),
    speed: u64,
}
impl Transfer {
    pub fn sample(&mut self) {
        let now = Instant::now();
        let done = self.progress.done.load(Relaxed);
        self.speed = (done.saturating_sub(self.last.1) as f64
            / now.duration_since(self.last.0).as_secs_f64()) as u64;
        self.last = (now, done);
    }
    pub fn fraction(&self) -> f32 {
        let total = self.progress.total.load(Relaxed);
        if total == 0 {
            return 0.;
        }
        (self.progress.done.load(Relaxed) as f32 / total as f32).min(1.)
    }
    pub fn label(&self) -> String {
        let p = &self.progress;
        let done = p.done.load(Relaxed);
        let total = p.total.load(Relaxed);
        if self.queued.is_some() {
            return format!("Queued: {} files", self.count);
        }
        if p.parallel.load(Relaxed) {
            return format!("Verified {done}/{} files", self.count);
        }
        let phase = if p.phase.load(Relaxed) == CopyPhase::Resume as u8 {
            "Checking saved prefix"
        } else if p.phase.load(Relaxed) == CopyPhase::Verify as u8 {
            "Verifying"
        } else {
            "Copying"
        };
        let progress = format!("{phase} {:.0}%", 100. * self.fraction());
        format!(
            "File {}/{}   {progress}   {}/{}   {}/s",
            p.index.load(Relaxed) + 1,
            self.count,
            browser::bytes(Some(done)),
            browser::bytes(Some(total)),
            browser::bytes(Some(self.speed))
        )
    }
}
impl Explorer {
    pub fn verify_copy(&mut self) {
        let Some(side) = self.side else {
            self.message = Some("Open a second pane with F6".into());
            return;
        };
        let paths = self.tab().paths();
        if paths.is_empty()
            || self
                .tab()
                .marked
                .iter()
                .any(|&i| self.tab().entry(i).is_none_or(|e| e.kind != Kind::File))
        {
            self.message = Some("Select regular files".into());
            return;
        }
        let target = self.tabs[side].root.clone();
        self.queue_copy(paths, self.tab().root.clone(), target, None);
    }

    pub fn queue_copy(
        &mut self,
        paths: Vec<PathBuf>,
        root: PathBuf,
        target: PathBuf,
        journal: Option<PathBuf>,
    ) {
        let progress = Arc::new(Progress::default());
        self.transfers.push(Transfer {
            progress,
            count: paths.len(),
            queued: Some((paths, root, target)),
            journal,
            last: (Instant::now(), 0),
            speed: 0,
        });
        self.dispatch_copy();
    }

    /// Keep a single active verified batch. Waiting batches own no threads or handles.
    pub fn dispatch_copy(&mut self) {
        self.transfers.retain(|t| {
            if t.queued.is_some() {
                t.progress.state.load(Relaxed) != CANCEL
            } else {
                Arc::strong_count(&t.progress) > 1
            }
        });
        let Some(next) = self.transfers.first_mut() else {
            return;
        };
        if next.progress.paused() {
            return;
        }
        let Some((paths, root, target)) = next.queued.take() else {
            return;
        };
        let progress = next.progress.clone();
        let existing = next.journal.take();
        self.jobs.push(std::thread::spawn(move || {
            let record = match existing {
                Some(path) => path,
                None => journal(&journal_dir()?, &root, &paths, &target)?,
            };
            copy_batch(&record, &root, &target, &paths, &progress)?;
            Ok(Outcome::Refresh)
        }));
    }
}

// Each slot is stable across retries, even when completed paths are skipped.
fn slot(record: &Path, index: usize) -> PathBuf {
    record.with_extension(format!("{index}.slot"))
}

fn copy_batch(
    record: &Path,
    root: &Path,
    target: &Path,
    paths: &[PathBuf],
    progress: &Progress,
) -> io::Result<()> {
    copy_with_limit(
        record,
        root,
        target,
        paths,
        progress,
        irafiles::operations::copy_workers(root, target),
    )
}

fn copy_with_limit(
    record: &Path,
    root: &Path,
    target: &Path,
    paths: &[PathBuf],
    progress: &Progress,
    limit: usize,
) -> io::Result<()> {
    use std::{
        collections::HashMap,
        sync::atomic::{AtomicBool, AtomicUsize},
    };
    let manifest: Value = serde_json::from_slice(&fs::read(record)?)?;
    let original = decode(&manifest["paths"]);
    let ids: HashMap<_, _> = original.iter().enumerate().map(|(i, p)| (p, i)).collect();
    let separate = manifest["version"] == 2 && !record.with_extension("resume").try_exists()?;
    let parallel = separate && paths.len() > 1 && ids.len() == original.len();
    let workers = if parallel {
        paths.len().min(limit.max(1))
    } else {
        1
    };
    progress.parallel.store(workers > 1, Relaxed);
    let next = AtomicUsize::new(0);
    let stopped = AtomicBool::new(false);
    let completed = AtomicU64::new(0);
    let run = || -> io::Result<()> {
        while !stopped.load(Relaxed) {
            let i = next.fetch_add(1, Relaxed);
            let Some(path) = paths.get(i) else { break };
            let index = *ids.get(path).ok_or(io::ErrorKind::InvalidData)?;
            let side = if separate {
                slot(record, index)
            } else {
                record.to_owned()
            };
            let dest = irafiles::insights::sync_destination(root, target, path)?;
            let saved = restore(&side, path)?;
            copy_resumable(
                path,
                &dest,
                saved.as_ref(),
                |resume| checkpoint(&side, path, resume),
                |phase, done, total| {
                    if workers == 1 {
                        return progress.checkpoint(phase, done, total);
                    }
                    while progress.paused() {
                        std::thread::sleep(Duration::from_millis(80));
                    }
                    progress.state.load(Relaxed) == CANCEL
                },
            )?;
            let count = completed.fetch_add(1, Relaxed) + 1;
            if workers > 1 {
                progress.total.store(paths.len() as u64, Relaxed);
                progress.done.fetch_max(count, Relaxed);
            }
            progress
                .index
                .fetch_max(count.min(paths.len() as u64 - 1), Relaxed);
            if side != record {
                fs::remove_file(side.with_extension("resume"))?;
            }
        }
        Ok(())
    };
    let result = std::thread::scope(|scope| {
        let jobs: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(|| {
                    let result = run();
                    if result.is_err() {
                        stopped.store(true, Relaxed)
                    }
                    result
                })
            })
            .collect();
        let mut failure = None;
        for job in jobs {
            if let Err(error) = job
                .join()
                .unwrap_or_else(|_| Err(io::Error::other("Copy worker failed")))
                && (failure.is_none() || error.kind() != io::ErrorKind::Interrupted)
            {
                failure = Some(error);
            }
        }
        failure.map_or(Ok(()), Err)
    });
    if let Err(e) = result {
        if e.kind() == io::ErrorKind::Interrupted && progress.state.load(Relaxed) == CANCEL {
            // Preserve interrupted checkpoints that still own a staged file.
            let mut retained = false;
            if separate {
                for (i, path) in original.iter().enumerate() {
                    let side = slot(record, i);
                    if side.with_extension("resume").try_exists()? {
                        if restore(&side, path)?.is_some() {
                            retained = true;
                        } else {
                            fs::remove_file(side.with_extension("resume"))?;
                        }
                    }
                }
            }
            if !retained {
                finish(record)?;
            }
        }
        return Err(io::Error::new(
            e.kind(),
            format!("{} completed. {e}", completed.load(Relaxed)),
        ));
    }
    finish(record)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "release throughput benchmark on synthetic data"]
    fn verified_copy_throughput() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("input");
        fs::create_dir(&root)?;
        let paths: Vec<_> = (0..32).map(|i| root.join(i.to_string())).collect();
        for (i, path) in paths.iter().enumerate() {
            fs::write(path, vec![i as u8; 256 * 1024])?;
        }
        let limits = [1, 2, 4, 8];
        let mut results = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
        eprintln!(
            "detected limit {}",
            irafiles::operations::copy_workers(&root, temp.path())
        );
        println!("round,workers,elapsed_us");
        for round in 0..=12 {
            for offset in 0..limits.len() {
                let i = (round + offset) % limits.len();
                let target = tempfile::tempdir_in(temp.path())?;
                let record = journal(temp.path(), &root, &paths, target.path())?;
                let progress = Progress::default();
                let start = std::time::Instant::now();
                copy_with_limit(&record, &root, target.path(), &paths, &progress, limits[i])?;
                let elapsed = start.elapsed().as_micros();
                assert_eq!(fs::read_dir(target.path())?.count(), paths.len());
                if round > 0 {
                    results[i].push(elapsed);
                    println!("{round},{},{elapsed}", limits[i]);
                }
            }
        }
        for (limit, mut times) in limits.into_iter().zip(results) {
            times.sort_unstable();
            eprintln!(
                "{limit} workers median {} us p95 {} us",
                times[6].midpoint(times[5]),
                times[11]
            );
        }
        Ok(())
    }

    #[test]
    fn independent_verified_copies_and_retry() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("from");
        let target = temp.path().join("to");
        fs::create_dir(&root)?;
        fs::create_dir(&target)?;
        let paths: Vec<_> = (0..12).map(|i| root.join(i.to_string())).collect();
        for (i, path) in paths.iter().enumerate() {
            fs::write(path, [i as u8; 2048])?;
        }
        let record = journal(temp.path(), &root, &paths, &target)?;
        fs::write(target.join("4"), b"occupied")?;
        assert!(copy_batch(&record, &root, &target, &paths, &Progress::default()).is_err());
        assert_eq!(fs::read(target.join("4"))?, b"occupied");
        fs::remove_file(target.join("4"))?;
        let (remaining, retry) = pending(temp.path(), &root, &target)?;
        copy_batch(
            &retry.unwrap(),
            &root,
            &target,
            &remaining,
            &Progress::default(),
        )?;
        for (i, path) in paths.iter().enumerate() {
            assert_eq!(fs::read(path)?, fs::read(target.join(i.to_string()))?);
        }
        assert_eq!(fs::read_dir(temp.path())?.count(), 2);
        Ok(())
    }

    #[test]
    fn recovery_is_scoped_and_never_replaces_files() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("source");
        let target = dir.path().join("target");
        fs::create_dir(&root)?;
        fs::create_dir(&target)?;
        fs::write(target.join("one"), b"keep")?;
        journal(
            dir.path(),
            &root,
            &[root.join("one"), root.join("two")],
            &target,
        )?;
        assert_eq!(pending(dir.path(), &root, &target)?.0, [root.join("two")]);
        assert!(pending(dir.path(), &target, &root)?.0.is_empty());
        assert_eq!(fs::read(target.join("one"))?, b"keep");
        fs::write(target.join("two"), b"done")?;
        assert!(pending(dir.path(), &root, &target)?.0.is_empty());
        assert_eq!(fs::read_dir(dir.path())?.count(), 2);
        Ok(())
    }

    #[test]
    fn retry_uses_original_slot_after_skipping_occupied_destination() -> io::Result<()> {
        const KEY: &str = "IRAFILES_SLOT_FIXTURE";
        if let Some(dir) = std::env::var_os(KEY) {
            let dir = PathBuf::from(dir);
            let root = dir.join("source");
            let target = dir.join("target");
            let paths = ["first", "second", "third"].map(|name| root.join(name));
            let record = journal(&dir, &root, &paths, &target)?;
            copy_resumable(
                &paths[1],
                &target.join("second"),
                None,
                |r| checkpoint(&slot(&record, 1), &paths[1], r),
                |phase, done, _| {
                    if phase == CopyPhase::Copy && done == 262144 {
                        std::process::exit(42);
                    }
                    false
                },
            )?;
            panic!("Child did not stop");
        }
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("source");
        let target = dir.path().join("target");
        fs::create_dir(&root)?;
        fs::create_dir(&target)?;
        fs::write(root.join("first"), b"original")?;
        fs::write(target.join("first"), b"occupied")?;
        fs::write(root.join("second"), vec![12; 500000])?;
        fs::write(root.join("third"), b"new")?;
        let status = std::process::Command::new(std::env::current_exe()?)
            .args([
                "--exact",
                "transfer::tests::retry_uses_original_slot_after_skipping_occupied_destination",
            ])
            .env(KEY, dir.path())
            .status()?;
        assert_eq!(status.code(), Some(42));
        let (paths, record) = pending(dir.path(), &root, &target)?;
        let record = record.unwrap();
        assert_eq!(paths.len(), 2);
        let partial = restore(&slot(&record, 1), &root.join("second"))?
            .unwrap()
            .path;
        assert_eq!(fs::metadata(&partial)?.len(), 262144);
        copy_with_limit(&record, &root, &target, &paths, &Progress::default(), 2)?;
        assert!(!partial.exists());
        assert_eq!(fs::read(target.join("first"))?, b"occupied");
        assert_eq!(fs::read(target.join("second"))?, vec![12; 500000]);
        assert_eq!(fs::read(target.join("third"))?, b"new");
        assert_eq!(fs::read_dir(dir.path())?.count(), 2);
        Ok(())
    }

    #[test]
    fn recover_after_process_exit() -> io::Result<()> {
        interrupted_copy(262144)
    }

    #[test]
    fn recover_after_lost_blocks_and_torn_checkpoint() -> io::Result<()> {
        interrupted_copy(131071)?;
        interrupted_copy(0)
    }

    fn interrupted_copy(retained: u64) -> io::Result<()> {
        const KEY: &str = "IRAFILES_CHILD_COPY_FIXTURE";
        if let Some(root) = std::env::var_os(KEY) {
            let dir = PathBuf::from(root);
            let root = dir.join("source");
            let target = dir.join("target");
            let src = root.join("folder/data");
            let dest = target.join("folder/data");
            let record = journal(&dir, &root, std::slice::from_ref(&src), &target)?;
            copy_resumable(
                &src,
                &dest,
                None,
                |r| checkpoint(&record, &src, r),
                |phase, done, _| {
                    if phase == CopyPhase::Copy && done == 262144 {
                        std::process::exit(42);
                    }
                    false
                },
            )?;
            panic!("Child did not stop");
        }
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("source");
        let target = dir.path().join("target");
        let src = root.join("folder/data");
        let dest = target.join("folder/data");
        fs::create_dir_all(root.join("folder"))?;
        fs::create_dir_all(target.join("folder"))?;
        let original: Vec<_> = (0..500000).map(|i| (i % 251) as u8).collect();
        fs::write(&src, &original)?;
        let status = std::process::Command::new(std::env::current_exe()?)
            .args(["--exact", "transfer::tests::recover_after_process_exit"])
            .env(KEY, dir.path())
            .status()?;
        assert_eq!(status.code(), Some(42));
        assert!(!dest.exists());
        let (paths, record) = pending(dir.path(), &root, &target)?;
        assert_eq!(paths.as_slice(), std::slice::from_ref(&src));
        let record = record.unwrap();
        let partial = restore(&record, &src)?.unwrap().path;
        assert_eq!(fs::metadata(&partial)?.len(), 262144);
        if retained < 262144 {
            // Simulate missing writes after the process has exited. A torn record
            // must fail closed even if the remaining prefix is intact.
            fs::OpenOptions::new()
                .write(true)
                .open(&partial)?
                .set_len(retained)?;
            let sidecar = record.with_extension("resume");
            let valid = fs::read(&sidecar)?;
            fs::write(&sidecar, &valid[..valid.len() / 2])?;
            assert!(restore(&record, &src).is_err());
            assert!(!dest.exists());
            assert_eq!(fs::read(&partial)?, original[..retained as usize]);
            fs::write(&sidecar, valid)?;
        }
        let resume = restore(&record, &src)?.unwrap();
        let mut first = None;
        copy_resumable(
            &src,
            &dest,
            Some(&resume),
            |_| unreachable!(),
            |phase, done, _| {
                if phase == CopyPhase::Copy {
                    first.get_or_insert(done);
                }
                false
            },
        )?;
        assert_eq!(first, Some(retained));
        assert_eq!(fs::read(&src)?, original);
        assert_eq!(fs::read(dest)?, original);
        assert!(!partial.exists());
        finish(&record)?;
        Ok(())
    }

    #[test]
    fn cancel_wakes_paused_transfer() {
        let progress = Arc::new(Progress::default());
        progress.control(false);
        assert!(progress.paused());
        let worker = progress.clone();
        let job = std::thread::spawn(move || worker.checkpoint(CopyPhase::Copy, 1, 2));
        progress.control(true);
        assert!(job.join().unwrap());
    }
}
