#![cfg(windows)]
mod common;
#[path = "../benches/common/nt.rs"]
mod nt;
use common::TestDir;
use std::{fs, io};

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
    assert_eq!(all.len(), 150);
    assert!(all.iter().all(|e| e.2 == Some(4)));
    Ok(())
}
