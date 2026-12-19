//! Windows owns the conflict, transfer and recycle dialogs.
use std::path::{Path, PathBuf};
use windows::{
    Win32::{
        System::{Com::*, DataExchange::GetClipboardSequenceNumber, Ole::*},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::{HSTRING, PCSTR, PCWSTR, Result, s},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Copy,
    Cut,
    Paste,
    Menu(isize),
    ExtendedMenu(isize),
    BackgroundMenu(isize),
    Properties,
    OpenWith,
    Drag,
    Trash,
    Delete,
    Duplicate,
    Transfer,
    Move,
}

/// True when two absolute paths share the same Windows drive letter or UNC share.
pub fn same_volume(a: &Path, b: &Path) -> bool {
    use std::path::Component;
    let prefix = |p: &Path| match p.components().next() {
        Some(Component::Prefix(pr)) => Some(pr.as_os_str().to_string_lossy().to_ascii_lowercase()),
        _ => None,
    };
    match (prefix(a), prefix(b)) {
        (Some(x), Some(y)) => x == y,
        _ => false,
    }
}

pub fn sequence() -> u32 {
    // SAFETY: The sequence number has no caller-owned storage.
    unsafe { GetClipboardSequenceNumber() }
}

fn item(path: &Path) -> Result<IShellItem> {
    // SAFETY: The terminated string remains alive until the call returns.
    unsafe { SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None) }
}

fn selection(paths: &[PathBuf]) -> Result<IShellItemArray> {
    let mut ids = Vec::new();
    // SAFETY: The shell copies all PIDLs before their matching frees, including
    // when parsing a later item fails.
    unsafe {
        let result = (|| {
            for path in paths {
                let mut id = std::ptr::null_mut();
                SHParseDisplayName(&HSTRING::from(path.as_os_str()), None, &mut id, 0, None)?;
                ids.push(id.cast_const());
            }
            SHCreateShellItemArrayFromIDLists(&ids)
        })();
        for id in ids {
            CoTaskMemFree(Some(id.cast()));
        }
        result
    }
}

pub fn run(cmd: Command, paths: &[PathBuf], target: &Path) -> Result<()> {
    // SAFETY: Initialize and balance OLE on the calling thread. All interfaces
    // stay in this apartment and are dropped before uninitialization.
    unsafe {
        OleInitialize(None)?;
        let result = invoke(cmd, paths, target);
        OleUninitialize();
        result
    }
}

