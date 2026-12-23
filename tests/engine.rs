mod common;
use common::TestDir;
use irafiles::{Action, Engine, Kind, Location, Query, actions};
use std::{fs, io, sync::Arc, time::Duration};
const WAIT: Duration = Duration::from_secs(8);

#[test]
fn folder_filter_preserves_identity_and_groups_when_sorted() -> io::Result<()> {
    use irafiles::FolderOrder::{Name, Size};
    let dir = TestDir::new()?;
    fs::create_dir(dir.0.join("notes"))?;
    fs::write(dir.0.join("note-A.txt"), b"a")?;
    fs::write(dir.0.join("note-B.txt"), b"bb")?;
    fs::write(dir.0.join("other.txt"), b"ccc")?;
    let engine = Engine::new(1 << 20, WAIT)?;
    let folder = engine.open(dir.0.clone(), Location::Local)?.wait(WAIT)?;
    let filter = |text: &str, order, desc| {
        engine
            .filter_folder(folder.clone(), text.to_owned(), order, desc)?
            .wait(WAIT)
    };
    assert_eq!(filter("NoTe", Size, true)?, [0, 2, 1]);
    assert_eq!(filter("", Name, true)?, [0, 3, 2, 1]);
    assert_eq!(filter("TXT", Size, false)?, [1, 2, 3]);
    assert!(filter("missing", Name, false)?.is_empty());
    assert_eq!(folder.entries()[1].path, dir.0.join("note-A.txt"));
    Ok(())
}

#[test]
fn background_globs_own_the_pattern_and_limit_results() -> io::Result<()> {
    let dir = TestDir::new()?;
    for name in ["alpha.log", "alpha.txt", "alpha2.txt", "beta.txt"] {
        fs::write(dir.0.join(name), b"data")?;
    }
    let engine = Engine::new(1024, WAIT)?;
    let index = engine
        .index(dir.0.clone(), None, Location::Local, true)?
        .wait(WAIT)?;
    let pattern = String::from("AlPhA*");
    let task = engine.search_glob(
        index.clone(),
        Query {
            extension: Some("txt".as_ref()),
            ..Default::default()
        },
        &pattern,
        true,
        1,
    )?;
    let second = engine.search_glob_page(
        index.clone(),
        Query {
            extension: Some("txt".as_ref()),
            ..Default::default()
        },
        &pattern,
        true,
        1,
        1,
    )?;
    assert_eq!(second.wait(WAIT)?, vec![dir.0.join("alpha2.txt")]);
    drop(pattern);
    assert_eq!(task.wait(WAIT)?, vec![dir.0.join("alpha.txt")]);
    assert!(
        engine
            .search_glob(index, Query::default(), "*", false, 0)?
            .wait(WAIT)?
            .is_empty()
    );
    Ok(())
}

#[cfg(windows)]
#[test]
fn background_writes_invalidate_without_overwriting() -> io::Result<()> {
    use irafiles::operations::Operation::*;
    let dir = TestDir::new()?;
    let engine = Arc::new(Engine::new(1 << 20, WAIT)?);
    let source = dir.0.join("original");
    let destination = dir.0.join("copy");
    fs::write(&source, b"contents")?;
    let old = engine.open(dir.0.clone(), Location::Local)?.wait(WAIT)?;
    let run = |op| engine.execute(op, Location::Local)?.wait(WAIT);
    let copy = || CopyVerified {
        source: source.clone(),
        destination: destination.clone(),
    };
    run(copy())?;
    assert!(engine.cached(&dir.0).is_none());
    assert_eq!(old.entries().len(), 1);
    assert!(run(copy()).is_err());
    assert_eq!(fs::read(&destination)?, b"contents");
    run(Rename {
        source: destination,
        name: "renamed".into(),
    })?;
    run(Move {
        source: dir.0.join("renamed"),
        destination: dir.0.join("moved"),
    })?;
    run(Delete {
        path: dir.0.join("moved"),
    })?;
    assert_eq!(fs::read(source)?, b"contents");
    Ok(())
}

