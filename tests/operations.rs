#![cfg(windows)]
mod common;
use common::TestDir;
use irafiles::operations::*;
use std::{ffi::OsStr, fs, io};

#[test]
fn copy_checks_empty_and_boundary_sized_files() -> io::Result<()> {
    let dir = TestDir::new()?;
    let src = dir.0.join("original");
    let dst = dir.0.join("copy");
    for len in [0, 1, 4096, 262143, 262144, 262145] {
        let data: Vec<_> = (0..len).map(|i| (i % 251) as u8).collect();
        fs::write(&src, &data)?;
        let mut at_end = 0;
        let result = copy_verified(&src, &dst, |done, total| {
            if done == total {
                at_end += 1;
            }
            at_end == 2
        });
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::Interrupted);
        assert_eq!(fs::read_dir(&dir.0)?.count(), 1);
        assert_eq!(copy_verified(&src, &dst, |_, _| false)?, len as u64);
        assert_eq!(fs::read(&dst)?, data);
        fs::remove_file(&dst)?;
    }
    Ok(())
}

#[test]
fn panic_during_verification_cleans_only_owned_staging_file() -> io::Result<()> {
    let dir = TestDir::new()?;
    let src = dir.0.join("source");
    let dst = dir
        .0
        .join(format!(".irafiles-{}-0.tmp", std::process::id()));
    let sentinel = dir.0.join(".irafiles-other.tmp");
    fs::write(&sentinel, b"keep")?;
    fs::write(&src, b"content")?;
    let mut at_end = 0;
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        copy_verified(&src, &dst, |done, total| {
            assert!(!dst.exists());
            if done == total {
                at_end += 1;
                assert!(at_end < 2, "Simulated interruption during verification");
            }
            false
        })
    }));
    assert!(result.is_err());
    assert_eq!(at_end, 2);
    assert_eq!(fs::read(&sentinel)?, b"keep");
    assert_eq!(fs::read(&src)?, b"content");
    assert_eq!(fs::read_dir(&dir.0)?.count(), 2);
    Ok(())
}