fn invoke(cmd: Command, paths: &[PathBuf], target: &Path) -> Result<()> {
    use Command::*;
    // SAFETY: OLE initialized by run. Shell items and strings outlive each
    // synchronous call. The popup owner is borrowed, the HMENU is ours.
    unsafe {
        let owner = match cmd {
            Menu(handle) | ExtendedMenu(handle) | BackgroundMenu(handle) => {
                windows::Win32::Foundation::HWND(handle as *mut _)
            }
            _ => GetForegroundWindow(),
        };
        match cmd {
            Transfer | Move | Duplicate | Trash | Delete => {
                let op: IFileOperation =
                    CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
                let flags = match cmd {
                    Delete => FILEOPERATION_FLAGS(0),
                    Trash => FOFX_RECYCLEONDELETE | FOF_ALLOWUNDO | FOF_WANTNUKEWARNING,
                    Duplicate => FOF_RENAMEONCOLLISION | FOFX_ADDUNDORECORD,
                    _ => FOFX_ADDUNDORECORD,
                };
                op.SetOperationFlags(flags)?;
                let dest = if matches!(cmd, Transfer | Move | Duplicate) {
                    Some(item(target)?)
                } else {
                    None
                };
                for path in paths {
                    let src = item(path)?;
                    if let Some(dest) = &dest {
                        if cmd == Move {
                            op.MoveItem(&src, dest, PCWSTR::null(), None)?;
                        } else {
                            op.CopyItem(&src, dest, PCWSTR::null(), None)?;
                        }
                    } else {
                        op.DeleteItem(&src, None)?;
                    }
                }
                op.PerformOperations()?;
                if op.GetAnyOperationsAborted()?.as_bool() {
                    return Err(windows::core::Error::from_hresult(
                        windows::Win32::Foundation::E_ABORT,
                    ));
                }
                Ok(())
            }
            OpenWith => {
                let name = HSTRING::from(paths[0].as_os_str());
                SHOpenWithDialog(
                    Some(owner),
                    &OPENASINFO {
                        pcszFile: PCWSTR(name.as_ptr()),
                        oaifInFlags: OAIF_EXEC,
                        ..Default::default()
                    },
                )
            }
            Drag | Properties => {
                let data: IDataObject = selection(paths)?.BindToHandler(None, &BHID_DataObject)?;
                if cmd == Drag {
                    SHDoDragDrop(
                        Some(owner),
                        &data,
                        None,
                        DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK,
                    )
                    .map(|_| ())
                } else {
                    SHMultiFileProperties(&data, 0)
                }
            }
            Menu(_) | ExtendedMenu(_) | BackgroundMenu(_) | Copy | Cut | Paste => {
                let menu: IContextMenu = if matches!(cmd, Paste | BackgroundMenu(_)) {
                    let folder: IShellFolder = item(target)?.BindToHandler(None, &BHID_SFObject)?;
                    folder.CreateViewObject(owner)?
                } else {
                    selection(paths)?.BindToHandler(None, &BHID_SFUIObject)?
                };
                let mut pos = Default::default();
                GetCursorPos(&mut pos)?;
                let popup = CreatePopupMenu()?;
                let flags = if matches!(cmd, ExtendedMenu(_)) {
                    CMF_NORMAL | CMF_EXTENDEDVERBS
                } else {
                    CMF_NORMAL
                };
                let result = (|| {
                    menu.QueryContextMenu(popup, 0, 1, 0x7fff, flags).ok()?;
                    let verb = match cmd {
                        Copy => s!("copy"),
                        Cut => s!("cut"),
                        Paste => s!("paste"),
                        _ => {
                            let choice = TrackPopupMenu(
                                popup,
                                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                                pos.x,
                                pos.y,
                                None,
                                owner,
                                None,
                            )
                            .0;
                            if choice <= 0 {
                                return Ok(());
                            }
                            // MAKEINTRESOURCE: command offset, not a string pointer.
                            PCSTR((choice - 1) as usize as *const u8)
                        }
                    };
                    menu.InvokeCommand(&CMINVOKECOMMANDINFO {
                        cbSize: std::mem::size_of::<CMINVOKECOMMANDINFO>() as u32,
                        hwnd: owner,
                        lpVerb: verb,
                        nShow: SW_SHOWNORMAL.0,
                        ..Default::default()
                    })
                })();
                let _ = DestroyMenu(popup);
                result
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_selection_and_copy() {
        let folder = tempfile::tempdir().unwrap();
        let paths = ["first.txt", "second.txt"].map(|name| folder.path().join(name));
        for path in &paths {
            std::fs::write(path, b"sample").unwrap();
        }
        let dest = folder.path().join("copies");
        std::fs::create_dir(&dest).unwrap();
        // SAFETY: This test creates and releases shell objects on one OLE thread.
        unsafe {
            OleInitialize(None).unwrap();
            {
                let items = selection(&paths).unwrap();
                let _: IDataObject = items.BindToHandler(None, &BHID_DataObject).unwrap();
                let _: IContextMenu = items.BindToHandler(None, &BHID_SFUIObject).unwrap();
                let _: IContextMenu = item(&dest)
                    .unwrap()
                    .BindToHandler(None, &BHID_SFUIObject)
                    .unwrap();
            }
            OleUninitialize();
        }
        run(Command::Transfer, &paths, &dest).unwrap();
        for path in &paths {
            assert_eq!(
                std::fs::read(dest.join(path.file_name().unwrap())).unwrap(),
                b"sample"
            );
        }
        assert!(same_volume(Path::new(r"C:\a\b.txt"), Path::new(r"c:\x\y")));
        assert!(!same_volume(Path::new(r"C:\a\b.txt"), Path::new(r"D:\x\y")));
    }
}
