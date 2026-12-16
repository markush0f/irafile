use crate::counter;
use irafiles::operations::copy_verified;
use std::{fmt::Write, fs, io, time::Instant};

pub fn run(full: bool) -> io::Result<String> {
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("source");
    let destination = dir.path().join("destination");
    let mut csv = String::from("case,bytes,median_ns,p95_ns,calls,peak_bytes\n");
    let sizes: &[usize] = if full {
        &[0, 1, 4096, 65536, 262144, 1048577]
    } else {
        &[0, 4096]
    };
    for &size in sizes {
        let data: Vec<_> = (0..size).map(|i| (i % 251) as u8).collect();
        fs::write(&source, &data)?;
        let run = || copy_verified(&source, &destination, |_, _| false);
        let verify = || -> io::Result<()> {
            assert_eq!(fs::read(&destination)?, data);
            fs::remove_file(&destination)
        };
        let mut samples = [0u128; 31];
        for round in 0..32 {
            let start = Instant::now();
            let bytes = run()?;
            let elapsed = start.elapsed().as_nanos();
            assert_eq!(bytes, size as u64);
            verify()?;
            if round > 0 {
                samples[round - 1] = elapsed;
            }
        }
        let (calls, _, peak) = counter::profile(|| run().unwrap());
        verify()?;
        samples.sort_unstable();
        writeln!(
            csv,
            "copy,{size},{},{},{calls},{peak}",
            samples[15], samples[29]
        )
        .unwrap();
    }
    Ok(csv)
}
