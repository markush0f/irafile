mod common;
use common::TestDir;
use irafiles::{Index, Kind, Monitor, Query};
use std::{ffi::OsStr, fs, io};

#[test]
fn tree_matches_reference_and_preserves_hard_links() -> io::Result<()> {
    let dir = TestDir::new()?;
    let root = &dir.0;
    fs::create_dir_all(root.join("a/b"))?;
    let file = root.join("a/b/test.txt");
    fs::write(&file, b"data")?;
    fs::hard_link(&file, root.join("test.txt"))?;
    fs::write(root.join("test.bin"), b"")?;
    let time = fs::metadata(&file)?.modified()?;
    let index = Index::build(root)?;
    let mut actual: Vec<_> = index
        .search(Query::default())
        .map(|hit| hit.path())
        .collect();
    actual.sort();
    let mut expected = ["a", "a/b", "a/b/test.txt", "test.bin", "test.txt"].map(|p| root.join(p));
    expected.sort();
    assert_eq!(actual, expected);
    let query = Query {
        name: Some(OsStr::new("test.txt")),
        contains: Some("est"),
        extension: Some(OsStr::new("txt")),
        kind: Some(Kind::File),
        min_bytes: Some(4),
        max_bytes: Some(4),
        since: Some(time),
        until: Some(time),
    };
    assert_eq!(index.search(query).count(), 2);
    for q in [
        Query {
            name: Some("absent".as_ref()),
            ..Default::default()
        },
        Query {
            contains: Some("TEST"),
            ..Default::default()
        },
        Query {
            extension: Some("zip".as_ref()),
            ..Default::default()
        },
        Query {
            min_bytes: Some(5),
            ..Default::default()
        },
        Query {
            until: Some(std::time::UNIX_EPOCH),
            ..Default::default()
        },
    ] {
        assert_eq!(index.search(q).count(), 0);
    }
    assert_eq!(
        index
            .search(Query {
                max_bytes: Some(0),
                ..Default::default()
            })
            .count(),
        1
    );
    let mut count = 0;
    assert_eq!(
        Index::build_until(root, || {
            count += 1;
            count > 2
        })
        .unwrap_err()
        .kind(),
        io::ErrorKind::Interrupted
    );
    Ok(())
}

#[test]
fn monitor_recovers_after_lost_events_and_failed_poll() -> io::Result<()> {
    let dir = TestDir::new()?;
    let root = dir.0.join("root");
    fs::create_dir(&root)?;
    let mut monitor = Monitor::open(&root)?;
    assert!(!monitor.poll()?);
    fs::write(root.join("old"), b"1")?;
    assert!(monitor.poll()?);
    monitor.invalidate();
    assert!(monitor.snapshot().is_none());
    fs::rename(root.join("old"), root.join("new"))?;
    fs::write(root.join("new"), b"123")?;
    assert!(monitor.poll()?);
    let index = monitor.snapshot().unwrap();
    let hit = index.search(Query::default()).next().unwrap();
    assert_eq!(hit.bytes(), Some(3));
    assert_eq!(hit.name(), "new");
    fs::remove_file(root.join("new"))?;
    fs::remove_dir(&root)?;
    assert!(monitor.poll().is_err());
    assert!(monitor.snapshot().is_none());
    fs::create_dir(&root)?;
    assert!(monitor.poll()?);
    assert!(monitor.snapshot().unwrap().is_empty());
    Ok(())
}

#[cfg(windows)]
#[test]
fn junction_to_parent_is_a_leaf() -> io::Result<()> {
    let dir = TestDir::new()?;
    let link = dir.0.join("back");
    let status=std::process::Command::new("powershell.exe")
        .args(["-NoProfile","-NonInteractive","-Command","$ErrorActionPreference='Stop'; New-Item -ItemType Junction -Path $env:IRA_LINK -Target $env:IRA_ROOT | Out-Null"])
        .env("IRA_LINK",&link).env("IRA_ROOT",&dir.0).status()?;
    assert!(status.success());
    let index = Index::build(&dir.0)?;
    assert_eq!(index.len(), 1);
    assert_eq!(
        index.search(Query::default()).next().unwrap().kind(),
        Kind::Symlink
    );
    assert!(Index::build(&link).is_err());
    assert!(irafiles::operations::delete(&link).is_err());
    assert!(link.exists());
    for backend in [
        irafiles::Backend::Standard,
        irafiles::Backend::Native,
        irafiles::Backend::Auto,
    ] {
        let entries = irafiles::list_with(&dir.0, backend)?;
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].kind, Kind::Symlink);
        assert_eq!(entries[0].bytes, None);
    }
    fs::remove_dir(link)?;
    Ok(())
}
