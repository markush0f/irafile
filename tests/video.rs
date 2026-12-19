#![cfg(windows)]
mod common;
use irafiles::{Engine, Location};
use std::{io, time::Duration};

#[path = "common/avi.rs"]
mod avi;

#[test]
#[ignore = "Requires a Windows AVI thumbnail provider"]
fn video_thumbnail() -> io::Result<()> {
    let dir = common::TestDir::new()?;
    let path = dir.0.join("video.avi");
    std::fs::write(&path, avi::clip())?;
    let timeout = Duration::from_secs(10);
    let engine = Engine::new(1 << 20, timeout)?;
    let first = engine
        .thumbnail(path.clone(), 64, Location::Local)?
        .wait(timeout)?;
    assert!(!first.bgra.is_empty());
    assert!(first.bgra.chunks_exact(4).any(|p| p[1] > 120 && p[0] < 80));
    let second = engine.thumbnail(path, 64, Location::Local)?.wait(timeout)?;
    assert!(std::sync::Arc::ptr_eq(&first, &second));
    Ok(())
}
