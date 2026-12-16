mod common;
use common::TestDir;
use irafiles::{Kind, list};
use std::{fs, io};

#[test]
fn empty_directory_returns_no_entries() -> io::Result<()> {
    let dir = TestDir::new()?;
    assert!(list(&dir.0)?.is_empty());
    Ok(())
}

#[test]
fn missing_directory_returns_not_found() -> io::Result<()> {
    let dir = TestDir::new()?;
    assert_eq!(
        list(dir.0.join("missing")).unwrap_err().kind(),
        io::ErrorKind::NotFound
    );
    Ok(())
}

#[test]
fn regular_file_cannot_be_listed_as_directory() -> io::Result<()> {
    let dir = TestDir::new()?;
    let path = dir.0.join("file");
    fs::write(&path, b"abc")?;
    assert!(list(path).is_err());
    Ok(())
}

#[test]
fn lists_only_direct_children_sorted_by_kind_then_path() -> io::Result<()> {
    let dir = TestDir::new()?;
    let root = &dir.0;
    fs::create_dir(root.join("z"))?;
    fs::create_dir(root.join("y"))?;
    fs::write(root.join("z/inside"), b"")?;
    fs::write(root.join("b"), b"")?;
    fs::write(root.join("a"), b"abc")?;
    let entries = list(root)?;
    let expected = [
        ("y", Kind::Directory, None),
        ("z", Kind::Directory, None),
        ("a", Kind::File, Some(3)),
        ("b", Kind::File, Some(0)),
    ];
    assert_eq!(entries.len(), expected.len());
    for (entry, (name, kind, bytes)) in entries.iter().zip(expected) {
        assert_eq!(entry.path, root.join(name));
        assert_eq!(entry.kind, kind);
        assert_eq!(entry.bytes, bytes);
    }
    Ok(())
}

#[test]
fn preserves_unicode_paths_and_counts_bytes() -> io::Result<()> {
    let dir = TestDir::new()?;
    let root = dir.0.join("a\u{f1}o 2026");
    fs::create_dir(&root)?;
    let path = root.join("\u{6771}\u{4eac} \u{1f4c1}.txt");
    fs::write(&path, "\u{f1}")?;
    let entries = list(&root)?;
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].path, path);
    assert_eq!(entries[0].bytes, Some(2));
    Ok(())
}
