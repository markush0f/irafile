#![cfg(windows)]
mod common;
use irafiles::{Engine, Location};
use std::{io, time::Duration};

fn chunk(tag: &[u8; 4], data: &[u8]) -> Vec<u8> {
    [tag.as_slice(), &(data.len() as u32).to_le_bytes(), data].concat()
}
fn words(values: &[u32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

// Tiny uncompressed 24-bit AVI with 30 independently decodable frames.
fn clip() -> Vec<u8> {
    let bytes = 64 * 64 * 3;
    let header = chunk(
        b"avih",
        &words(&[
            100000,
            bytes * 10,
            0,
            16,
            30,
            0,
            1,
            bytes,
            64,
            64,
            0,
            0,
            0,
            0,
        ]),
    );
    let stream = chunk(
        b"strh",
        &[
            b"vidsDIB ".as_slice(),
            &words(&[
                0,
                0,
                0,
                1,
                10,
                0,
                30,
                bytes,
                u32::MAX,
                0,
                0,
                64 | (64 << 16),
            ]),
        ]
        .concat(),
    );
    let format = chunk(
        b"strf",
        &words(&[40, 64, 64, 1 | (24 << 16), 0, bytes, 0, 0, 0, 0]),
    );
    let streams = chunk(b"LIST", &[b"strl".as_slice(), &stream, &format].concat());
    let headers = chunk(b"LIST", &[b"hdrl".as_slice(), &header, &streams].concat());
    let mut frames = b"movi".to_vec();
    let mut index = Vec::new();
    for i in 0..30 {
        index.extend_from_slice(b"00db");
        index.extend(words(&[16, frames.len() as u32, bytes]));
        frames.extend(chunk(b"00db", &[20, 180, i * 6].repeat(64 * 64)));
    }
    chunk(
        b"RIFF",
        &[
            b"AVI ".as_slice(),
            &headers,
            &chunk(b"LIST", &frames),
            &chunk(b"idx1", &index),
        ]
        .concat(),
    )
}

#[test]
#[ignore = "Requires a Windows AVI thumbnail provider"]
fn video_thumbnail() -> io::Result<()> {
    let dir = common::TestDir::new()?;
    let path = dir.0.join("video.avi");
    std::fs::write(&path, clip())?;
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
