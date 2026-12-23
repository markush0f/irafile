use std::{
    ffi::OsString,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    ptr,
};
use windows_sys::{
    Win32::{
        Storage::FileSystem::{
            GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
        },
        System::Com::CoTaskMemFree,
        UI::{Shell::*, WindowsAndMessaging::SW_SHOWNORMAL},
    },
    core::GUID,
};

pub struct Place {
    pub title: String,
    pub glyph: &'static str,
    pub path: PathBuf,
    pub free: Option<u64>,
    pub total: Option<u64>,
}

fn known(id: &GUID) -> Option<PathBuf> {
    let mut path = ptr::null_mut();
    // SAFETY: The shell returns an owned NUL-terminated string for the
    // current user. Avoid checking the availability of redirected shares.
    unsafe {
        if SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY as u32, ptr::null_mut(), &mut path) < 0
            || path.is_null()
        {
            return None;
        }
        let mut len = 0;
        while *path.add(len) != 0 {
            len += 1;
        }
        let result = OsString::from_wide(std::slice::from_raw_parts(path, len));
        CoTaskMemFree(path.cast());
        Some(result.into())
    }
}

pub fn places() -> (Vec<Place>, Vec<Place>) {
    let pins = [
        ("Home", "\u{e80f}", FOLDERID_Profile),
        ("Desktop", "\u{e7f4}", FOLDERID_Desktop),
        ("Downloads", "\u{e896}", FOLDERID_Downloads),
        ("Documents", "\u{e8a5}", FOLDERID_Documents),
        ("Pictures", "\u{eb9f}", FOLDERID_Pictures),
        ("Music", "\u{e8d6}", FOLDERID_Music),
        ("Videos", "\u{e714}", FOLDERID_Videos),
    ]
    .into_iter()
    .filter_map(|(title, glyph, id)| {
        Some(Place {
            title: title.into(),
            glyph,
            path: known(&id)?,
            free: None,
            total: None,
        })
    })
    .collect();
    (pins, drives())
}

pub fn drive_mask() -> u32 {
    // SAFETY: No arguments or caller-provided memory.
    unsafe { GetLogicalDrives() }
}

pub fn drives() -> Vec<Place> {
    let mask = drive_mask();
    (0..26)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| {
            let letter = (b'A' + i) as char;
            let root = format!("{letter}:\\");
            let wide: Vec<u16> = root.encode_utf16().chain([0]).collect();
            // SAFETY: Null-terminated UTF-16 drive root lives across each call.
            let kind = unsafe { GetDriveTypeW(wide.as_ptr()) };
            const DRIVE_REMOVABLE: u32 = 2;
            const DRIVE_REMOTE: u32 = 4;
            const DRIVE_CDROM: u32 = 5;
            let (glyph, fallback) = match kind {
                DRIVE_REMOVABLE => ("\u{e88e}", "USB Drive"),
                DRIVE_REMOTE => ("\u{e969}", "Network Drive"),
                DRIVE_CDROM => ("\u{e958}", "Optical Drive"),
                _ => ("\u{eda2}", "Local Disk"),
            };
            if kind == DRIVE_REMOTE {
                return Place {
                    title: format!("{fallback} ({letter}:)"),
                    glyph,
                    path: root.into(),
                    free: None,
                    total: None,
                };
            }
            let mut label_buf = [0u16; 261];
            // SAFETY: Fixed-size UTF-16 output buffer with its exact length.
            let label = unsafe {
                if GetVolumeInformationW(
                    wide.as_ptr(),
                    label_buf.as_mut_ptr(),
                    label_buf.len() as u32,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    0,
                ) != 0
                {
                    let len = label_buf
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(label_buf.len());
                    String::from_utf16_lossy(&label_buf[..len])
                } else {
                    String::new()
                }
            };
            let title = if label.trim().is_empty() {
                format!("{fallback} ({letter}:)")
            } else {
                format!("{label} ({letter}:)")
            };
            let mut free_avail = 0u64;
            let mut total = 0u64;
            // SAFETY: Output u64 pointers are valid for the synchronous call.
            let (free, total) = unsafe {
                if GetDiskFreeSpaceExW(wide.as_ptr(), &mut free_avail, &mut total, ptr::null_mut())
                    != 0
                    && total > 0
                {
                    (Some(free_avail), Some(total))
                } else {
                    (None, None)
                }
            };
            Place {
                title,
                glyph,
                path: root.into(),
                free,
                total,
            }
        })
        .collect()
}

pub fn empty_recycle_bin(hwnd: isize) -> Result<(), String> {
    // SAFETY: Borrowed window handle; NULL root empties all drives with Windows dialog.
    let hr = unsafe { SHEmptyRecycleBinW(hwnd as *mut _, ptr::null(), 0) };
    if hr >= 0 {
        Ok(())
    } else {
        Err(format!("Could not empty Recycle Bin ({hr:#x})"))
    }
}

/// Invoke the registered Windows application only after explicit activation.
pub fn open_file(path: &Path) -> Result<(), String> {
    use windows_sys::Win32::System::Com::{
        COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
    };
    let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: Initialize COM STA on this dedicated worker thread as required by
    // ShellExecuteW for Shell verb/COM handlers, and balance CoUninitialize.
    // The full native path lives through the synchronous call.
    let status = unsafe {
        let com = CoInitializeEx(
            ptr::null(),
            (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
        );
        let status = ShellExecuteW(
            ptr::null_mut(),
            ptr::null(),
            wide.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        ) as isize;
        if com >= 0 {
            CoUninitialize();
        }
        status
    };
    if status > 32 {
        Ok(())
    } else {
        Err(format!("Windows could not open this file ({status})"))
    }
}

/// Request dark native menus before Windows creates the first popup.
pub fn prefer_dark_menus() {
    use windows_sys::{
        Wdk::System::SystemServices::RtlGetVersion,
        Win32::{
            System::{
                LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
                SystemInformation::OSVERSIONINFOW,
            },
            UI::{
                Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
                WindowsAndMessaging::{SPI_GETHIGHCONTRAST, SystemParametersInfoW},
            },
        },
        core::w,
    };
    let mut version = OSVERSIONINFOW {
        dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    let mut contrast = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    // SAFETY: Both output buffers carry their native size. Ordinal 135 changed
    // ABI in Windows 10 1903. Only resolve it on matching builds, from System32.
    unsafe {
        if RtlGetVersion(&mut version) != 0
            || version.dwMajorVersion != 10
            || version.dwBuildNumber < 18362
            || SystemParametersInfoW(
                SPI_GETHIGHCONTRAST,
                contrast.cbSize,
                (&raw mut contrast).cast(),
                0,
            ) == 0
            || contrast.dwFlags & HCF_HIGHCONTRASTON != 0
        {
            return;
        }
        let theme = LoadLibraryExW(
            w!("uxtheme.dll"),
            ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
        if theme.is_null() {
            return;
        }
        // Keep the module loaded for the process lifetime. SetPreferredAppMode
        // is an optional, undocumented WINAPI function taking a 32-bit enum.
        if let Some(proc) = GetProcAddress(theme, 135usize as *const u8) {
            let set_mode: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(proc);
            const FORCE_DARK: i32 = 2;
            set_mode(FORCE_DARK);
        }
    }
}

/// Honor the user's Windows visual effects preference at startup.
pub fn animations_enabled() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
    };
    let mut enabled = 0i32;
    // SAFETY: SPI_GETCLIENTAREAANIMATION writes one BOOL to this live stack slot.
    let ok = unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut enabled).cast(), 0)
    };
    ok != 0 && enabled != 0
}
