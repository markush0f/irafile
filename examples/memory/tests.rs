use super::*;

#[test]
fn empty_folder_preserves_root() {
    let source = Folder::sample(PathBuf::from("base"), 0);
    let compact = source.compact();
    assert_eq!(compact.root, source.root);
    assert!(compact.full().is_empty());
}

#[test]
fn reconstructed_entries_preserve_names_types_and_sizes() {
    let root = PathBuf::from("sublevel/".repeat(24)).join("a\u{f1}o");
    let cases = [
        ("\u{6771}\u{4eac}", Kind::Directory, None),
        ("empty.txt", Kind::File, Some(0)),
        ("\u{1f4c1}.bin", Kind::File, Some(u64::from(u32::MAX) + 1)),
        ("link", Kind::Symlink, None),
        ("other", Kind::Other, None),
    ];
    let source = Folder {
        root: root.clone(),
        items: cases
            .iter()
            .map(|(name, kind, bytes)| Named {
                name: name.into(),
                kind: copy_kind(kind),
                bytes: *bytes,
            })
            .collect(),
    };
    let entries = source.compact().full();
    assert_eq!(entries.len(), cases.len());
    for (entry, (name, kind, bytes)) in entries.iter().zip(cases) {
        assert_eq!(entry.path, root.join(name));
        assert_eq!(entry.kind, kind);
        assert_eq!(entry.bytes, bytes);
    }
}