#[cfg(windows)]
#[test]
fn tracking_coalesces_writes_and_keeps_old_views() -> io::Result<()> {
    let dir = TestDir::new()?;
    let engine = Arc::new(Engine::new(1024, WAIT)?);
    let mut tree = engine.track(dir.0.clone(), Location::Local)?.wait(WAIT)?;
    let old = tree.snapshot();
    tree = engine.update(tree)?.wait(WAIT)?;
    assert!(Arc::ptr_eq(&old, &tree.snapshot()));
    fs::create_dir(dir.0.join("sub"))?;
    fs::write(dir.0.join("sub/file"), b"data")?;
    let start = std::time::Instant::now();
    while tree.snapshot().len() != 2 {
        assert!(start.elapsed() < WAIT);
        tree = engine.update(tree)?.wait(WAIT)?;
    }
    assert!(old.is_empty());
    Ok(())
}

#[cfg(windows)]
#[test]
fn watching_invalidates_and_search_owns_filters() -> io::Result<()> {
    let dir = TestDir::new()?;
    let engine = Engine::new(1 << 20, WAIT)?;
    let mut watch = engine
        .watch(dir.0.clone(), Location::Local, true)?
        .wait(WAIT)?;
    engine.open(dir.0.clone(), Location::Local)?.wait(WAIT)?;
    assert!(!engine.poll_changes(&mut watch)?);
    fs::write(dir.0.join("alpha.txt"), b"file")?;
    let start = std::time::Instant::now();
    while !engine.poll_changes(&mut watch)? {
        assert!(start.elapsed() < WAIT);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(engine.cached(&dir.0).is_none());
    fs::write(dir.0.join("beta.txt"), b"file")?;
    let index = engine
        .index(dir.0.clone(), None, Location::Local, true)?
        .wait(WAIT)?;
    let filter = String::from("a.");
    let pending = engine.search(
        index,
        Query {
            contains: Some(&filter),
            extension: Some("txt".as_ref()),
            ..Query::default()
        },
        1,
    )?;
    drop(filter);
    assert_eq!(pending.wait(WAIT)?, vec![dir.0.join("alpha.txt")]);
    Ok(())
}

#[cfg(windows)]
#[test]
#[ignore = "Requires a readable NTFS journal on the temporary drive"]
fn read_journal_header() -> io::Result<()> {
    let drive = std::env::temp_dir()
        .to_str()
        .unwrap()
        .chars()
        .next()
        .unwrap();
    let volume = irafiles::ntfs::Volume::open(drive)?;
    assert!(volume.checkpoint()?.next >= 0);
    Ok(())
}

#[test]
fn shared_views_and_explicit_invalidation() -> io::Result<()> {
    let dir = TestDir::new()?;
    fs::write(dir.0.join("a"), b"data")?;
    let engine = Engine::new(1 << 20, Duration::from_secs(60))?;
    let first = engine.open(dir.0.clone(), Location::Local)?.wait(WAIT)?;
    let second = engine.open(dir.0.clone(), Location::Local)?.wait(WAIT)?;
    assert!(Arc::ptr_eq(&first, &second));
    assert_eq!(first.entries().len(), 1);
    fs::write(dir.0.join("b"), b"data")?;
    engine.invalidate();
    assert!(engine.cached(&dir.0).is_none());
    assert_eq!(
        engine
            .open(dir.0.clone(), Location::Local)?
            .wait(WAIT)?
            .entries()
            .len(),
        2
    );
    assert_eq!(
        engine
            .first(dir.0.clone(), Location::Remote, 1)?
            .wait(WAIT)?
            .len(),
        1
    );
    assert!(actions(Kind::File).contains(&Action::Copy));
    assert_eq!(actions(Kind::Symlink), [Action::Properties]);
    let small = Engine::new(0, Duration::ZERO)?;
    small.open(dir.0.clone(), Location::Local)?.wait(WAIT)?;
    assert!(small.cached(&dir.0).is_none());
    Ok(())
}

#[cfg(windows)]
#[test]
fn cached_start_and_refresh() -> io::Result<()> {
    let dir = TestDir::new()?;
    let root = dir.0.join("files");
    fs::create_dir(&root)?;
    let engine = Engine::new(1024, WAIT)?;
    let path = dir.0.join("saved");
    let start = |refresh| {
        engine
            .index(root.clone(), Some(path.clone()), Location::Local, refresh)?
            .wait(WAIT)
    };
    assert!(start(false)?.is_empty());
    fs::write(root.join("new"), b"file")?;
    assert!(start(false)?.is_empty());
    assert_eq!(start(true)?.search(Query::default()).count(), 1);
    fs::write(&path, b"IRAFIDX1broken")?;
    assert_eq!(start(false)?.len(), 1);
    Ok(())
}

#[cfg(windows)]
#[test]
fn image_thumbnail_round_trip() -> io::Result<()> {
    let dir = TestDir::new()?;
    let path = dir.0.join("test.bmp");
    let mut image = vec![0u8; 54 + 64 * 64 * 3];
    let length = image.len() as u32;
    image[..2].copy_from_slice(b"BM");
    for (offset, n) in [(2, length), (10, 54), (14, 40), (18, 64), (22, 64)] {
        image[offset..offset + 4].copy_from_slice(&n.to_le_bytes());
    }
    image[26] = 1;
    image[28] = 24;
    for pixel in image[54..].chunks_mut(3) {
        pixel[2] = 255;
    }
    fs::write(&path, image)?;
    let engine = Engine::new(1 << 20, WAIT)?;
    let first = engine
        .thumbnail(path.clone(), 32, Location::Local)?
        .wait(WAIT)?;
    assert!(first.width <= 32 && first.height <= 32);
    assert_eq!(first.bgra.len(), (first.width * first.height * 4) as usize);
    assert!(first.bgra[2] > 200);
    let next = engine.thumbnail(path, 32, Location::Local)?.wait(WAIT)?;
    assert!(Arc::ptr_eq(&first, &next));
    Ok(())
}

#[test]
#[cfg(windows)]
fn view_filters_hidden_entries_and_orders_metadata() -> io::Result<()> {
    use irafiles::FolderOrder::{Extension, Modified};
    use std::os::windows::fs::OpenOptionsExt;
    use std::time::SystemTime;
    let dir = TestDir::new()?;
    let a = fs::File::create(dir.0.join("a.zip"))?;
    let b = fs::File::create(dir.0.join("b.rs"))?;
    a.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(86400))?;
    b.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(3600))?;
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .attributes(2)
        .open(dir.0.join("c.txt"))?;
    let engine = Engine::new(1 << 20, WAIT)?;
    let folder = engine.open(dir.0.clone(), Location::Local)?.wait(WAIT)?;
    for order in [Modified, Extension] {
        let ids = engine
            .folder_view(folder.clone(), String::new(), order, false, false)?
            .wait(WAIT)?;
        assert_eq!(ids, [1, 0]);
    }
    assert_eq!(
        engine
            .filter_folder(folder, String::new(), Extension, false)?
            .wait(WAIT)?,
        [1, 2, 0]
    );
    Ok(())
}

