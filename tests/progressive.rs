use irafiles::{Engine, FolderOrder, Listing, Location};
use std::{
    fs, io,
    sync::Arc,
    time::{Duration, Instant},
};
const WAIT: Duration = Duration::from_secs(10);

#[test]
fn missing_root_ends_stream_without_publishing_an_empty_folder() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("missing");
    let engine = Engine::new(1 << 20, WAIT)?;
    let mut stream = engine.open_progressive(root.clone(), Location::Local)?;
    let start = Instant::now();
    loop {
        assert!(start.elapsed() < WAIT);
        match stream.poll() {
            Ok(None) => std::thread::yield_now(),
            Ok(Some(_)) => panic!("missing folder published a listing"),
            Err(e) => {
                assert_eq!(e.kind(), io::ErrorKind::NotFound);
                break;
            }
        }
    }
    assert!(stream.poll()?.is_none());
    assert!(engine.cached(&root).is_none());
    Ok(())
}

#[test]
fn progressive_matches_public_list_and_caches_only_final() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    for i in 0..340 {
        fs::write(root.join(format!("ñ-{i}.rs")), b"abc")?;
    }
    fs::create_dir(root.join("folder"))?;
    let engine = Engine::new(1 << 20, WAIT)?;
    let mut stream = engine.open_progressive(root.to_owned(), Location::Local)?;
    let start = Instant::now();
    let view = loop {
        assert!(start.elapsed() < WAIT);
        match stream.poll()? {
            Some(Listing::Complete(folder)) => break folder,
            Some(Listing::Initial(folder) | Listing::Progress(folder)) => {
                assert!(!folder.is_empty());
                assert!(engine.cached(root).is_none_or(|v| v.len() == 341));
            }
            None => std::thread::yield_now(),
            _ => panic!("Incomplete enumeration"),
        }
    };
    assert!(stream.poll()?.is_none());
    assert!(Arc::ptr_eq(&view, &engine.cached(root).unwrap()));
    let reference = irafiles::list(root)?;
    assert_eq!(view.len(), reference.len());
    for (a, b) in view.iter().zip(reference) {
        let e = a.to_entry();
        assert_eq!(
            (e.path, e.kind, e.bytes, e.attributes, e.created, e.modified),
            (b.path, b.kind, b.bytes, b.attributes, b.created, b.modified)
        );
    }
    let ids = engine
        .filter_folder(view.clone(), ".rs".into(), FolderOrder::Natural, false)?
        .wait(WAIT)?;
    assert_eq!(ids.len(), 340);
    assert_eq!(view.entry(ids[10]).unwrap().name, "ñ-10.rs");
    Ok(())
}

#[cfg(windows)]
#[test]
fn independent_subscribers_reconcile_without_losing_other_cache_entries() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().to_owned();
    let other = tempfile::tempdir()?;
    let engine = Engine::new(1 << 20, WAIT)?;
    let cached = engine
        .open(other.path().to_owned(), Location::Local)?
        .wait(WAIT)?;
    let (send, recv) = std::sync::mpsc::channel();
    let a = engine
        .subscribe(root.clone(), Location::Local, || {})?
        .wait(WAIT)?;
    let b = engine
        .subscribe(root.clone(), Location::Local, move || {
            let _ = send.send(());
        })?
        .wait(WAIT)?;
    let view = engine.open(root.clone(), Location::Local)?.wait(WAIT)?;
    fs::write(root.join("test.txt"), b"abc")?;
    recv.recv_timeout(WAIT).unwrap();
    assert!(a.drain().names.contains(std::ffi::OsStr::new("test.txt")));
    drop(a);
    let next = engine.reconcile_folder(view, b.drain())?.wait(WAIT)?;
    assert_eq!(next.len(), 1);
    assert_eq!(next.entry(0).unwrap().bytes(), Some(3));
    assert!(Arc::ptr_eq(&cached, &engine.cached(other.path()).unwrap()));
    fs::remove_file(root.join("test.txt"))?;
    let start = Instant::now();
    loop {
        assert!(start.elapsed() < WAIT);
        recv.recv_timeout(WAIT).unwrap();
        let delta = b.drain();
        if delta.names.contains(std::ffi::OsStr::new("test.txt")) {
            assert!(engine.reconcile_folder(next, delta)?.wait(WAIT)?.is_empty());
            break;
        }
    }
    Ok(())
}
