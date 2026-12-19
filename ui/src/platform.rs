use std::{
    ffi::OsString,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    ptr,
};
use windows_sys::{
    Win32::{
        Storage::FileSystem::GetLogicalDrives,
        System::Com::CoTaskMemFree,
        UI::{Shell::*, WindowsAndMessaging::SW_SHOWNORMAL},
    },
    core::GUID,
};

pub struct Place {
    pub title: String,
    pub glyph: &'static str,
    pub path: PathBuf,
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
        })
    })
    .collect();
    // SAFETY: No arguments or caller-provided memory.
    let mask = unsafe { GetLogicalDrives() };
    let drives = (0..26)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| {
            let letter = (b'A' + i) as char;
            Place {
                title: format!("Drive ({letter}:)"),
                glyph: "\u{eda2}",
                path: format!("{letter}:\\").into(),
            }
        })
        .collect();
    (pins, drives)
}

/// Invoke the registered Windows application only after explicit activation.
pub fn open_file(path: &Path) -> Result<(), String> {
    let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: The full native file path lives through the synchronous call.
    // No command string or extra arguments are constructed.
    let status = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            ptr::null(),
            wide.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        )
    } as isize;
    if status > 32 {
        Ok(())
    } else {
        Err(format!("Windows could not open this file ({status})"))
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
