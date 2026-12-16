mod common;
use common::TestDir;
use irafiles::{Kind, list};
use std::{fs, io};

#[test]
fn directory_only_and_mixed_listings_use_the_same_order() -> io::Result<()> {
    let dir = TestDir::new()?;
    for name in ["z", "B", "a", "m"] {
        fs::create_dir(dir.0.join(name))?;
    }
    let expected = ["B", "a", "m", "z"].map(|s| dir.0.join(s));
    let directories = list(&dir.0)?;
    assert_eq!(directories.len(), expected.len());
    for (entry, path) in directories.iter().zip(&expected) {
        assert_eq!(&entry.path, path);
        assert_eq!(entry.kind, Kind::Directory);
    }
    fs::write(dir.0.join("0"), b"")?;
    let mixed = list(&dir.0)?;
    assert_eq!(mixed.len(), expected.len() + 1);
    for (entry, path) in mixed.iter().zip(&expected) {
        assert_eq!(&entry.path, path);
    }
    assert_eq!(mixed.last().unwrap().kind, Kind::File);
    Ok(())
}

#[test]
fn expanded_paths_match_native_join_for_different_root_forms() -> io::Result<()> {
    let dir = TestDir::new()?;
    let name = "child.txt";
    fs::write(dir.0.join(name), b"")?;
    for root in [dir.0.join("."), dir.0.join(""), fs::canonicalize(&dir.0)?] {
        let entries = list(&root)?;
        assert_eq!(entries[0].path.as_os_str(), root.join(name).as_os_str());
    }
    Ok(())
}

#[test]
fn native_name_order_matches_full_path_order() -> io::Result<()> {
    let dir = TestDir::new()?;
    let root = dir.0.join("nested").join(".");
    fs::create_dir(dir.0.join("nested"))?;
    for name in [
        "file-2",
        "file-10",
        ".hidden",
        "A",
        "a.txt",
        "a-b",
        "a.b",
        "\u{e000}",
        "\u{1f4c1}",
    ] {
        fs::write(root.join(name), b"")?;
    }
    let mut expected = fs::read_dir(&root)?
        .map(|item| item.map(|entry| entry.path()))
        .collect::<io::Result<Vec<_>>>()?;
    expected.sort_unstable();
    let actual: Vec<_> = list(&root)?.into_iter().map(|entry| entry.path).collect();
    assert_eq!(actual, expected);
    Ok(())
}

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
