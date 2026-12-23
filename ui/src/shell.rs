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

pub(super) fn selection(paths: &[PathBuf]) -> Result<IShellItemArray> {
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

/// Show local commands without waiting for shell extensions.
pub fn popup<T>(hwnd: isize, items: Vec<(&str, T)>) -> Result<Option<T>> {
    // SAFETY: the owner belongs to the calling UI thread. AppendMenuW copies
    // each label. Destroy our menu on dismissal, selection and insertion errors.
    unsafe {
        let owner = windows::Win32::Foundation::HWND(hwnd as *mut _);
        let mut pos = Default::default();
        GetCursorPos(&mut pos)?;
        let menu = CreatePopupMenu()?;
        let result = (|| {
            for (i, (label, _)) in items.iter().enumerate() {
                if i + 1 == items.len() {
                    AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null())?;
                }
                AppendMenuW(menu, MF_STRING, i + 1, &HSTRING::from(*label))?;
            }
            let id = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                pos.x,
                pos.y,
                None,
                owner,
                None,
            )
            .0;
            Ok(if id > 0 {
                items
                    .into_iter()
                    .nth(id as usize - 1)
                    .map(|(_, action)| action)
            } else {
                None
            })
        })();
        let _ = DestroyMenu(menu);
        result
    }
}

// The STA owns the COM object and HMENU until the UI returns a command
// or drops the reply sender. Only a borrowed Win32 menu handle crosses threads.
struct Request {
    cmd: Command,
    paths: Vec<PathBuf>,
    root: PathBuf,
    events: async_channel::Sender<Result<isize>>,
    reply: std::sync::mpsc::Receiver<i32>,
}

pub struct PendingMenu {
    events: async_channel::Receiver<Result<isize>>,
    reply: std::sync::mpsc::Sender<i32>,
}

pub struct ReadyMenu {
    pending: PendingMenu,
    handle: isize,
}

impl PendingMenu {
    async fn receive(&self) -> Result<isize> {
        self.events
            .recv()
            .await
            .unwrap_or_else(|_| Err(windows::Win32::Foundation::E_ABORT.into()))
    }

    pub async fn ready(self) -> Result<ReadyMenu> {
        let handle = self.receive().await?;
        Ok(ReadyMenu {
            pending: self,
            handle,
        })
    }
}

impl ReadyMenu {
    fn track(&self, owner: windows::Win32::Foundation::HWND) -> Result<i32> {
        // SAFETY: the worker waits on reply while this object owns the sender.
        // Track the popup on its owner's UI thread, outside GPUI entity borrows.
        unsafe {
            let mut pos = Default::default();
            GetCursorPos(&mut pos)?;
            Ok(TrackPopupMenu(
                HMENU(self.handle as _),
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                pos.x,
                pos.y,
                None,
                owner,
                None,
            )
            .0)
        }
    }

    pub async fn show(self, hwnd: isize) -> Result<()> {
        let owner = windows::Win32::Foundation::HWND(hwnd as _);
        // SAFETY: compare the foreground HWND without taking ownership.
        if unsafe { GetForegroundWindow() } != owner {
            return Ok(());
        }
        let id = self.track(owner)?;
        if id > 0 && self.pending.reply.send(id).is_ok() {
            self.pending.receive().await?;
        }
        Ok(())
    }
}

