mod common;
use common::TestDir;
use irafiles::{Detail, Kind, scan, scan_filtered};
use std::{fs, io};

#[cfg(any(windows, unix))]
#[test]
#[cfg_attr(windows, ignore = "Requires permission to create symbolic links")]
fn dangling_link_is_not_followed() -> io::Result<()> {
    #[cfg(unix)]
    use std::os::unix::fs::symlink;
    #[cfg(windows)]
    use std::os::windows::fs::symlink_file as symlink;
    let dir = TestDir::new()?;
    symlink(dir.0.join("missing"), dir.0.join("link"))?;
    for backend in [
        irafiles::Backend::Standard,
        irafiles::Backend::Auto,
        #[cfg(windows)]
        irafiles::Backend::Native,
    ] {
        let item = irafiles::scan_with(&dir.0, Detail::Sizes, backend)?
            .next()
            .unwrap()?;
        assert_eq!(item.kind, Kind::Symlink);
        assert_eq!(item.bytes, None);
    }
    Ok(())
}

#[test]
fn removing_a_file_during_iteration_keeps_other_entries_readable() -> io::Result<()> {
    let dir = TestDir::new()?;
    for name in ["a", "b", "c"] {
        fs::write(dir.0.join(name), b"abc")?;
    }
    let mut it = scan(&dir.0, Detail::Sizes)?;
    let first = it.next().unwrap()?;
    let (removed, stable) = if first.name == "a" {
        ("b", "c")
    } else {
        ("a", if first.name == "b" { "c" } else { "b" })
    };
    fs::remove_file(dir.0.join(removed))?;
    // The system may still have the deleted entry in its buffer.
    let mut found = false;
    for item in it {
        match item {
            Ok(entry) if entry.name == stable => {
                assert_eq!(entry.bytes, Some(3));
                found = true;
            }
            Ok(entry) => assert_eq!(entry.name, removed),
            Err(error) => assert_eq!(error.path, Some(dir.0.join(removed))),
        }
    }
    assert!(found);
    Ok(())
}

#[test]
fn empty_and_missing_are_distinct() -> io::Result<()> {
    let dir = TestDir::new()?;
    assert!(scan(&dir.0, Detail::Basic)?.next().is_none());
    let missing = dir.0.join("missing");
    assert_eq!(
        scan(&missing, Detail::Basic).err().unwrap().kind(),
        io::ErrorKind::NotFound
    );
    Ok(())
}

#[test]
fn native_names_and_optional_sizes() -> io::Result<()> {
    let dir = TestDir::new()?;
    let root = &dir.0;
    fs::create_dir(root.join("a"))?;
    fs::write(root.join("a/inside"), b"x")?;
    fs::write(root.join("b"), b"")?;
    fs::write(root.join("\u{6771}\u{4eac} \u{1f4c1}"), "\u{f1}")?;
    for detail in [Detail::Basic, Detail::Sizes] {
        let mut items = scan(root, detail)?.collect::<Result<Vec<_>, _>>()?;
        items.sort_by(|a, b| a.name.cmp(&b.name));
        assert_eq!(items.len(), 3);
        for (item, (name, kind, bytes)) in items.iter().zip([
            ("a", Kind::Directory, None),
            ("b", Kind::File, Some(0)),
            ("\u{6771}\u{4eac} \u{1f4c1}", Kind::File, Some(2)),
        ]) {
            assert_eq!(item.name, name);
            assert_eq!(item.path(), root.join(name));
            assert_eq!(item.kind, kind);
            assert_eq!(
                item.bytes,
                if detail == Detail::Basic { None } else { bytes }
            );
        }
    }
    Ok(())
}

#[test]
fn stops_on_drop_and_can_resume_between_batches() -> io::Result<()> {
    let dir = TestDir::new()?;
    for i in 0..5 {
        fs::write(dir.0.join(i.to_string()), b"x")?;
    }
    let mut seen = 0;
    let mut it = scan_filtered(&dir.0, Detail::Basic, |_, _| {
        seen += 1;
        true
    })?;
    let first = it.next().unwrap()?;
    drop(it);
    assert_eq!(seen, 1);
    assert!(first.path().exists());
    let mut it = scan(&dir.0, Detail::Basic)?;
    assert_eq!(it.by_ref().take(2).collect::<Result<Vec<_>, _>>()?.len(), 2);
    assert_eq!(it.collect::<Result<Vec<_>, _>>()?.len(), 3);
    Ok(())
}

#[test]
fn filters_by_name_and_type() -> io::Result<()> {
    let dir = TestDir::new()?;
    fs::create_dir(dir.0.join("folder"))?;
    fs::write(dir.0.join("skip"), b"")?;
    fs::write(dir.0.join("keep"), b"abc")?;
    let items = scan_filtered(&dir.0, Detail::Sizes, |name, kind| {
        kind == Kind::File && name != "skip"
    })?
    .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].bytes, Some(3));
    Ok(())
}
