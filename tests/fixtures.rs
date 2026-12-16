#[path = "../benches/common/fixtures.rs"]
mod fixtures;

use fixtures::{Fixture, name};
use std::{fs, io};

#[test]
fn temporary_data_is_removed_on_drop() -> io::Result<()> {
    let data = Fixture::new(12)?;
    let root = data.root.clone();
    assert!(root.join(name(0)).is_dir());
    assert_eq!(fs::read(root.join(name(1)))?, b"abc");
    assert!(fs::read(root.join(name(2)))?.is_empty());
    drop(data);
    assert!(!root.try_exists()?);
    Ok(())
}

#[test]
fn cleanup_preserves_unexpected_files() -> io::Result<()> {
    let mut data = Fixture::new(3)?;
    let extra = data.root.join("extra");
    fs::write(&extra, b"keep")?;
    assert!(data.clean().is_err());
    assert_eq!(fs::read(&extra)?, b"keep");
    fs::remove_file(extra)?;
    data.clean()
}