/// Bound speculative work to one STA and one queued request. Discard abandoned
/// requests before touching the shell. A busy worker leaves the direct path available.
pub fn prepare(cmd: Command, paths: Vec<PathBuf>, root: PathBuf) -> Option<PendingMenu> {
    use std::sync::{OnceLock, mpsc};
    static WORKER: OnceLock<Option<mpsc::SyncSender<Request>>> = OnceLock::new();
    let worker = WORKER
        .get_or_init(|| {
            let (tx, rx) = mpsc::sync_channel::<Request>(1);
            std::thread::Builder::new()
                .name("shell-menu".into())
                .spawn(move || {
                    for request in rx {
                        if request.events.is_closed() {
                            continue;
                        }
                        let result = run_with_menu(
                            request.cmd,
                            &request.paths,
                            &request.root,
                            Some(&request),
                        );
                        let _ = request.events.try_send(result.map(|_| 0));
                    }
                })
                .ok()?;
            Some(tx)
        })
        .as_ref()?;
    let (events, rx) = async_channel::bounded(1);
    let (reply, choice) = mpsc::channel();
    worker
        .try_send(Request {
            cmd,
            paths,
            root,
            events,
            reply: choice,
        })
        .ok()?;
    Some(PendingMenu { events: rx, reply })
}

pub fn run(cmd: Command, paths: &[PathBuf], target: &Path) -> Result<()> {
    run_with_menu(cmd, paths, target, None)
}

fn run_with_menu(
    cmd: Command,
    paths: &[PathBuf],
    target: &Path,
    pending: Option<&Request>,
) -> Result<()> {
    // SAFETY: Initialize and balance OLE on the calling thread. All interfaces
    // stay in this apartment and are dropped before uninitialization.
    unsafe {
        OleInitialize(None)?;
        let result = invoke(cmd, paths, target, pending);
        OleUninitialize();
        result
    }
}

