#![cfg(windows)]
mod common;
use common::TestDir;
use irafiles::{Backend, Detail, scan_with};
use std::{fs, io, path::Path, process::Command};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessHandleCount};

fn handles() -> io::Result<u32> {
    let mut count = 0;
    // SAFETY: the process pseudo-handle is valid and count is writable.
    if unsafe { GetProcessHandleCount(GetCurrentProcess(), &mut count) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(count)
}

fn deny_list(path: &Path) -> io::Result<()> {
    // Limit the non-inheritable denial to directory listing on this new empty folder.
    let output = Command::new("icacls")
        .arg(path)
        .args(["/deny", "*S-1-1-0:(RD)"])
        .output()?;
    assert!(output.status.success(), "{output:?}");
    let results = [Backend::Standard, Backend::Native, Backend::Auto].map(|reader| {
        scan_with(path, Detail::Basic, reader)
            .err()
            .map(|e| e.kind())
    });
    let parent = path.parent().unwrap();
    let strict = irafiles::Index::build(parent);
    let partial = irafiles::Index::accessible(parent);
    let restored = Command::new("icacls")
        .arg(path)
        .args(["/remove:d", "*S-1-1-0"])
        .output()?;
    assert!(restored.status.success(), "{restored:?}");
    assert_eq!(results, [Some(io::ErrorKind::PermissionDenied); 3]);
    assert_eq!(strict.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    let partial = partial?;
    assert_eq!(partial.skipped().len(), 1);
    assert_eq!(partial.skipped()[0].0, path);
    Ok(())
}

// Keep the handle count test alone in this process.
#[test]
fn windows_scan_contract() -> io::Result<()> {
    let dir = TestDir::new()?;
    let restricted = dir.0.join("restricted");
    fs::create_dir(&restricted)?;
    deny_list(&restricted)?;
    fs::write(dir.0.join("file"), b"")?;
    let before = handles()?;
    for backend in [Backend::Standard, Backend::Native, Backend::Auto] {
        for _ in 0..128 {
            let mut it = scan_with(&dir.0, Detail::Basic, backend)?;
            assert!(it.next().transpose()?.is_some());
            assert!(handles()? > before);
        }
        assert_eq!(handles()?, before);
        let mut checks = 0;
        let mut filtered = irafiles::scan_until(
            &dir.0,
            Detail::Basic,
            backend,
            |_, _| false,
            || {
                checks += 1;
                checks > 1
            },
        )?;
        assert_eq!(
            filtered.next().unwrap().unwrap_err().source.kind(),
            io::ErrorKind::Interrupted
        );
        assert_eq!(handles()?, before);
        assert!(filtered.next().is_none());
    }
    Ok(())
}
