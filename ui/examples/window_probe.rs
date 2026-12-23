//! Interactive Windows-only probe. Launches a private instance on synthetic data.
//! Samples visible client pixels after DwmFlush; this is not a Present event trace.
use std::{
    fs,
    path::Path,
    process::Command,
    ptr::{null, null_mut},
    thread::sleep,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::DwmFlush, Gdi::*},
    System::Performance::*,
    UI::{HiDpi::*, WindowsAndMessaging::*},
};

struct Gpu(PDH_HQUERY, PDH_HCOUNTER);
impl Gpu {
    fn start() -> Self {
        let (mut query, mut counter) = (null_mut(), null_mut());
        // SAFETY: PDH owns the query and counter until Drop, the path is terminated.
        unsafe {
            assert_eq!(PdhOpenQueryW(null(), 0, &mut query), 0);
            assert_eq!(
                PdhAddEnglishCounterW(
                    query,
                    windows_sys::w!(r"\GPU Engine(*)\Utilization Percentage"),
                    0,
                    &mut counter
                ),
                0
            );
            assert_eq!(PdhCollectQueryData(query), 0);
        }
        Self(query, counter)
    }
    fn sample(&self, pid: u32) -> Option<f64> {
        let (mut size, mut n) = (0, 0);
        // SAFETY: query is alive, PDH returns an aligned array and embedded names
        // inside the same allocation. Read the double arm only for valid samples.
        unsafe {
            if PdhCollectQueryData(self.0) != 0 {
                return None;
            }
            PdhGetFormattedCounterArrayW(self.1, PDH_FMT_DOUBLE, &mut size, &mut n, null_mut());
            let mut buf = vec![0u64; (size as usize).div_ceil(8) + 4096];
            size = (buf.len() * 8) as u32;
            let ptr = buf.as_mut_ptr().cast();
            if PdhGetFormattedCounterArrayW(self.1, PDH_FMT_DOUBLE, &mut size, &mut n, ptr) != 0 {
                return None;
            }
            let mut sum = None;
            let prefix = format!("pid_{pid}_");
            for item in std::slice::from_raw_parts(ptr, n as usize) {
                if item.FmtValue.CStatus > 1 || item.szName.is_null() {
                    continue;
                }
                let mut len = 0;
                while *item.szName.add(len) != 0 {
                    len += 1;
                }
                let name = String::from_utf16_lossy(std::slice::from_raw_parts(item.szName, len));
                if name.starts_with(&prefix) && name.ends_with("_3D") {
                    *sum.get_or_insert(0.) += item.FmtValue.Anonymous.doubleValue;
                }
            }
            sum
        }
    }
}
impl Drop for Gpu {
    fn drop(&mut self) {
        // SAFETY: self owns the live query, which releases its counters.
        unsafe {
            PdhCloseQuery(self.0);
        }
    }
}

unsafe extern "system" fn find(hwnd: HWND, param: LPARAM) -> i32 {
    // SAFETY: EnumWindows runs synchronously with a pointer to our pair.
    unsafe {
        let pair = &mut *(param as *mut (u32, HWND));
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == pair.0 && IsWindowVisible(hwnd) != 0 && GetWindowTextLengthW(hwnd) > 0 {
            pair.1 = hwnd;
            return 0;
        }
    }
    1
}

fn check_fixture(hwnd: HWND) {
    let mut title = [0u16; 128];
    // SAFETY: the UTF-16 output buffer is sized in code units including the terminator.
    let len = unsafe { GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32) };
    assert!(
        title[..len as usize]
            .iter()
            .copied()
            .eq("IraFiles-Test".encode_utf16()),
        "The active folder changed. Discard this run."
    );
}

fn send(hwnd: HWND, msg: u32, key: usize, data: isize) {
    check_fixture(hwnd);
    // SAFETY: only scalar messages to the spawned test window, no pointer payloads.
    unsafe {
        assert_ne!(
            SendMessageTimeoutW(hwnd, msg, key, data, SMTO_ABORTIFHUNG, 2000, null_mut()),
            0
        );
    }
}
fn key(hwnd: HWND, k: usize) {
    send(hwnd, WM_KEYDOWN, k, 1);
    send(hwnd, WM_KEYUP, k, 0xc0000001u32 as isize);
}

