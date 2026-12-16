use crate::fixtures::Fixture;
use irafiles::{Engine, Location};
use std::{
    fmt::Write as _,
    io::{self, BufRead, Write},
    path::PathBuf,
    process::{Command, Stdio},
    sync::Arc,
    time::{Duration, Instant},
};
use windows_sys::Win32::System::{
    ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX},
    Threading::GetCurrentProcess,
};

const PHASES: [&str; 5] = ["base", "first", "one_view", "shared_32", "with_index"];
fn sample() -> io::Result<[usize; 2]> {
    let mut stats = PROCESS_MEMORY_COUNTERS_EX::default();
    let size = std::mem::size_of_val(&stats) as u32;
    // SAFETY: The current process pseudo-handle is valid. The extended
    // structure includes the common prefix and its full size is supplied.
    if unsafe { GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut stats).cast(), size) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok([stats.WorkingSetSize, stats.PrivateUsage])
}

// Each child starts with a fresh heap and only reads the parent's fixture.
pub fn child() -> io::Result<()> {
    let mut args = std::env::args_os().skip(2);
    let root = PathBuf::from(args.next().ok_or(io::ErrorKind::InvalidInput)?);
    let n: usize = args
        .next()
        .and_then(|v| v.to_str()?.parse().ok())
        .ok_or(io::ErrorKind::InvalidInput)?;
    let base = sample()?;
    let timeout = Duration::from_secs(30);
    let engine = Engine::new(32 << 20, timeout)?;
    let first = engine
        .first(root.clone(), Location::Local, 1)?
        .wait(timeout)?;
    assert_eq!(first.len(), 1);
    println!("ready");
    io::stdout().flush()?;
    let initial = sample()?;
    let view = engine.open(root.clone(), Location::Local)?.wait(timeout)?;
    assert_eq!(view.entries().len(), n);
    let one = sample()?;
    let mut views = Vec::with_capacity(31);
    for _ in 1..32 {
        let other = engine.open(root.clone(), Location::Local)?.wait(timeout)?;
        assert!(Arc::ptr_eq(&view, &other));
        views.push(other);
    }
    let many = sample()?;
    let index = engine
        .index(root, None, Location::Local, true)?
        .wait(timeout)?;
    assert_eq!(index.len(), n);
    let indexed = sample()?;
    std::hint::black_box((&first, &view, &views, &index));
    for [resident, private] in [base, initial, one, many, indexed] {
        println!("{resident} {private}");
    }
    Ok(())
}

pub fn run(full: bool) -> io::Result<String> {
    let n = if full { 10000 } else { 100 };
    let mut fixture = Fixture::new(n)?;
    let mut samples = [[0u128; 31]; 11];
    let exe = std::env::current_exe()?;
    for round in 0..32 {
        let mut cmd = Command::new(&exe);
        cmd.arg("--resident-child")
            .arg(&fixture.root)
            .arg(n.to_string())
            .stdout(Stdio::piped());
        let start = Instant::now();
        let mut child = cmd.spawn()?;
        let mut lines = io::BufReader::new(child.stdout.take().unwrap()).lines();
        let ready = lines.next().transpose();
        let elapsed = start.elapsed().as_nanos();
        let output = lines.collect::<io::Result<Vec<_>>>();
        if !child.wait()?.success() || ready?.as_deref() != Some("ready") {
            return Err(io::Error::other("Memory probe failed"));
        }
        let output = output?;
        if output.len() != PHASES.len() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if round == 0 {
            continue;
        }
        samples[0][round - 1] = elapsed;
        for (i, line) in output.iter().enumerate() {
            let (left, right) = line.split_once(' ').ok_or(io::ErrorKind::InvalidData)?;
            for (j, value) in [left, right].iter().enumerate() {
                samples[1 + 2 * i + j][round - 1] =
                    value.parse().map_err(|_| io::ErrorKind::InvalidData)?;
            }
        }
    }
    fixture.clean()?;
    let mut out = String::from("case,n,unit,median,p95\n");
    for (i, values) in samples.iter_mut().enumerate() {
        values.sort_unstable();
        let (label, unit) = if i == 0 {
            ("process_first".to_owned(), "ns")
        } else {
            let metric = if i % 2 == 1 { "resident" } else { "private" };
            (format!("{}_{metric}", PHASES[(i - 1) / 2]), "bytes")
        };
        writeln!(out, "{label},{n},{unit},{},{}", values[15], values[29]).unwrap();
    }
    Ok(out)
}
