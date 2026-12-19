use irafiles::operations;
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, Write},
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

fn invalid(reason: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, reason)
}

fn ordinary(path: &Path) -> io::Result<fs::Metadata> {
    let m = path.symlink_metadata()?;
    if m.file_attributes() & 0x400 != 0 {
        return Err(invalid("Reparse points are disabled"));
    }
    Ok(m)
}

#[derive(Clone)]
pub struct Change {
    pub(super) from: PathBuf,
    pub(super) to: PathBuf,
    pub(super) identity: operations::Identity,
}
pub type Batch = Vec<Change>;

/// Compile once per batch. Preview and execution use the same name rules.
pub fn naming(
    pattern: &str,
    single: bool,
) -> io::Result<impl Fn(&Path, bool, usize) -> io::Result<String> + '_> {
    let regex = pattern
        .split_once(" => ")
        .filter(|_| !single)
        .map(|(expr, to)| regex::Regex::new(expr).map(|re| (re, to)))
        .transpose()
        .map_err(|e| invalid(&e.to_string()))?;
    Ok(move |path: &Path, directory: bool, i: usize| {
        let stem = if directory {
            path.file_name()
        } else {
            path.file_stem()
        }
        .and_then(|s| s.to_str())
        .ok_or_else(|| invalid("Invalid Unicode name"))?;
        let mut name = if single {
            pattern.to_owned()
        } else if let Some((re, to)) = &regex {
            re.replace_all(stem, *to).into_owned()
        } else {
            pattern
                .replace("{n}", &(i + 1).to_string())
                .replace("{name}", stem)
        };
        if name.is_empty() {
            return Err(invalid("Empty name"));
        }
        if !directory && let Some(ext) = path.extension() {
            name.push('.');
            name.push_str(
                ext.to_str()
                    .ok_or_else(|| invalid("Invalid Unicode extension"))?,
            );
        }
        operations::validate_name(name.as_ref())?;
        Ok(name)
    })
}

pub fn plan(paths: &[PathBuf], pattern: &str) -> io::Result<Batch> {
    let rename = naming(pattern, paths.len() == 1)?;
    let mut names = HashSet::new();
    let mut batch = vec![];
    for (i, path) in paths.iter().enumerate() {
        let identity = operations::identity(path)?;
        let meta = ordinary(path)?;
        let name = rename(path, meta.is_dir(), i)?;
        let to = path.with_file_name(&name);
        if !names.insert(name.to_lowercase()) {
            return Err(invalid("Duplicate name"));
        }
        if &to != path {
            if to.try_exists()? {
                return Err(invalid("Destination exists"));
            }
            batch.push(Change {
                from: path.clone(),
                to,
                identity,
            });
        }
    }
    Ok(batch)
}

pub fn plan_move(paths: &[PathBuf], target: &Path) -> io::Result<Batch> {
    paths
        .iter()
        .map(|from| {
            let identity = operations::identity(from)?;
            if !ordinary(from)?.is_file() {
                return Err(invalid("Select regular files"));
            }
            let to = target.join(from.file_name().ok_or_else(|| invalid("Missing name"))?);
            if to.try_exists()? {
                return Err(invalid("Destination exists"));
            }
            Ok(Change {
                from: from.clone(),
                to,
                identity,
            })
        })
        .collect()
}

/// Preserve inverse steps even when a later rename fails.
pub fn apply(batch: Batch) -> (Batch, Option<String>) {
    let mut inverse = vec![];
    let mut error = None;
    for Change { from, to, identity } in batch {
        if let Err(e) = operations::move_if_unchanged(&from, &to, identity) {
            error = Some(format!(
                "{} completed. {}: {e}",
                inverse.len(),
                from.display()
            ));
            break;
        }
        inverse.push(Change {
            from: to,
            to: from,
            identity,
        });
    }
    inverse.reverse();
    (inverse, error)
}

pub fn destinations(batch: &Batch) -> Vec<PathBuf> {
    batch.iter().map(|c| c.from.clone()).collect()
}