fn open_context_menu(hwnd: HWND) -> Duration {
    let point = (150 << 16) | 290;
    send(hwnd, WM_MOUSEMOVE, 0, point);
    // SAFETY: hwnd belongs to our fixture. The output structure is writable.
    let thread = unsafe { GetWindowThreadProcessId(hwnd, null_mut()) };
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    let start = Instant::now();
    send(hwnd, WM_RBUTTONDOWN, 2, point);
    send(hwnd, WM_RBUTTONUP, 0, point);
    loop {
        // SAFETY: query only the UI thread identified above.
        unsafe { assert_ne!(GetGUIThreadInfo(thread, &mut info), 0) };
        if info.flags & GUI_POPUPMENUMODE != 0 && info.hwndMenuOwner == hwnd {
            return start.elapsed();
        }
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "Menu did not open"
        );
        sleep(Duration::from_millis(1));
    }
}

fn check_context_menu(hwnd: HWND) {
    open_context_menu(hwnd);
    // Keep the popup open across two 450 ms refresh ticks. A nested GPUI
    // borrow used to panic here, sometimes only surfacing on dismissal.
    sleep(Duration::from_millis(1100));
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: hwnd belongs to our fixture and info is writable for this call.
    unsafe {
        let thread = GetWindowThreadProcessId(hwnd, null_mut());
        assert_ne!(thread, 0);
        assert_ne!(GetGUIThreadInfo(thread, &mut info), 0);
        assert_ne!(info.flags & GUI_POPUPMENUMODE, 0);
        assert_eq!(info.hwndMenuOwner, hwnd);
    }
    send(hwnd, WM_CANCELMODE, 0, 0);
    sleep(Duration::from_millis(150));
    send(hwnd, WM_NULL, 0, 0);
}

fn pixels(hwnd: HWND, x: i32, y: i32, w: i32, h: i32) -> Vec<u8> {
    check_fixture(hwnd);
    // SAFETY: the source is the test window client area. The DIB has exactly
    // width*height BGRA pixels. Flush before reading, restore and release all handles.
    unsafe {
        let mut point = POINT { x, y };
        assert_ne!(ClientToScreen(hwnd, &mut point), 0);
        let (x, y) = (point.x, point.y);
        assert_eq!(
            WindowFromPoint(POINT {
                x: x + w / 2,
                y: y + h / 2
            }),
            hwnd,
            "Test window covered"
        );
        let dc = GetDC(null_mut());
        let mem = CreateCompatibleDC(dc);
        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = w;
        info.bmiHeader.biHeight = -h;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let mut ptr = null_mut();
        let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut ptr, null_mut(), 0);
        assert!(!ptr.is_null());
        let old = SelectObject(mem, bmp);
        assert_ne!(BitBlt(mem, 0, 0, w, h, dc, x, y, SRCCOPY), 0);
        GdiFlush();
        let data = std::slice::from_raw_parts(ptr.cast(), (w * h * 4) as usize).to_vec();
        SelectObject(mem, old);
        DeleteObject(bmp);
        DeleteDC(mem);
        ReleaseDC(null_mut(), dc);
        data
    }
}

fn capture(hwnd: HWND, out: &Path, name: &str) {
    sleep(Duration::from_millis(400));
    let mut r = RECT::default();
    // SAFETY: window is live and r is writable.
    unsafe {
        assert_ne!(GetClientRect(hwnd, &mut r), 0);
    }
    let mut data = pixels(hwnd, 0, 0, r.right, r.bottom);
    check_fixture(hwnd);
    for v in data.chunks_exact_mut(4) {
        v.swap(0, 2);
        v[3] = 255;
    }
    image::save_buffer(
        out.join(format!("{name}.png")),
        &data,
        r.right as u32,
        r.bottom as u32,
        image::ColorType::Rgba8,
    )
    .unwrap();
}

fn palette(hwnd: HWND, text: &str) {
    // Center of the navigation row below the 40 px tab strip.
    let point = (64 << 16) | 990;
    send(hwnd, WM_MOUSEMOVE, 0, point);
    send(hwnd, WM_LBUTTONDOWN, 1, point);
    send(hwnd, WM_LBUTTONUP, 0, point);
    for c in text.bytes() {
        key(hwnd, c.to_ascii_uppercase() as usize);
    }
}