#[cfg(windows)]
#[test]
fn saved_pages_require_matching_root_and_explicit_refresh() -> io::Result<()> {
    let dir = TestDir::new()?;
    let root = dir.0.join("tree");
    fs::create_dir(&root)?;
    let cache = dir.0.join("snapshot");
    let engine = Engine::new(1 << 20, WAIT)?;
    assert!(
        engine
            .save_index(root.clone(), root.join("bad"))?
            .wait(WAIT)
            .is_err()
    );
    for name in ["one", "two", "three"] {
        fs::write(root.join(name), b"")?;
    }
    let index = engine.save_index(root.clone(), cache.clone())?.wait(WAIT)?;
    let all = engine.search(index, Query::default(), 3)?.wait(WAIT)?;
    fs::write(root.join("four"), b"")?;
    let saved = engine
        .saved_index(root.clone(), cache.clone())?
        .wait(WAIT)?;
    assert_eq!(saved.len(), 3);
    let next = engine
        .search_page(saved, Query::default(), 2, 2)?
        .wait(WAIT)?;
    assert_eq!(next, all[2..]);
    assert!(
        engine
            .saved_index(dir.0.clone(), cache.clone())?
            .wait(WAIT)
            .is_err()
    );
    assert_eq!(engine.save_index(root, cache)?.wait(WAIT)?.len(), 4);
    Ok(())
}
