#![cfg(windows)]
use irafiles::ntfs::{Volume, file_stamp};
use std::{fs, io};

#[test]
#[ignore = "Requires NTFS with a running change journal"]
fn file_stamps_survive_links_and_renames() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let original = dir.path().join("original");
    let alias = dir.path().join("alias");
    let renamed = dir.path().join("renamed");
    fs::write(&original, b"before")?;
    let initial = file_stamp(&original)?;
    fs::hard_link(&original, &alias)?;
    fs::rename(&original, &renamed)?;
    fs::write(&renamed, b"updated")?;
    let current = file_stamp(&alias)?;
    assert_eq!(current.reference, initial.reference);
    assert_eq!(current, file_stamp(&renamed)?);
    assert!(current.usn > initial.usn);
    assert_eq!(
        file_stamp(&original).unwrap_err().kind(),
        io::ErrorKind::NotFound
    );
    Ok(())
}

#[test]
#[ignore = "Requires an explicitly selected disposable NTFS drive with readable journal and MFT"]
fn journal_and_mft_match_owned_fixture() -> io::Result<()> {
    let drive = std::env::var("IRAFILES_TEST_DRIVE").unwrap_or_default();
    if drive.len() != 1 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let volume = Volume::open(drive.chars().next().unwrap())?;
    let dir = tempfile::tempdir_in(format!("{drive}:/"))?;
    let parent = file_stamp(dir.path())?.reference;
    let mut cursor = volume.checkpoint()?;
    let original = dir.path().join("original");
    let alias = dir.path().join("alias");
    let renamed = dir.path().join("renamed");
    fs::write(&original, b"content")?;
    fs::rename(&original, &renamed)?;
    fs::hard_link(&renamed, &alias)?;
    let id = file_stamp(&alias)?.reference;
    let end = volume.checkpoint()?;
    assert_eq!(cursor.journal, end.journal);
    let mut reasons = 0;
    for _ in 0..256 {
        if cursor.next >= end.next {
            break;
        }
        let page = volume.changes(cursor)?;
        assert!(page.next.next > cursor.next);
        for row in page.records {
            if row.parent == parent && row.file == id {
                reasons |= row.reason;
            }
        }
        cursor = page.next;
    }
    assert!(cursor.next >= end.next);
    // Create, rename old and new names, hard link change.
    for mask in [0x100, 0x1000, 0x2000, 0x10000] {
        assert_ne!(reasons & mask, 0);
    }
    let page = volume
        .enumerate(id & 0x0000_ffff_ffff_ffff)?
        .expect("missing MFT page");
    assert!(
        page.records
            .iter()
            .any(|r| r.file == id && r.parent == parent)
    );
    assert_eq!(irafiles::Index::build(dir.path())?.len(), 2);
    Ok(())
}
