//! GPUI 0.2.2 dereferences CF_HDROP as a pointer to a handle. A fixed
//! HGLOBAL then turns the DROPFILES header offset (20) into an invalid HDROP.
//! Replace only the OLE receiver and keep GPUI's normal hit testing.
use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{cell::Cell, ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf, rc::Rc};
use windows::{
    Win32::{
        Foundation::{E_FAIL, HWND, LPARAM, POINT, POINTL, S_OK, WPARAM},
        Graphics::Gdi::ScreenToClient,
        System::{
            Com::*,
            Ole::*,
            SystemServices::{MK_CONTROL, MK_SHIFT, MODIFIERKEYS_FLAGS},
        },
        UI::{
            Shell::{DragQueryFileW, HDROP},
            WindowsAndMessaging::{SendMessageW, WM_MOUSEMOVE},
        },
    },
    core::{Ref, Result, implement},
};

#[derive(Default)]
pub struct Receiver {
    pub active: Cell<bool>,
    pub pending: Cell<Option<Incoming>>,
}

pub struct Incoming {
    pub paths: Vec<PathBuf>,
    pub force_copy: bool,
    pub shift: bool,
}

fn format() -> FORMATETC {
    FORMATETC {
        cfFormat: CF_HDROP.0,
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
        ..Default::default()
    }
}

pub(super) fn read_paths(data: &IDataObject) -> Result<Vec<PathBuf>> {
    // SAFETY: GetData supplies an HGLOBAL for CF_HDROP. Pass the handle itself
    // to DragQueryFileW and release the medium once, including on read errors.
    unsafe {
        let mut medium = data.GetData(&format())?;
        let handle = HDROP(medium.u.hGlobal.0);
        let result = (|| {
            if handle.is_invalid() {
                return Err(E_FAIL.into());
            }
            let count = DragQueryFileW(handle, u32::MAX, None);
            if count == 0 {
                return Err(E_FAIL.into());
            }
            (0..count)
                .map(|i| {
                    let len = DragQueryFileW(handle, i, None);
                    let mut buf = vec![0; len as usize + 1];
                    if len == 0 || DragQueryFileW(handle, i, Some(&mut buf)) != len {
                        return Err(E_FAIL.into());
                    }
                    Ok(PathBuf::from(OsString::from_wide(&buf[..len as usize])))
                })
                .collect()
        })();
        ReleaseStgMedium(&mut medium);
        result
    }
}

#[implement(IDropTarget)]
struct Target {
    hwnd: HWND,
    receiver: Rc<Receiver>,
}

fn native_handle(window: &Window) -> Result<HWND> {
    let RawWindowHandle::Win32(raw) = HasWindowHandle::window_handle(window)
        .map_err(|_| E_FAIL)?
        .as_raw()
    else {
        return Err(E_FAIL.into());
    };
    Ok(HWND(raw.hwnd.get() as _))
}

pub fn install(window: &Window, receiver: Rc<Receiver>) -> Result<()> {
    let hwnd = native_handle(window)?;
    let target: IDropTarget = Target { hwnd, receiver }.into();
    // SAFETY: GPUI registered this live HWND on the current OLE thread.
    // Windows retains our target until GPUI revokes it on window destruction.
    unsafe {
        RevokeDragDrop(hwnd)?;
        RegisterDragDrop(hwnd, &target)
    }
}

impl Target {
    fn hit_test(&self, pt: POINTL) -> bool {
        let mut p = POINT { x: pt.x, y: pt.y };
        // SAFETY: OLE runs on our window thread. Send only coordinates to
        // this HWND. GPUI routes the move through its current virtualized
        // hitboxes synchronously, without synthesizing clicks or key input.
        unsafe {
            if !ScreenToClient(self.hwnd, &mut p).as_bool() {
                return false;
            }
            let packed = ((p.y as u16 as u32) << 16) | p.x as u16 as u32;
            SendMessageW(
                self.hwnd,
                WM_MOUSEMOVE,
                Some(WPARAM(0)),
                Some(LPARAM(packed as isize)),
            );
        }
        true
    }
}

