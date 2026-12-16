use crate::{
    Engine, Location, Task,
    engine::{Lane, remote},
};
use std::{
    collections::VecDeque,
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, atomic::Ordering},
    time::SystemTime,
};
use windows::{
    Win32::{Foundation::SIZE, Graphics::Gdi::*, System::Com::*, UI::Shell::*},
    core::HSTRING,
};

/// Top-down BGRA thumbnail from a Windows thumbnail provider.
pub struct Thumbnail {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

#[derive(PartialEq)]
struct Key(PathBuf, u32, SystemTime, u64);
struct Store {
    items: VecDeque<(Key, Arc<Thumbnail>)>,
    budget: usize,
    bytes: usize,
    version: u64,
}
pub(crate) struct Previews {
    local: Lane,
    remote: Lane,
    cache: Arc<Mutex<Store>>,
}
impl Previews {
    pub fn new(budget: usize) -> io::Result<Self> {
        Ok(Self {
            local: Lane::new("preview", 2),
            remote: Lane::new("remote-preview", 1),
            cache: Arc::new(Mutex::new(Store {
                items: VecDeque::new(),
                budget,
                bytes: 0,
                version: 0,
            })),
        })
    }
    pub fn clear(&self) {
        let mut store = self.cache.lock().unwrap();
        store.items.clear();
        store.bytes = 0;
        store.version = store.version.wrapping_add(1);
    }
}

impl Engine {
    /// Decode an image or video thumbnail on a dedicated worker. Installed
    /// Windows providers determine format support. No icon fallback is used.
    pub fn thumbnail(
        &self,
        path: PathBuf,
        edge: u32,
        location: Location,
    ) -> io::Result<Task<Arc<Thumbnail>>> {
        if !path.is_absolute() || !(16..=1024).contains(&edge) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let lane = if remote(&path, location) {
            &self.previews.remote
        } else {
            &self.previews.local
        };
        let cache = self.previews.cache.clone();
        lane.submit(move |flag| {
            let version = cache.lock().unwrap().version;
            let meta = std::fs::symlink_metadata(&path)?;
            if !meta.is_file() || crate::index::is_link(&meta) {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            let key = Key(path, edge, meta.modified()?, meta.len());
            if let Some((_, image)) = cache.lock().unwrap().items.iter().find(|(k, _)| *k == key) {
                return Ok(image.clone());
            }
            let image = Arc::new(decode(&key.0, edge)?);
            let mut store = cache.lock().unwrap();
            let bytes = image.bgra.len();
            if version == store.version && bytes <= store.budget && !flag.load(Ordering::Acquire) {
                while store.bytes + bytes > store.budget || store.items.len() >= 256 {
                    store.bytes -= store.items.pop_back().unwrap().1.bgra.len();
                }
                store.items.push_front((key, image.clone()));
                store.bytes += bytes;
            }
            Ok(image)
        })
    }
}

struct Com;
impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: constructed once per successful initialization on this worker.
        unsafe {
            CoUninitialize();
        }
    }
}
struct Bitmap(HBITMAP);
impl Drop for Bitmap {
    fn drop(&mut self) {
        // SAFETY: the provider transferred ownership and the bitmap was never selected.
        unsafe {
            let _ = DeleteObject(self.0);
        }
    }
}
struct Dc(HDC);
impl Drop for Dc {
    fn drop(&mut self) {
        // SAFETY: this worker owns the compatible device context.
        unsafe {
            let _ = DeleteDC(self.0);
        }
    }
}

fn decode(path: &Path, edge: u32) -> io::Result<Thumbnail> {
    let name = HSTRING::from(path.as_os_str());
    // SAFETY: COM is initialized on the worker, the native path is terminated,
    // and the typed factory and bitmap are released before uninitialization.
    let (_com, bitmap) = unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED)
            .ok()
            .map_err(io::Error::other)?;
        let com = Com;
        let factory: IShellItemImageFactory =
            SHCreateItemFromParsingName(&name, None).map_err(io::Error::other)?;
        let bitmap = Bitmap(
            factory
                .GetImage(
                    SIZE {
                        cx: edge as i32,
                        cy: edge as i32,
                    },
                    SIIGBF_THUMBNAILONLY,
                )
                .map_err(io::Error::other)?,
        );
        (com, bitmap)
    };
    let mut desc = BITMAP::default();
    let len = std::mem::size_of::<BITMAP>() as i32;
    // SAFETY: desc has the requested BITMAP size, and the handle remains valid.
    if unsafe { GetObjectW(bitmap.0, len, Some((&raw mut desc).cast())) } != len
        || desc.bmWidth < 1
        || desc.bmHeight < 1
        || desc.bmWidth > edge as i32
        || desc.bmHeight > edge as i32
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let width = desc.bmWidth as u32;
    let height = desc.bmHeight as u32;
    let mut bgra = vec![0; (width * height * 4) as usize];
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: desc.bmWidth,
            biHeight: -desc.bmHeight,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: a null reference DC requests a memory DC owned by this thread.
    let dc = Dc(unsafe { CreateCompatibleDC(None) });
    if dc.0.is_invalid() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: dimensions are bounded to 1024 and match the 32-bit pixel buffer.
    // The bitmap is unselected, the header requests no palette, and all handles are live.
    if unsafe {
        GetDIBits(
            dc.0,
            bitmap.0,
            0,
            height,
            Some(bgra.as_mut_ptr().cast()),
            &mut info,
            DIB_RGB_COLORS,
        )
    } != height as i32
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(Thumbnail {
        width,
        height,
        bgra,
    })
}
