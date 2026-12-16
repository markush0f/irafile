use std::fmt::Write;
use std::io;

// CPU del proceso en intervalos de 100 ns. La resolución efectiva de Windows
// puede ser mucho más gruesa, por eso acumulamos una serie completa.
#[cfg(all(windows, not(feature = "profile-memory")))]
fn cpu() -> io::Result<u64> {
    use std::ffi::c_void;
    #[repr(C)]
    #[derive(Default)]
    struct FileTime {
        low: u32,
        high: u32,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut c_void;
        fn GetProcessTimes(
            process: *mut c_void,
            create: *mut FileTime,
            exit: *mut FileTime,
            kernel: *mut FileTime,
            user: *mut FileTime,
        ) -> i32;
    }
    let [mut start, mut end, mut kernel, mut user] = Default::default();
    // SAFETY: el pseudohandle corresponde al proceso actual y las cuatro
    // salidas FILETIME apuntan a estructuras distintas con representación C.
    if unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut start,
            &mut end,
            &mut kernel,
            &mut user,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let ticks = |v: FileTime| (u64::from(v.high) << 32) | u64::from(v.low);
    Ok(ticks(kernel) + ticks(user))
}

#[cfg(not(feature = "profile-memory"))]
pub fn measure<T>(
    csv: &mut String,
    label: &str,
    n: usize,
    mut work: impl FnMut() -> io::Result<T>,
) -> io::Result<()> {
    use std::{hint::black_box, time::Instant};
    drop(black_box(work()?));
    let mut times = [0u128; 31];
    #[cfg(windows)]
    let start_cpu = cpu()?;
    for sample in &mut times {
        let start = Instant::now();
        let value = black_box(work()?);
        *sample = start.elapsed().as_nanos();
        drop(value);
    }
    #[cfg(windows)]
    let cpu_ns = ((cpu()? - start_cpu) * 100).to_string();
    #[cfg(not(windows))]
    let cpu_ns = "";
    let stats = crate::analysis::summary(&mut times);
    let rate = if label == "first" || n == 0 || times[15] == 0 {
        String::new()
    } else {
        (n as u128 * 1_000_000_000 / times[15]).to_string()
    };
    writeln!(
        csv,
        "{label},{n},{},{},{rate},{cpu_ns},{stats}",
        times[15], times[29]
    )
    .unwrap();
    Ok(())
}

#[cfg(feature = "profile-memory")]
pub fn measure<T>(
    csv: &mut String,
    label: &str,
    n: usize,
    mut work: impl FnMut() -> io::Result<T>,
) -> io::Result<()> {
    drop(work()?);
    let mut result = Ok(());
    let (calls, retained, peak) = crate::counter::profile(|| match work() {
        Ok(value) => Some(value),
        Err(e) => {
            result = Err(e);
            None
        }
    });
    result?;
    writeln!(csv, "{label},{n},{calls},{retained},{peak}").unwrap();
    Ok(())
}
