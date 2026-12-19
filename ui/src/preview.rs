use super::*;
use irafiles::{Location, Task, Thumbnail};
use std::{collections::HashMap, io::Read, os::windows::fs::MetadataExt, sync::Arc};

pub const TEXT_LIMIT: u64 = 64 * 1024;

pub enum Preview {
    Frames(JoinHandle<Result<RenderImage, String>>),
    Loading(Task<Arc<Thumbnail>>),
    Image(Arc<RenderImage>),
    Reading(JoinHandle<std::io::Result<Vec<document::Block>>>),
    Document(Vec<document::Block>),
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
                *self = match job.join() {
                    Ok(Ok(blocks)) if blocks.is_empty() => Self::Text("Empty file".into()),
                    Ok(Ok(blocks)) => Self::Document(blocks),
                    Ok(Err(e)) => Self::Text(e.to_string()),
                    Err(_) => Self::Text("Preview failed".into()),
                };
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
#[derive(Default)]
pub struct Pane {
    pub visible: bool,
    pub path: Option<PathBuf>,
    pub content: Option<Preview>,
    pub revision: usize,
    since: Option<std::time::Instant>,
    stale: bool,
}

impl Pane {
    // Let one outstanding read finish before starting another. Never display
    // its result once the selection has changed.
    fn update(&mut self, path: Option<&std::path::Path>, engine: &Engine) -> bool {
        if self.path.as_deref() != path {
            self.path = path.map(std::path::Path::to_path_buf);
            self.revision = self.revision.wrapping_add(1);
            self.since = path.map(|_| std::time::Instant::now());
            self.stale = true;
        }
        if self.content.as_mut().is_some_and(Preview::poll) {
            return true;
        }
        if self.stale {
            self.content = None;
            self.stale = false;
        }
        if let Some(start) = self.since {
            if start.elapsed() < Duration::from_millis(120) {
                return true;
            }
            self.since = None;
            if let Some(path) = self.path.clone() {
                self.content = Some(Self::load(path, engine));
                return true;
            }
        }
        false
    }

    fn load(path: PathBuf, engine: &Engine) -> Preview {
        let ext = path
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        if matches!(ext.as_str(), "pdf" | "mp4" | "avi" | "mkv" | "mov") {
            Preview::Frames(std::thread::spawn(move || {
                crate::media::render(&path, ext == "pdf").map_err(|e| e.to_string())
            }))
        } else if ext == "zip" {
            Preview::Reading(std::thread::spawn(move || {
                if path.symlink_metadata()?.file_attributes() & 0x400 != 0 {
                    return Err(std::io::Error::other("Links disabled"));
                }
                let file = std::fs::File::open(&path)?;
                let mut archive =
                    zip::ZipArchive::new(file).map_err(|e| std::io::Error::other(e.to_string()))?;
                let total = archive.len();
                let mut total_bytes = 0u64;
                let mut lines = Vec::new();
                for i in 0..total {
                    if let Ok(entry) = archive.by_index(i) {
                        total_bytes = total_bytes.saturating_add(entry.size());
                        if lines.len() < 200 {
                            lines.push(format!(
                                "- `{}` ({})",
                                entry.name(),
                                crate::browser::bytes(Some(entry.size()))
                            ));
                        }
                    }
                }
                let mut md = format!(
                    "# ZIP Archive\n\n{} entries · {} uncompressed\n\n",
                    total,
                    crate::browser::bytes(Some(total_bytes))
                );
                md.push_str(&lines.join("\n"));
                if total > 200 {
                    md.push_str(&format!("\n\n… and {} more entries", total - 200));
                }
                Ok(document::format(md, "md"))
            }))
        } else if media(&path) {
            engine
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
                    .take(TEXT_LIMIT)
                    .read_to_end(&mut bytes)?;
                if bytes.contains(&0) {
                    return Err(std::io::Error::other("Binary file"));
                }
                Ok(document::format(
                    String::from_utf8_lossy(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes))
                        .into_owned(),
                    &ext,
                ))
            }))
        }
    }
}

impl Explorer {
    pub fn poll_previews(&mut self) -> bool {
        let tab = &self.tabs[self.active];
        let path = tab
            .selected
            .and_then(|i| tab.entry(i))
            .filter(|entry| self.preview.visible && entry.kind == Kind::File)
            .map(|entry| entry.path.as_path());
        let mut busy = self.preview.update(path, &self.engine);
        busy |= self.report.as_mut().is_some_and(Preview::poll);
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

#[cfg(test)]
mod tests {
    use super::{Duration, Engine, Pane, Preview};

    #[test]
    fn pane_discards_previous_result_and_closes_without_reloading() {
        let engine = Engine::new(1 << 20, Duration::from_secs(8)).unwrap();
        let first = std::path::Path::new("one.md");
        let next = std::path::Path::new("two.rs");
        let mut pane = Pane {
            visible: true,
            path: Some(first.to_owned()),
            content: Some(Preview::Text("old result".into())),
            ..Default::default()
        };
        assert!(pane.update(Some(next), &engine));
        assert!(pane.content.is_none());
        assert_eq!(pane.path.as_deref(), Some(next));
        assert!(!pane.update(None, &engine));
        assert!(pane.since.is_none());
        assert!(pane.path.is_none());
    }
}