#[allow(non_snake_case)]
impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        data: Ref<'_, IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        // SAFETY: OLE supplies the in/out effect and borrows the data for this callback.
        unsafe {
            self.receiver.active.set(false);
            let allowed = *effect;
            *effect = DROPEFFECT_NONE;
            if allowed.contains(DROPEFFECT_COPY)
                && data.ok()?.QueryGetData(&format()) == S_OK
                && self.hit_test(*pt)
            {
                self.receiver.active.set(true);
                *effect = DROPEFFECT_COPY;
            }
        }
        Ok(())
    }

    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        // SAFETY: OLE supplies a writable effect for this callback.
        unsafe {
            *effect = if self.receiver.active.get()
                && (*effect).contains(DROPEFFECT_COPY)
                && self.hit_test(*pt)
            {
                DROPEFFECT_COPY
            } else {
                DROPEFFECT_NONE
            };
        }
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        self.receiver.active.set(false);
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<'_, IDataObject>,
        keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        // SAFETY: OLE supplies a writable effect for this callback.
        let effect = unsafe { &mut *effect };
        let allowed = *effect;
        *effect = DROPEFFECT_NONE;
        if self.receiver.active.replace(false) && allowed.contains(DROPEFFECT_COPY) {
            let drop = Incoming {
                paths: read_paths(data.ok()?)?,
                // A copy-only source never authorizes moving its originals.
                force_copy: !allowed.contains(DROPEFFECT_MOVE) || keys.contains(MK_CONTROL),
                shift: keys.contains(MK_SHIFT),
            };
            self.receiver.pending.set(Some(drop));
            self.hit_test(*pt);
            if self.receiver.pending.take().is_none() {
                *effect = DROPEFFECT_COPY;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Engine, Explorer, shell};
    use gpui::{App, AppContext, Application, WindowOptions};
    use std::{fs, sync::Arc, time::Duration};
    use windows::Win32::{Graphics::Gdi::ClientToScreen, UI::Shell::BHID_DataObject};

    #[test]
    #[ignore = "opens a GPUI window on an interactive Windows desktop"]
    fn native_reentry_copies_once() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("target");
        fs::create_dir(&root).unwrap();
        let source = temp.path().join("sample-\u{96ea}.txt");
        fs::write(&source, b"original").unwrap();
        let copy = root.join(source.file_name().unwrap());
        let original = source.clone();
        Application::new().run(move |cx: &mut App| {
            let engine = Arc::new(Engine::new(64 << 20, Duration::from_secs(8)).unwrap());
            let handle = cx
                .open_window(WindowOptions::default(), |w, cx| {
                    cx.new(|cx| {
                        Explorer::new(
                            crate::browser::Tab::new(root, &engine),
                            engine,
                            false,
                            w,
                            cx,
                        )
                    })
                })
                .unwrap();
            cx.spawn(async move |cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(750))
                    .await;
                let (hwnd, receiver, scale, size) = handle
                    .update(cx, |this, w, _| {
                        (
                            native_handle(w).unwrap(),
                            this.incoming.clone(),
                            w.scale_factor(),
                            w.viewport_size(),
                        )
                    })
                    .unwrap();
                let mut p = POINT {
                    x: (f32::from(size.width) * scale * 0.7) as i32,
                    y: (f32::from(size.height) * scale * 0.6) as i32,
                };
                let target: IDropTarget = Target {
                    hwnd,
                    receiver: receiver.clone(),
                }
                .into();
                // SAFETY: GPUI initialized OLE on this thread. Only the test
                // window and the temporary source participate in these callbacks.
                unsafe {
                    assert!(ClientToScreen(hwnd, &mut p).as_bool());
                    let pt = POINTL { x: p.x, y: p.y };
                    let data: IDataObject = shell::selection(&[source])
                        .unwrap()
                        .BindToHandler(None, &BHID_DataObject)
                        .unwrap();
                    let mut effect = DROPEFFECT_MOVE;
                    target.DragEnter(&data, MK_SHIFT, pt, &mut effect).unwrap();
                    assert_eq!(effect, DROPEFFECT_NONE);
                    target.DragLeave().unwrap();
                    for _ in 0..3 {
                        effect = DROPEFFECT_COPY;
                        target.DragEnter(&data, MK_SHIFT, pt, &mut effect).unwrap();
                        target.DragOver(MK_SHIFT, pt, &mut effect).unwrap();
                        assert_eq!(effect, DROPEFFECT_COPY);
                        target.DragLeave().unwrap();
                        assert!(!receiver.active.get());
                    }
                    target.DragEnter(&data, MK_SHIFT, pt, &mut effect).unwrap();
                    target.Drop(&data, MK_SHIFT, pt, &mut effect).unwrap();
                    assert_eq!(effect, DROPEFFECT_COPY);
                    assert!(receiver.pending.take().is_none());
                    assert!(!receiver.active.get());
                }
                for _ in 0..50 {
                    cx.background_executor()
                        .timer(Duration::from_millis(100))
                        .await;
                    if handle
                        .update(cx, |this, _, _| this.jobs.is_empty())
                        .unwrap()
                    {
                        break;
                    }
                }
                cx.update(|cx| cx.quit()).unwrap();
            })
            .detach();
        });
        assert_eq!(fs::read(original).unwrap(), b"original");
        assert_eq!(fs::read(copy).unwrap(), b"original");
    }
}
