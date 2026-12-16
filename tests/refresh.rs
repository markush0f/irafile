#![cfg(windows)]
use irafiles::{Engine, Index, Location, Query, TrackedIndex};
use std::{
    fs, io,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

const WAIT: Duration = Duration::from_secs(8);
fn verify(engine: &Arc<Engine>, mut tree: TrackedIndex, root: &Path) -> io::Result<TrackedIndex> {
    let previous = tree.snapshot();
    let start = Instant::now();
    loop {
        tree = engine.update(tree)?.wait(WAIT)?;
        if !Arc::ptr_eq(&previous, &tree.snapshot()) {
            break;
        }
        assert!(start.elapsed() < WAIT);
        std::thread::sleep(Duration::from_millis(2));
    }
    let rows = |index: &Index| {
        index
            .search(Query::default())
            .map(|hit| (hit.path(), hit.kind(), hit.modified(), hit.bytes()))
            .collect::<Vec<_>>()
    };
    let current = tree.snapshot();
    let expected = Index::build(root)?;
    assert_eq!(rows(&current), rows(&expected));
    let cache = tempfile::tempdir()?;
    let path = cache.path().join("snapshot");
    current.save(&path)?;
    assert_eq!(rows(&Index::load(root, path)?), rows(&expected));
    Ok(tree)
}

#[test]
fn refresh_matches_disk_after_branch_and_topology_changes() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    for child in ["a", "b", "c", "empty"] {
        fs::create_dir(root.join(child))?;
        if child != "empty" {
            let nested = root.join(child).join("nested/deep");
            fs::create_dir_all(&nested)?;
            fs::write(nested.join("shared"), b"identical")?;
            fs::write(root.join(child).join("shared"), b"other")?;
        }
    }
    let engine = Arc::new(Engine::new(1 << 20, WAIT)?);
    let mut tree = engine
        .track_partitioned(root.to_owned(), Location::Local)?
        .wait(WAIT)?;
    assert_eq!(tree.watched_branches(), 4);
    let original = tree.snapshot();
    tree = engine.reconcile(&tree)?.wait(WAIT)?;
    assert!(!Arc::ptr_eq(&original, &tree.snapshot()));
    assert_eq!(tree.watched_branches(), 4);
    let old = tree.snapshot();
    fs::create_dir_all(root.join("a/added/deeper"))?;
    fs::write(root.join("a/added/deeper/shared"), b"new")?;
    tree = verify(&engine, tree, root)?;
    assert_eq!(old.len() + 3, tree.snapshot().len());
    fs::rename(root.join("b/shared"), root.join("empty/shared"))?;
    fs::remove_file(root.join("a/nested/deep/shared"))?;
    tree = verify(&engine, tree, root)?;
    fs::write(root.join("aaa"), b"root")?;
    fs::write(root.join("c/shared"), b"changed")?;
    tree = verify(&engine, tree, root)?;
    fs::rename(root.join("c"), root.join("renamed"))?;
    tree = verify(&engine, tree, root)?;
    fs::write(root.join("renamed/nested/deep/shared"), b"after rename")?;
    verify(&engine, tree, root)?;
    Ok(())
}

#[test]
fn remote_or_wide_trees_fall_back_to_full_refresh() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let engine = Arc::new(Engine::new(1024, WAIT)?);
    for i in 0..65 {
        fs::create_dir(root.join(i.to_string()))?;
    }
    for location in [Location::Local, Location::Remote] {
        let tree = engine
            .track_partitioned(root.to_owned(), location)?
            .wait(WAIT)?;
        assert_eq!(tree.watched_branches(), 0);
        fs::write(root.join("0").join(format!("{location:?}")), [])?;
        verify(&engine, tree, root)?;
    }
    Ok(())
}
