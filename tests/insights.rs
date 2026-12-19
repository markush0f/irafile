#![cfg(windows)]
use irafiles::{Index, insights::*};
use std::{fs, io, path::PathBuf};

#[test]
fn reports_verify_content_and_keep_conflicts_untouched() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let a = folder.path().join("a");
    let b = folder.path().join("b");
    fs::create_dir_all(a.join("nested"))?;
    fs::create_dir(&b)?;
    for (name, data) in [("one", "abc"), ("two", "def"), ("nested/three", "abc")] {
        fs::write(a.join(name), data)?;
    }
    fs::write(b.join("one"), "xyz")?;
    let index = Index::build(&a)?;
    let groups = duplicates(&index)?;
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].len(), 2);
    assert!(groups[0].contains(&a.join("nested/three")));
    assert_eq!(usage(&index)?.iter().map(|x| x.1).sum::<u64>(), 9);
    assert_eq!(missing(&a, &b)?, [a.join("two")]);
    assert_eq!(conflicts(&a, &b)?, [PathBuf::from("one")]);
    assert_eq!(fs::read(b.join("one"))?, b"xyz");
    Ok(())
}

#[test]
fn sync_preserves_structure_empty_dirs_and_conflicts() -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let a = folder.path().join("a");
    let b = folder.path().join("b");
    fs::create_dir_all(a.join("nested/empty"))?;
    fs::create_dir_all(b.join("nested"))?;
    fs::write(a.join("nested/data"), b"new")?;
    fs::write(a.join("nested/old"), b"conflict")?;
    fs::write(b.join("nested/old"), b"keep")?;
    assert!(sync_missing(&a, &a.join("nested")).is_err());
    assert!(sync_destination(&a, &b, &a.join("../escape")).is_err());
    let paths = sync_missing(&a, &b)?;
    assert_eq!(paths, [a.join("nested/data")]);
    for path in paths {
        let dest = sync_destination(&a, &b, &path)?;
        irafiles::operations::copy_verified(&path, &dest, |_, _| false)?;
    }
    assert!(sync_missing(&a, &b)?.is_empty());
    assert!(b.join("nested/empty").is_dir());
    assert_eq!(fs::read(b.join("nested/data"))?, b"new");
    assert_eq!(fs::read(b.join("nested/old"))?, b"keep");
    Ok(())
}

#[test]
#[ignore = "Requires SMB access to the local temporary directory via localhost C$"]
fn smb_loopback_sync() -> io::Result<()> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_REMOTE_PROTOCOL_INFO, FileRemoteProtocolInfo, GetFileInformationByHandleEx,
    };
    let sandbox = tempfile::tempdir()?;
    let local = sandbox.path().join("local");
    let remote = sandbox.path().join("remote");
    let unc = PathBuf::from(r"\\localhost\C$").join(
        remote
            .strip_prefix(r"C:\")
            .map_err(|_| io::ErrorKind::Unsupported)?,
    );
    fs::create_dir_all(local.join("nested/empty"))?;
    fs::create_dir(&remote)?;
    fs::write(remote.join("conflict"), b"keep")?;
    fs::write(local.join("conflict"), b"skip")?;
    let file = fs::File::open(unc.join("conflict"))?;
    #[repr(align(8))]
    struct Aligned(FILE_REMOTE_PROTOCOL_INFO);
    let mut output = Aligned(FILE_REMOTE_PROTOCOL_INFO::default());
    let info = &mut output.0;
    // SAFETY: the live file and sized output buffer span this synchronous call.
    if unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileRemoteProtocolInfo,
            (info as *mut FILE_REMOTE_PROTOCOL_INFO).cast(),
            size_of::<FILE_REMOTE_PROTOCOL_INFO>() as u32,
        )
    } == 0
    {
        return Err(io::Error::other(format!(
            "Protocol query: {}",
            io::Error::last_os_error()
        )));
    }
    eprintln!(
        "Remote provider {:#x}, version {}.{}.{}",
        info.Protocol, info.ProtocolMajorVersion, info.ProtocolMinorVersion, info.ProtocolRevision
    );
    assert_eq!(info.Protocol, 0x20000, "Expected WNNC_NET_LANMAN");
    drop(file);
    let data: Vec<u8> = (0..700_003).map(|i| (i % 251) as u8).collect();
    fs::write(local.join("nested/data"), &data)?;
    let transfer = |from: &std::path::Path, to: &std::path::Path| -> io::Result<()> {
        let files = sync_missing(from, to)?;
        assert_eq!(files.len(), 1);
        for src in files {
            let dst = sync_destination(from, to, &src)?;
            irafiles::operations::copy_resumable(&src, &dst, None, |_| Ok(()), |_, _, _| false)?;
        }
        assert!(sync_missing(from, to)?.is_empty());
        Ok(())
    };
    transfer(&local, &unc)?;
    assert_eq!(fs::read(remote.join("nested/data"))?, data);
    assert!(remote.join("nested/empty").is_dir());
    assert_eq!(fs::read(remote.join("conflict"))?, b"keep");
    fs::write(remote.join("return"), &data)?;
    transfer(&unc, &local)?;
    assert_eq!(fs::read(local.join("return"))?, data);
    assert_eq!(fs::read(local.join("conflict"))?, b"skip");
    sandbox.close()
}