fn invoke(cmd: Command, paths: &[PathBuf], target: &Path, pending: Option<&Request>) -> Result<()> {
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
                    // GPUI captured the mouse on button down. OLE owns capture
                    // until drop or Escape and may consume the button-up event.
                    use windows::Win32::UI::Input::KeyboardAndMouse::{GetCapture, ReleaseCapture};
                    if owner.0.is_null() || GetCapture() != owner {
                        // The button was released or focus changed during handoff.
                        return Ok(());
                    }
                    ReleaseCapture()?;
                    SHDoDragDrop(Some(owner), &data, None, DROPEFFECT_COPY).map(|_| ())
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
                            let choice = if let Some(request) = pending {
                                if request.events.try_send(Ok(popup.0 as isize)).is_err() {
                                    return Ok(());
                                }
                                request.reply.recv().unwrap_or(0)
                            } else {
                                TrackPopupMenu(
                                    popup,
                                    TPM_RETURNCMD | TPM_RIGHTBUTTON,
                                    pos.x,
                                    pos.y,
                                    None,
                                    owner,
                                    None,
                                )
                                .0
                            };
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
    #[ignore = "requires an interactive Windows desktop"]
    fn prepared_menu_opens_and_cancels_on_owner_thread() {
        use std::{thread, time::Duration};
        use windows::{Win32::Foundation::HWND, core::w};
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("sample.txt");
        std::fs::write(&path, "original").unwrap();
        // SAFETY: the fixture owns the window until the close helper exits.
        // The helper posts cancellation only to that window. No global input.
        unsafe {
            let owner = CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                w!("IraFiles-Test"),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                400,
                300,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            let id = GetWindowThreadProcessId(owner, None);
            let hwnd = owner.0 as isize;
            let pending = prepare(
                Command::Menu(hwnd),
                vec![path.clone()],
                folder.path().to_owned(),
            )
            .unwrap();
            let handle = pending.events.recv_blocking().unwrap().unwrap();
            let ready = ReadyMenu { pending, handle };
            let close = thread::spawn(move || {
                let mut info = GUITHREADINFO {
                    cbSize: size_of::<GUITHREADINFO>() as u32,
                    ..Default::default()
                };
                for _ in 0..200 {
                    thread::sleep(Duration::from_millis(10));
                    if GetGUIThreadInfo(id, &mut info).is_ok()
                        && info.hwndMenuOwner.0 as isize == hwnd
                    {
                        PostMessageW(
                            Some(HWND(hwnd as _)),
                            WM_CANCELMODE,
                            Default::default(),
                            Default::default(),
                        )
                        .unwrap();
                        return true;
                    }
                }
                let _ = PostMessageW(
                    Some(HWND(hwnd as _)),
                    WM_CANCELMODE,
                    Default::default(),
                    Default::default(),
                );
                false
            });
            let choice = ready.track(owner).unwrap();
            let opened = close.join().unwrap();
            drop(ready);
            DestroyWindow(owner).unwrap();
            assert!(opened);
            assert_eq!(choice, 0);
        }
        assert_eq!(std::fs::read_to_string(path).unwrap(), "original");
    }

    #[test]
    #[ignore = "loads installed Windows shell extensions and measures real preparation times"]
    fn menu_preparation_latency() {
        use std::{
            fs,
            time::{Duration, Instant},
        };
        let folder = tempfile::tempdir().unwrap();
        for i in 0..1000 {
            fs::write(folder.path().join(format!("sample-{i:04}.txt")), b"sample").unwrap();
        }
        let delay = if std::env::var_os("IRA_MENU_IMMEDIATE").is_some() {
            0
        } else {
            300
        };
        let mut times = Vec::new();
        let mut csv = String::from("trial,total_us,remaining_us,items\n");
        for trial in 1..=21 {
            let paths = vec![folder.path().join("sample-0000.txt")];
            let root = folder.path().to_owned();
            let start = Instant::now();
            let pending = prepare(Command::Menu(0), paths, root).unwrap();
            std::thread::sleep(Duration::from_millis(delay));
            let requested = Instant::now();
            let menu = pending.events.recv_blocking().unwrap().unwrap();
            let remaining = requested.elapsed().as_micros();
            let total = start.elapsed().as_micros();
            // SAFETY: pending keeps the worker's menu alive through this query.
            let count = unsafe { GetMenuItemCount(Some(HMENU(menu as _))) };
            assert!(count > 0);
            drop(pending);
            times.push(remaining);
            csv.push_str(&format!("{trial},{total},{remaining},{count}\n"));
            std::thread::sleep(Duration::from_millis(150));
        }
        if let Some(path) = std::env::var_os("IRA_MENU_CSV") {
            use std::io::Write;
            fs::File::create_new(path)
                .unwrap()
                .write_all(csv.as_bytes())
                .unwrap();
        }
        let first = times.remove(0);
        times.sort_unstable();
        println!(
            "Delay {delay} ms. Remaining (us): first {first}, median {}, p95 {}, max {}",
            (times[9] + times[10]) / 2,
            times[18],
            times[19]
        );
    }

    #[test]
    fn drag_data_exposes_original_paths_without_reading_file_contents() {
        use std::fs;
        let root = tempfile::tempdir().unwrap();
        let paths = ["ni\u{f1}o-\u{96ea}.txt", "large.bin", "folder"].map(|p| root.path().join(p));
        fs::write(&paths[0], b"original").unwrap();
        let large = fs::File::create(&paths[1]).unwrap();
        large.set_len(1 << 30).unwrap();
        fs::create_dir(&paths[2]).unwrap();

        // SAFETY: CF_HDROP uses HGLOBAL. Keep the medium alive while querying
        // UTF-16 lengths and paths, then release it in the same OLE apartment.
        let actual = unsafe {
            OleInitialize(None).unwrap();
            let data: IDataObject = selection(&paths)
                .unwrap()
                .BindToHandler(None, &BHID_DataObject)
                .unwrap();
            let result = crate::drop_target::read_paths(&data).unwrap();
            let single: IDataObject = selection(&paths[..1])
                .unwrap()
                .BindToHandler(None, &BHID_DataObject)
                .unwrap();
            assert_eq!(crate::drop_target::read_paths(&single).unwrap(), paths[..1]);
            drop(single);
            drop(data);
            OleUninitialize();
            result
        };
        assert_eq!(actual, paths);
        assert_eq!(fs::read(&paths[0]).unwrap(), b"original");
        assert_eq!(large.metadata().unwrap().len(), 1 << 30);
        assert!(paths[2].is_dir());
    }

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
