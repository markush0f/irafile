#![cfg(windows)]
mod common;
use common::TestDir;
use irafiles::{Index, Query};
use std::{ffi::OsString, fs, io, os::windows::ffi::OsStringExt};

#[test]
fn persisted_index_round_trips_and_rejects_damage() -> io::Result<()> {
    let dir = TestDir::new()?;
    let root = dir.0.join("tree");
    fs::create_dir_all(root.join("sub"))?;
    let path = root.join("sub/Report-\u{1f4c1}.TXT");
    fs::write(&path, b"data")?;
    fs::write(root.join(OsString::from_wide(&[97, 0xd800])), [])?;
    let cache = dir.0.join("cache");
    let index = Index::build(&root)?;
    index.save(&cache)?;
    index.save(&cache)?;
    let loaded = Index::load(&root, &cache)?;
    assert_eq!(loaded.len(), 3);
    assert_eq!(
        loaded
            .search_glob(Query::default(), "re*rt-?.txt", true)
            .next()
            .unwrap()
            .path(),
        path
    );
    assert_eq!(
        loaded.search_glob(Query::default(), "*.txt", false).count(),
        0
    );
    assert!(Index::load(&dir.0, &cache).is_err());
    let mut data = fs::read(&cache)?;
    assert_eq!(Index::from_snapshot(&root, &data)?.len(), loaded.len());
    assert!(Index::from_snapshot(&root, &data[..data.len() - 1]).is_err());
    data[16] ^= 1;
    assert!(Index::from_snapshot(&root, &data).is_err());
    fs::write(&cache, data)?;
    assert!(Index::load(&root, &cache).is_err());
    fs::write(&cache, b"unrelated file")?;
    assert!(index.save(&cache).is_err());
    assert_eq!(fs::read(cache)?, b"unrelated file");
    Ok(())
}
