use super::*;
use irafiles::{Location, Task, Thumbnail};
use std::{collections::HashMap, io::Read, os::windows::fs::MetadataExt, sync::Arc};

pub enum Preview {
    Frames(JoinHandle<Result<RenderImage, String>>),
    Loading(Task<Arc<Thumbnail>>),
    Image(Arc<RenderImage>),
    Reading(JoinHandle<std::io::Result<String>>),
    Text(String),
}
pub type Thumbnails = HashMap<PathBuf, Preview>;

fn bitmap(source: &Thumbnail) -> Option<Arc<RenderImage>> {
    // GPUI consumes BGRA, matching the engine's top-down pixel buffer.
    let pixels = image::RgbaImage::from_raw(source.width, source.height, source.bgra.clone())?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])))
}
impl Preview {
    fn poll(&mut self) -> bool {
        match self {
            Self::Frames(job) if job.is_finished() => {
                let Self::Frames(job) = std::mem::replace(self, Self::Text(String::new())) else {
                    unreachable!()
                };
                *self = match job.join() {
                    Ok(Ok(img)) => Self::Image(Arc::new(img)),
                    Ok(Err(e)) => Self::Text(e),
                    Err(_) => Self::Text("Preview failed".into()),
                };
            }
            Self::Frames(_) => return true,
            Self::Loading(task) => match task.poll() {
                Ok(None) => return true,
                Ok(Some(t)) => {
                    *self = bitmap(&t)
                        .map(Self::Image)
                        .unwrap_or_else(|| Self::Text("Invalid thumbnail".into()))
                }
                Err(e) => *self = Self::Text(format!("Preview unavailable: {e}")),
            },
            Self::Reading(job) if job.is_finished() => {
                let Self::Reading(job) = std::mem::replace(self, Self::Text(String::new())) else {
                    unreachable!()
                };
                *self = Self::Text(match job.join() {
                    Ok(Ok(text)) => text,
                    Ok(Err(e)) => e.to_string(),
                    Err(_) => "Preview failed".into(),
                });
            }
            Self::Reading(_) => return true,
            _ => {}
        }
        false
    }
}
fn media(path: &std::path::Path) -> bool {
    matches!(
        path.extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase()
            .as_str(),
        "png"
            | "jpg"
            | "jpeg"
            | "bmp"
            | "gif"
            | "webp"
            | "mp4"
            | "avi"
            | "mkv"
            | "mov"
            | "pdf"
            | "tiff"
            | "heic"
    )
}
impl Explorer {
    pub fn look(&mut self) {
        let Some(entry) = self.tab().selected.and_then(|i| self.tab().entry(i)) else {
            return;
        };
        if entry.kind != Kind::File {
            return;
        }
        let path = entry.path.clone();
        let ext = path
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        self.preview = Some(
            if matches!(ext.as_str(), "pdf" | "mp4" | "avi" | "mkv" | "mov") {
                Preview::Frames(std::thread::spawn(move || {
                    crate::media::render(&path, ext == "pdf").map_err(|e| e.to_string())
                }))
            } else if media(&path) {
                self.engine
                    .thumbnail(path, 1024, Location::Local)
                    .map(Preview::Loading)
                    .unwrap_or_else(|e| Preview::Text(e.to_string()))
            } else {
                Preview::Reading(std::thread::spawn(move || {
                    if path.symlink_metadata()?.file_attributes() & 0x400 != 0 {
                        return Err(std::io::Error::other("Links disabled"));
                    }
                    let mut bytes = vec![];
                    std::fs::File::open(path)?
                        .take(65536)
                        .read_to_end(&mut bytes)?;
                    if bytes.contains(&0) {
                        return Ok("Binary file".into());
                    }
                    Ok(String::from_utf8_lossy(&bytes).into_owned())
                }))
            },
        );
    }
    pub fn poll_previews(&mut self) -> bool {
        let mut busy = self.preview.as_mut().is_some_and(Preview::poll);
        for thumb in self.thumbnails.values_mut() {
            busy |= thumb.poll();
        }
        busy
    }
    pub fn request_thumbnails(
        &mut self,
        pane: usize,
        range: std::ops::Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let t = &self.tabs[pane];
        if t.view.layout != Layout::Grid {
            return;
        }
        let visible: Vec<_> = range
            .filter_map(|i| t.entry(i))
            .filter(|e| e.kind == Kind::File && media(&e.path))
            .map(|e| e.path.clone())
            .collect();
        if self.thumbnails.len() > 192 {
            self.thumbnails.retain(|p, _| visible.contains(p));
        }
        let mut pending = self
            .thumbnails
            .values()
            .filter(|v| matches!(v, Preview::Loading(_)))
            .count();
        for path in visible {
            if pending >= 6 {
                break;
            }
            if !self.thumbnails.contains_key(&path)
                && let Ok(task) = self.engine.thumbnail(path.clone(), 128, Location::Local)
            {
                self.thumbnails.insert(path, Preview::Loading(task));
                pending += 1;
                cx.on_next_frame(window, |_, _, cx| cx.notify());
            }
        }
    }
}