pub fn paste_image(root: &Path, image: gpui::Image) -> io::Result<PathBuf> {
    let ext = match image.format {
        gpui::ImageFormat::Png => "png",
        gpui::ImageFormat::Jpeg => "jpg",
        gpui::ImageFormat::Gif => "gif",
        gpui::ImageFormat::Webp => "webp",
        gpui::ImageFormat::Bmp => "bmp",
        _ => return Err(invalid("Unsupported clipboard image")),
    };
    for n in 1..=9999 {
        let path = root.join(format!("Clipboard {n}.{ext}"));
        match File::create_new(&path) {
            Ok(mut file) => {
                file.write_all(&image.bytes)?;
                return Ok(path);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(invalid("No free clipboard name"))
}

pub fn compress(paths: &[PathBuf], target: &Path) -> io::Result<PathBuf> {
    let mut pending = paths.to_vec();
    let parent = target.parent().ok_or_else(|| invalid("Missing parent"))?;
    if target.try_exists()? {
        return Err(invalid("Destination exists"));
    }
    let temp = tempfile::NamedTempFile::new_in(parent)?;
    let mut out = ZipWriter::new(temp);
    while let Some(path) = pending.pop() {
        let meta = ordinary(&path)?;
        let name = path
            .strip_prefix(parent)
            .ok()
            .and_then(|p| p.to_str())
            .ok_or_else(|| invalid("Invalid archive path"))?
            .replace('\\', "/");
        if meta.is_dir() {
            out.add_directory(name, SimpleFileOptions::default())?;
            for entry in fs::read_dir(path)? {
                pending.push(entry?.path());
            }
        } else {
            out.start_file(
                name,
                SimpleFileOptions::default().large_file(meta.len() >= u32::MAX as u64),
            )?;
            io::copy(&mut File::open(path)?, &mut out)?;
        }
    }
    out.finish()?.persist_noclobber(target)?;
    Ok(target.to_owned())
}

pub fn extract(path: &Path) -> io::Result<PathBuf> {
    extract_limited(path, 100_000, 16 << 30)
}

fn extract_limited(path: &Path, entries: usize, mut remaining: u64) -> io::Result<PathBuf> {
    use std::io::Read;
    ordinary(path)?;
    let mut zip = ZipArchive::new(File::open(path)?)?;
    if zip.len() > entries {
        return Err(invalid("Too many archive entries"));
    }
    let root = path.with_extension("extracted");
    if root.try_exists()? {
        return Err(invalid("Destination exists"));
    }
    let stage = tempfile::tempdir_in(path.parent().ok_or_else(|| invalid("Missing parent"))?)?;
    for i in 0..zip.len() {
        let mut file = zip.by_index(i)?;
        let mut dest = stage.path().to_owned();
        let name = file.name().trim_end_matches(['/', '\\']);
        for part in name.split(['/', '\\']) {
            operations::validate_name(part.as_ref())?;
            dest.push(part);
        }
        if file.is_symlink() {
            return Err(invalid("Archive contains a link"));
        }
        if file.is_dir() {
            fs::create_dir_all(dest)?;
        } else {
            fs::create_dir_all(dest.parent().unwrap())?;
            let size = file.size();
            remaining = remaining
                .checked_sub(size)
                .ok_or_else(|| invalid("Archive exceeds extraction limit"))?;
            // Enforce the declared length even when the directory metadata lies.
            let written = io::copy(
                &mut file.by_ref().take(size + 1),
                &mut File::create_new(dest)?,
            )?;
            if written != size {
                return Err(invalid("Archive size mismatch"));
            }
        }
    }
    operations::move_entry(stage.path(), &root)?;
    // The directory now belongs to the user at its published destination.
    let _ = stage.keep();
    Ok(root)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rename_and_replay() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let paths = ["one.txt", "two.txt"].map(|s| dir.path().join(s));
        for p in &paths {
            fs::write(p, b"original")?;
        }
        assert!(plan(&paths, "same").is_err());
        assert!(plan(&paths, "../{n}").is_err());
        let (undo, error) = apply(plan(&paths, "prefix-{n}-{name}")?);
        assert_eq!(error, None);
        assert_eq!(fs::read(dir.path().join("prefix-2-two.txt"))?, b"original");
        let (redo, error) = apply(undo);
        assert_eq!(error, None);
        assert_eq!(redo.len(), 2);
        let (_, error) = apply(plan(&paths, "^o => O_")?);
        assert_eq!(error, None);
        assert!(dir.path().join("O_ne.txt").exists());
        Ok(())
    }
    #[test]
    fn move_conflict_keeps_completed_steps_reversible() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let target = dir.path().join("target");
        fs::create_dir(&target)?;
        let paths = ["one", "two"].map(|s| dir.path().join(s));
        for path in &paths {
            fs::write(path, b"source")?;
        }
        let batch = plan_move(&paths, &target)?;
        fs::write(target.join("two"), b"occupied")?;
        let (undo, error) = apply(batch);
        assert!(error.is_some());
        assert_eq!(undo.len(), 1);
        assert!(!paths[0].exists());
        let (redo, error) = apply(undo);
        assert!(error.is_none());
        assert_eq!(fs::read(&paths[0])?, b"source");
        assert!(apply(redo).1.is_none());
        assert_eq!(fs::read(target.join("two"))?, b"occupied");
        assert_eq!(fs::read(&paths[1])?, b"source");
        Ok(())
    }

    #[test]
    fn zip_round_trip_and_traversal() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let folder = dir.path().join("folder");
        fs::create_dir(&folder)?;
        fs::write(folder.join("α.txt"), b"data")?;
        let path = compress(&[folder], &dir.path().join("files.zip"))?;
        assert!(extract_limited(&path, 1, 4).is_err());
        assert!(extract_limited(&path, 2, 3).is_err());
        assert!(!path.with_extension("extracted").exists());
        let out = extract_limited(&path, 2, 4)?;
        assert_eq!(fs::read(out.join("folder/α.txt"))?, b"data");
        assert!(extract(&path).is_err());
        let bad = dir.path().join("bad.zip");
        let mut zip = ZipWriter::new(File::create_new(&bad)?);
        zip.start_file("../outside", SimpleFileOptions::default())?;
        zip.finish()?;
        assert!(extract(&bad).is_err());
        assert!(!dir.path().join("outside").exists());
        assert!(!bad.with_extension("extracted").exists());
        Ok(())
    }
}