fn run(pid: u32, out: &Path, root: &Path, target: &Path) {
    let mut pair = (pid, null_mut() as HWND);
    for _ in 0..100 {
        // SAFETY: find receives a valid pair for the duration of enumeration.
        unsafe {
            EnumWindows(Some(find), (&mut pair as *mut (u32, HWND)) as isize);
        }
        if !pair.1.is_null() {
            break;
        }
        sleep(Duration::from_millis(100));
    }
    let hwnd = pair.1;
    assert!(!hwnd.is_null());
    let mut pt = POINT { x: 440, y: 330 };
    // SAFETY: only activate the synthetic instance and translate a client point.
    unsafe {
        SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
        SetForegroundWindow(hwnd);
        ClientToScreen(hwnd, &mut pt);
    }
    sleep(Duration::from_secs(1));
    if std::env::var_os("IRA_MENU_PROBE").is_some() {
        let mut times = Vec::new();
        for _ in 0..21 {
            times.push(open_context_menu(hwnd).as_micros());
            send(hwnd, WM_CANCELMODE, 0, 0);
            sleep(Duration::from_millis(150));
        }
        let mut csv = String::from("trial,menu_us\n");
        for (i, us) in times.iter().enumerate() {
            csv.push_str(&format!("{},{us}\n", i + 1));
        }
        fs::write(out.join("menu.csv"), csv).unwrap();
        let first = times.remove(0);
        times.sort_unstable();
        println!(
            "Menu (us): first {first}, median {}, p95 {}, max {}",
            (times[9] + times[10]) / 2,
            times[18],
            times[19]
        );
        // Also exercise cancellation across refresh ticks, outside the samples.
        check_context_menu(hwnd);
        key(hwnd, 0x20);
        check_context_menu(hwnd);
        send(hwnd, WM_CLOSE, 0, 0);
        return;
    }
    capture(hwnd, out, "list");
    key(hwnd, 0x75);
    capture(hwnd, out, "split");
    palette(hwnd, "usn");
    capture(hwnd, out, "usn-command");
    key(hwnd, 0x0d);
    sleep(Duration::from_millis(700));
    for k in b"SAMPLE" {
        key(hwnd, *k as usize);
    }
    capture(hwnd, out, "usn");
    key(hwnd, 0x1b);
    fs::create_dir_all(root.join("nested/empty")).unwrap();
    fs::write(root.join("nested/copy.txt"), b"verified").unwrap();
    sleep(Duration::from_millis(650));
    palette(hwnd, "sync");
    capture(hwnd, out, "sync-command");
    key(hwnd, 0x0d);
    for _ in 0..50 {
        if target.join("nested/copy.txt").exists() {
            break;
        }
        sleep(Duration::from_millis(100));
    }
    capture(hwnd, out, "sync");
    assert_eq!(
        fs::read(target.join("nested/copy.txt")).unwrap(),
        b"verified"
    );
    assert!(target.join("nested/empty").is_dir());
    assert_eq!(fs::read(target.join("sample-0000.txt")).unwrap(), b"keep");
    key(hwnd, 0x75);
    key(hwnd, 0x28);
    key(hwnd, 0x71);
    capture(hwnd, out, "rename");
    key(hwnd, 0x1b);
    sleep(Duration::from_millis(500));
    if std::env::var_os("IRA_SMOKE_ONLY").is_some() {
        check_context_menu(hwnd);
        key(hwnd, 0x20);
        check_context_menu(hwnd);
        send(hwnd, WM_CLOSE, 0, 0);
        return;
    }
    let gpu = Gpu::start();
    let mut csv = String::from(
        "case,trial,samples,visible_changes,elapsed_ms,changes_per_s,median_ms,p95_ms,gpu_3d_percent\n",
    );
    for mode in [
        "idle",
        "scroll",
        "palette",
        "palette_toggled",
        "scroll_toggled",
    ] {
        if mode == "palette_toggled" {
            palette(hwnd, "animations");
            capture(hwnd, out, "motion");
            key(hwnd, 0x0d);
            sleep(Duration::from_millis(400));
        }
        for trial in 1..=5 {
            let mut last = pixels(hwnd, 290, 220, 160, 320);
            let mut intervals = vec![];
            let mut count = 0;
            gpu.sample(pid);
            let start = Instant::now();
            let mut prev = None;
            let mut toggle = 0;
            while start.elapsed() < Duration::from_secs(2) {
                if mode.starts_with("palette")
                    && toggle < 10
                    && start.elapsed().as_millis() >= toggle * 200
                {
                    if toggle % 2 == 0 {
                        palette(hwnd, "");
                    } else {
                        key(hwnd, 0x1b);
                    }
                    toggle += 1;
                }
                if mode.starts_with("scroll") {
                    let delta = if trial % 2 == 1 { -120i32 } else { 120 };
                    send(
                        hwnd,
                        WM_MOUSEWHEEL,
                        ((delta as u32) << 16) as usize,
                        ((pt.y << 16) | (pt.x & 65535)) as isize,
                    );
                }
                // SAFETY: DwmFlush takes no pointers and waits for composition.
                unsafe {
                    assert_eq!(DwmFlush(), 0);
                }
                let data = pixels(hwnd, 290, 220, 160, 320);
                let now = start.elapsed().as_secs_f64() * 1000.;
                count += 1;
                if data != last {
                    if let Some(t) = prev {
                        intervals.push(now - t);
                    }
                    prev = Some(now);
                    last = data;
                }
            }
            let elapsed = start.elapsed().as_secs_f64();
            let percent = gpu
                .sample(pid)
                .map(|p| format!("{p:.4}"))
                .unwrap_or_default();
            intervals.sort_by(f64::total_cmp);
            let q = |p: usize| {
                if intervals.is_empty() {
                    String::new()
                } else {
                    format!("{:.3}", intervals[(intervals.len() * p).div_ceil(100) - 1])
                }
            };
            let changes = intervals.len() + usize::from(prev.is_some());
            csv.push_str(&format!(
                "{mode},{trial},{count},{changes},{:.2},{:.2},{},{},{percent}\n",
                elapsed * 1000.,
                changes as f64 / elapsed,
                q(50),
                q(95)
            ));
        }
        capture(hwnd, out, mode);
    }
    fs::write(out.join("window.csv"), &csv).unwrap();
    print!("{csv}");
    send(hwnd, WM_CLOSE, 0, 0);
}