#[test]
fn copy_cancel_verify_and_conflict() -> io::Result<()> {
    let dir = TestDir::new()?;
    let src = dir.0.join("original");
    let dst = dir.0.join("copy");
    let data = vec![43; 600001];
    fs::write(&src, &data)?;
    for cancel_at in [0, 1, 600001] {
        assert_eq!(
            copy_verified(&src, &dst, |done, _| done >= cancel_at)
                .unwrap_err()
                .kind(),
            io::ErrorKind::Interrupted
        );
        assert_eq!(fs::read_dir(&dir.0)?.count(), 1);
    }
    assert_eq!(copy_verified(&src, &dst, |_, _| false)?, data.len() as u64);
    assert_eq!(fs::read(&dst)?, data);
    assert_eq!(
        copy_verified(&src, &dst, |_, _| false).unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    delete(&dst)?;
    fs::write(&src, [])?;
    assert_eq!(copy_verified(&src, &dst, |_, _| false)?, 0);
    Ok(())
}

#[test]
fn destination_created_mid_copy_is_preserved() -> io::Result<()> {
    let dir = TestDir::new()?;
    let src = dir.0.join("original");
    let dst = dir.0.join("new");
    fs::write(&src, b"content")?;
    let mut created = false;
    assert!(
        copy_verified(&src, &dst, |done, _| {
            if done > 0 && !created {
                fs::write(&dst, b"other").unwrap();
                created = true;
            }
            false
        })
        .is_err()
    );
    assert_eq!(fs::read(&dst)?, b"other");
    assert_eq!(fs::read(&src)?, b"content");
    assert_eq!(fs::read_dir(&dir.0)?.count(), 2);
    Ok(())
}

#[test]
fn rename_move_recover_and_delete_without_replacement() -> io::Result<()> {
    let dir = TestDir::new()?;
    let src = dir.0.join("old");
    let dst = dir.0.join("new");
    let folder = dir.0.join("recovery");
    let saved = folder.join("saved");
    fs::create_dir(&folder)?;
    fs::write(&src, b"unique")?;
    assert!(delete(&src.join(".")).is_err());
    for bad in ["..", "../other", "data:stream", "a/b", "a.", ""] {
        assert!(rename(&src, OsStr::new(bad)).is_err());
    }
    rename(&src, OsStr::new("new"))?;
    assert!(!src.exists());
    fs::write(&src, b"other")?;
    assert!(move_entry(&dst, &src).is_err());
    assert_eq!(fs::read(&src)?, b"other");
    move_entry(&dst, &saved)?;
    assert!(delete(&folder).is_err());
    move_entry(&saved, &dst)?;
    assert_eq!(fs::read(&dst)?, b"unique");
    delete(&folder)?;
    delete(&dst)?;
    assert!(!dst.exists());
    assert!(delete(&dst).is_err());
    Ok(())
}

#[test]
fn create_only_accepts_new_leaf_names() -> io::Result<()> {
    let dir = TestDir::new()?;
    for name in [
        "", ".", "..", "aux.txt", "COM1", "a:b", r"..\b", "a/b", "tail.", "x ",
    ] {
        assert!(create(&dir.0, OsStr::new(name), false).is_err());
    }
    let folder = create(&dir.0, OsStr::new("資料"), true)?;
    let file = create(&folder, OsStr::new("test.txt"), false)?;
    fs::write(&file, b"keep")?;
    assert!(create(&folder, OsStr::new("test.txt"), false).is_err());
    assert_eq!(fs::read(file)?, b"keep");
    Ok(())
}

#[test]
fn guarded_move_rejects_replaced_source_and_occupied_destination() -> io::Result<()> {
    let dir = TestDir::new()?;
    let src = dir.0.join("original");
    let dst = dir.0.join("moved");
    fs::write(&src, b"one")?;
    let id = identity(&src)?;
    move_if_unchanged(&src, &dst, id)?;
    fs::write(&src, b"two")?;
    assert!(move_if_unchanged(&src, &dir.0.join("third"), id).is_err());
    assert!(move_if_unchanged(&dst, &src, id).is_err());
    assert_eq!(fs::read(src)?, b"two");
    assert_eq!(fs::read(dst)?, b"one");
    Ok(())
}

#[test]
fn cancel_during_second_pass_removes_staging_file() -> io::Result<()> {
    let dir = TestDir::new()?;
    let src = dir.0.join("original");
    let dst = dir.0.join("copy");
    fs::write(&src, vec![7; 300_000])?;
    let error = copy_with_progress(&src, &dst, |phase, done, total| {
        phase == CopyPhase::Verify && done > 0 && done < total
    })
    .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Interrupted);
    assert_eq!(fs::read_dir(&dir.0)?.count(), 1);
    Ok(())
}

#[test]
fn resume_verifies_partial_before_appending() -> io::Result<()> {
    let dir = TestDir::new()?;
    let src = dir.0.join("src");
    let dst = dir.0.join("dst");
    let data = vec![3; 700_000];
    fs::write(&src, &data)?;
    let mut saved = None;
    let interrupted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = copy_resumable(
            &src,
            &dst,
            None,
            |r| {
                saved = Some(r.clone());
                Ok(())
            },
            |_, n, _| {
                assert!(n == 0, "simulate interruption");
                false
            },
        );
    }));
    assert!(interrupted.is_err());
    let saved = saved.unwrap();
    let prefix = fs::metadata(&saved.path)?.len();
    assert_eq!(prefix, 262144);
    assert!(!dst.exists());
    fs::write(&src, vec![4; 700_000])?;
    assert!(
        copy_resumable(
            &src,
            &dst,
            Some(&saved),
            |_| unreachable!(),
            |_, _, _| false
        )
        .is_err()
    );
    assert_eq!(fs::read(&saved.path)?, data[..prefix as usize]);
    fs::write(&src, &data)?;
    let mut first = None;
    copy_resumable(
        &src,
        &dst,
        Some(&saved),
        |_| unreachable!(),
        |phase, n, _| {
            if phase == CopyPhase::Copy {
                first.get_or_insert(n);
            }
            false
        },
    )?;
    assert_eq!(first, Some(prefix));
    assert_eq!(fs::read(dst)?, data);
    assert!(!saved.path.exists());
    Ok(())
}
