#![cfg(windows)]
mod common;
#[path = "../benches/common/nt.rs"]
mod nt;
use common::TestDir;
use std::{fs, io};

#[test]
fn unpaired_utf16_is_not_replaced_in_the_public_api() -> io::Result<()> {
    use irafiles::{Backend, Detail, scan_with};
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};
    let dir = TestDir::new()?;
    let name = OsString::from_wide(&[97, 0xd800, 98]);
    fs::write(dir.0.join(&name), b"native")?;
    for backend in [Backend::Standard, Backend::Native, Backend::Auto] {
        let item = scan_with(&dir.0, Detail::Sizes, backend)?.next().unwrap()?;
        assert_eq!(item.name, name);
        assert_eq!(item.bytes, Some(6));
    }
    Ok(())
}

#[test]
fn batches_handle_empty_missing_and_early_stop() -> io::Result<()> {
    let dir = TestDir::new()?;
    nt::walk(&dir.0, 4096, 65536, |_| {
        panic!("Empty directory yielded an entry")
    })?;
    assert_eq!(
        nt::walk(&dir.0.join("missing"), 4096, 4096, |_| true)
            .unwrap_err()
            .kind(),
        io::ErrorKind::NotFound
    );
    assert_eq!(
        nt::walk(&dir.0, 1, 4096, |_| true).unwrap_err().kind(),
        io::ErrorKind::InvalidInput
    );
    for i in 0..150 {
        fs::write(dir.0.join(format!("entry-{i}")), b"file")?;
    }
    let mut count = 0;
    nt::walk(&dir.0, 4096, 65536, |_| {
        count += 1;
        false
    })?;
    assert_eq!(count, 1);
    let mut all = Vec::new();
    nt::walk(&dir.0, 4096, 65536, |entry| {
        all.push(entry);
        true
    })?;
    for n in [0, 1, 2, 4] {
        let mut converted = Vec::new();
        nt::experimental(&dir.0, n, |e| {
            converted.push(e);
            true
        })?;
        assert_eq!(converted, all);
        nt::experimental(&dir.0, n, |_| false)?;
    }
    assert_eq!(all.len(), 150);
    assert!(all.iter().all(|e| e.2 == Some(4)));
    Ok(())
}

#[test]
fn public_readers_agree_on_deep_paths_unicode_and_filtering() -> io::Result<()> {
    use irafiles::{Backend, Detail, Kind, list_with, scan_filtered_with, scan_with};
    let dir = TestDir::new()?;
    let root = (0..12).fold(dir.0.clone(), |path, _| {
        path.join("nested-directory-segment")
    });
    fs::create_dir_all(&root)?;
    assert!(root.as_os_str().len() > 260);
    let native_name = format!("{}-\u{6771}\u{4eac}-\u{1f4c1}.txt", "x".repeat(215));
    fs::write(root.join(&native_name), b"content")?;
    fs::create_dir(root.join("folder"))?;
    for i in 0..250 {
        fs::write(root.join(format!("file-{i}")), b"")?;
    }
    let reference = list_with(&root, Backend::Standard)?;
    for reader in [Backend::Native, Backend::Auto] {
        let entries = list_with(&root, reader)?;
        assert_eq!(entries.len(), 252);
        for (a, b) in reference.iter().zip(&entries) {
            assert_eq!(
                (a.path.as_os_str(), a.kind, a.bytes),
                (b.path.as_os_str(), b.kind, b.bytes)
            );
        }
        let matches = scan_filtered_with(&root, Detail::Sizes, reader, |name, kind| {
            kind == Kind::File && name == native_name.as_str()
        })?
        .collect::<Result<Vec<_>, _>>()?;
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].bytes, Some(7));
        assert_eq!(matches[0].path(), root.join(&native_name));
        let basic = scan_with(&root, Detail::Basic, reader)?.collect::<Result<Vec<_>, _>>()?;
        assert_eq!(basic.len(), 252);
        assert!(basic.iter().all(|e| e.bytes.is_none()));
        assert!(scan_with(&root.join(&native_name), Detail::Basic, reader).is_err());
    }
    Ok(())
}
