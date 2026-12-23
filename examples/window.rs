//! Compare startup on a synthetic folder. Capture only the child process window.
#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() -> std::io::Result<()> {
    bench::run()
}

#[cfg(windows)]
mod bench {
    use std::{
        io,
        os::windows::io::AsRawHandle,
        path::Path,
        process::{Child, Command},
        ptr,
        time::{Duration, Instant},
    };
    use windows_sys::Win32::{
        Foundation::{FILETIME, HWND, RECT},
        Graphics::Gdi::*,
        Storage::Xps::PrintWindow,
        System::{
            ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX},
            Threading::GetProcessTimes,
        },
        UI::WindowsAndMessaging::*,
    };

    struct Target {
        pid: u32,
        window: HWND,
    }
    unsafe extern "system" fn find(hwnd: HWND, data: isize) -> i32 {
        // SAFETY: EnumWindows runs synchronously with a pointer to a live Target.
        unsafe {
            let target = &mut *(data as *mut Target);
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            let mut rect = RECT::default();
            if pid == target.pid
                && IsWindowVisible(hwnd) != 0
                && GetClientRect(hwnd, &mut rect) != 0
                && rect.right > 600
                && rect.bottom > 400
            {
                target.window = hwnd;
                return 0;
            }
        }
        1
    }

    struct Process(Child);
    impl Drop for Process {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    fn capture(hwnd: HWND) -> io::Result<Vec<u32>> {
        // SAFETY: the owned memory DC and top-down 32-bit bitmap share one
        // scope. Copy a central strip after flushing, then restore and release.
        unsafe {
            let mut rect = RECT::default();
            if GetClientRect(hwnd, &mut rect) == 0
                || rect.right < 600
                || rect.bottom < 400
                || rect.right > 8192
                || rect.bottom > 8192
            {
                return Err(io::Error::other("Invalid window bounds"));
            }
            let dc = CreateCompatibleDC(ptr::null_mut());
            if dc.is_null() {
                return Err(io::Error::last_os_error());
            }
            let mut info = BITMAPINFO::default();
            info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = rect.right;
            info.bmiHeader.biHeight = -rect.bottom;
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            let mut pixels = ptr::null_mut();
            let bitmap =
                CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut pixels, ptr::null_mut(), 0);
            if bitmap.is_null() {
                DeleteDC(dc);
                return Err(io::Error::last_os_error());
            }
            let old = SelectObject(dc, bitmap);
            let width = rect.right as usize;
            let n = width * rect.bottom as usize;
            ptr::write_bytes(pixels.cast::<u32>(), 0, n);
            let ok = PrintWindow(hwnd, dc, 3);
            GdiFlush();
            let image = std::slice::from_raw_parts(pixels.cast::<u32>(), n);
            let mut strip = Vec::new();
            for row in image
                .chunks_exact(width)
                .skip(rect.bottom as usize / 4)
                .take(160)
            {
                strip.extend_from_slice(&row[width / 4..width * 3 / 5]);
            }
            SelectObject(dc, old);
            DeleteObject(bitmap);
            DeleteDC(dc);
            if ok == 0 {
                return Err(io::Error::other("PrintWindow failed"));
            }
            Ok(strip)
        }
    }

    fn key(target: &Target, code: usize) -> io::Result<()> {
        let mut pid = 0;
        // SAFETY: address only the launched window after checking its owner.
        // No process-global input is synthesized.
        unsafe {
            GetWindowThreadProcessId(target.window, &mut pid);
            if pid != target.pid
                || PostMessageW(target.window, WM_KEYDOWN, code, 1) == 0
                || PostMessageW(target.window, WM_KEYUP, code, 0xc0000001u32 as isize) == 0
            {
                return Err(io::Error::other("Lost benchmark window"));
            }
        }
        Ok(())
    }

    fn measure(exe: &Path, profile: &Path, root: &Path, navigate: bool) -> io::Result<[u64; 5]> {
        let start = Instant::now();
        let mut child = Process(
            Command::new(exe)
                .env("LOCALAPPDATA", profile)
                .env("APPDATA", profile)
                .arg(root)
                .spawn()?,
        );
        let mut target = Target {
            pid: child.0.id(),
            window: ptr::null_mut(),
        };
        while target.window.is_null() {
            if start.elapsed() > Duration::from_secs(10) || child.0.try_wait()?.is_some() {
                return Err(io::Error::other("No independent benchmark window"));
            }
            // SAFETY: find only mutates target during this call.
            unsafe {
                EnumWindows(Some(find), (&raw mut target) as isize);
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        let window = start.elapsed();
        let mut before = None;
        let action = if navigate {
            std::thread::sleep(Duration::from_millis(850));
            key(&target, 0x1b)?;
            std::thread::sleep(Duration::from_millis(180));
            key(&target, 0x28)?;
            std::thread::sleep(Duration::from_millis(150));
            before = Some(capture(target.window)?);
            let action = Instant::now();
            key(&target, 0x0d)?;
            action
        } else {
            start
        };
        let mut frames = Vec::new();
        let sample = Instant::now();
        while sample.elapsed() < Duration::from_millis(1100) {
            let strip = capture(target.window)?;
            frames.push((action.elapsed(), strip));
            std::thread::sleep(Duration::from_millis(6));
        }
        let last = &frames.last().unwrap().1;
        if last.windows(2).filter(|p| p[0] != p[1]).count() < 100 {
            return Err(io::Error::other("Blank listing capture"));
        }
        let edges = |pixels: &[u32]| {
            pixels
                .windows(2)
                .filter(|p| (p[0] & 255).abs_diff(p[1] & 255) > 32)
                .count()
        };
        if let Some(parent) = before
            && edges(last) < edges(&parent) + 200
        {
            return Err(io::Error::other(format!(
                "Navigation not confirmed: {} to {} edges in {}",
                edges(&parent),
                edges(last),
                exe.display()
            )));
        }
        let first = frames.iter().find(|(_, s)| s == last).unwrap().0;
        let mut memory = PROCESS_MEMORY_COUNTERS_EX::default();
        let mut times = [FILETIME::default(); 4];
        let handle = child.0.as_raw_handle();
        // SAFETY: the live child owns handle, the OS writes distinct output fields.
        unsafe {
            if GetProcessMemoryInfo(
                handle,
                (&raw mut memory).cast(),
                size_of_val(&memory) as u32,
            ) == 0
                || GetProcessTimes(
                    handle,
                    &raw mut times[0],
                    &raw mut times[1],
                    &raw mut times[2],
                    &raw mut times[3],
                ) == 0
            {
                return Err(io::Error::last_os_error());
            }
        }
        let cpu = times[2..]
            .iter()
            .map(|t| (u64::from(t.dwHighDateTime) << 32) + u64::from(t.dwLowDateTime))
            .sum::<u64>()
            / 10;
        Ok([
            window.as_micros() as u64,
            first.as_micros() as u64,
            cpu,
            memory.WorkingSetSize as u64,
            memory.PrivateUsage as u64,
        ])
    }

    pub fn run() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let parent = temp.path().join("parent");
        let root = parent.join("listing");
        std::fs::create_dir_all(&root)?;
        let mut args = std::env::args_os().skip(1);
        let count: usize = args.next().unwrap().to_str().unwrap().parse().unwrap();
        let mut args = args.peekable();
        let navigate = args.next_if(|v| v == "--navigate").is_some();
        let executables: Vec<_> = args.map(std::path::PathBuf::from).collect();
        assert!(!executables.is_empty());
        for i in 0..count {
            std::fs::File::create_new(root.join(format!("document-{i:08}.txt")))?;
        }
        println!("round,app,n,window_us,visible_strip_us,cpu_us,working_bytes,private_bytes");
        let mut results = vec![Vec::new(); executables.len()];
        for round in 0..=7 {
            for offset in 0..executables.len() {
                let index = (round + offset) % executables.len();
                let profile = temp.path().join(format!("profile-{index}"));
                std::fs::create_dir_all(&profile)?;
                let [window, visible, cpu, working, private] = measure(
                    &executables[index],
                    &profile,
                    if navigate { &parent } else { &root },
                    navigate,
                )?;
                if round > 0 {
                    results[index].push([window, visible, cpu, working, private]);
                }
                println!("{round},{index},{count},{window},{visible},{cpu},{working},{private}");
            }
        }
        for (i, samples) in results.iter().enumerate() {
            for (j, label) in ["window_us", "strip_us", "cpu_us", "working", "private"]
                .iter()
                .enumerate()
            {
                let mut times: Vec<_> = samples.iter().map(|v| v[j]).collect();
                times.sort_unstable();
                eprintln!("{i} {label} median {} p95 {}", times[3], times[6]);
            }
        }
        Ok(())
    }
}