fn main() {
    // SAFETY: establish physical coordinates before any windows are accessed.
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let out = std::env::args_os()
        .nth(1)
        .expect("Pass a new output directory");
    let out = Path::new(&out);
    fs::create_dir(out).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("IraFiles-Test");
    fs::create_dir(&root).unwrap();
    for i in 0..1000 {
        fs::write(root.join(format!("sample-{i:04}.txt")), b"sample data").unwrap();
    }
    let target = temp.path().join("IraFiles-Target");
    fs::create_dir(&target).unwrap();
    for i in 0..1000 {
        fs::write(target.join(format!("sample-{i:04}.txt")), b"keep").unwrap();
    }
    use std::os::windows::ffi::OsStrExt;
    let tabs = [&root, &target].map(|p| p.as_os_str().encode_wide().collect::<Vec<_>>());
    let app = temp.path().join("IraFiles");
    fs::create_dir(&app).unwrap();
    fs::write(
        app.join("session.json"),
        serde_json::json!({"tabs":tabs}).to_string(),
    )
    .unwrap();
    let exe = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("irafiles-ui.exe");
    let mut child = Command::new(exe)
        .env("LOCALAPPDATA", temp.path())
        .current_dir(&root)
        .spawn()
        .unwrap();
    let result = std::panic::catch_unwind(|| run(child.id(), out, &root, &target));
    for _ in 0..20 {
        if child.try_wait().unwrap().is_some() {
            break;
        }
        sleep(Duration::from_millis(100));
    }
    if child.try_wait().unwrap().is_none() {
        child.kill().unwrap();
        child.wait().unwrap();
    }
    if let Err(e) = result {
        std::panic::resume_unwind(e);
    }
}
