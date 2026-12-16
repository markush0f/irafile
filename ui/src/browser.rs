use gpui::UniformListScrollHandle;
use irafiles::{Engine, Entry, Folder, Kind, Location, Task};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

pub use irafiles::FolderOrder as Sort;
#[derive(Clone, PartialEq, Eq)]
struct Filter {
    text: String,
    sort: Sort,
    descending: bool,
}

pub struct Tab {
    pub root: PathBuf,
    pub back: Vec<PathBuf>,
    pub forward: Vec<PathBuf>,
    pub selected: Option<usize>,
    pub error: Option<String>,
    pub scroll: UniformListScrollHandle,
    pub query: String,
    pub sort: Sort,
    pub descending: bool,
    folder: Option<Arc<Folder>>,
    pending: Option<Task<Arc<Folder>>>,
    rows: Option<Vec<usize>>,
    filtering: Option<(Filter, Task<Vec<usize>>)>,
}

impl Tab {
    pub fn new(root: PathBuf, engine: &Engine) -> Self {
        let mut tab = Self {
            root,
            back: vec![],
            forward: vec![],
            selected: None,
            error: None,
            scroll: UniformListScrollHandle::new(),
            query: String::new(),
            sort: Sort::Name,
            descending: false,
            folder: None,
            pending: None,
            rows: None,
            filtering: None,
        };
        tab.load(engine);
        tab
    }

    pub fn navigate(&mut self, path: PathBuf, engine: &Engine) {
        if path == self.root {
            return;
        }
        self.back.push(std::mem::replace(&mut self.root, path));
        self.forward.clear();
        self.load(engine);
    }

    pub fn history(&mut self, back: bool, engine: &Engine) {
        let (from, to) = if back {
            (&mut self.back, &mut self.forward)
        } else {
            (&mut self.forward, &mut self.back)
        };
        if let Some(path) = from.pop() {
            to.push(std::mem::replace(&mut self.root, path));
            self.load(engine);
        }
    }

    pub fn load(&mut self, engine: &Engine) {
        self.pending = None;
        self.folder = None;
        self.error = None;
        self.query.clear();
        self.rows = None;
        self.selected = None;
        self.filtering = None;
        self.scroll = UniformListScrollHandle::new();
        match engine.open(self.root.clone(), Location::Local) {
            Ok(task) => self.pending = Some(task),
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    fn filter(&self) -> Filter {
        Filter {
            text: self.query.clone(),
            sort: self.sort,
            descending: self.descending,
        }
    }

    pub fn refilter(&mut self, engine: &Engine) {
        self.selected = None;
        self.scroll = UniformListScrollHandle::new();
        let Some(folder) = self.folder.clone() else {
            return;
        };
        if self.filtering.is_some() {
            return;
        }
        if self.query.is_empty() && self.sort == Sort::Name && !self.descending {
            self.rows = None;
            return;
        }
        let filter = self.filter();
        // Keep only one running computation per tab. Edits are coalesced in poll.
        match engine.filter_folder(folder, filter.text.clone(), filter.sort, filter.descending) {
            Ok(task) => self.filtering = Some((filter, task)),
            Err(e) => self.error = Some(e.to_string()),
        }
    }
    pub fn poll(&mut self, engine: &Engine) {
        if let Some(job) = &self.pending {
            match job.poll() {
                Ok(None) => return,
                Ok(Some(folder)) => {
                    self.pending = None;
                    self.folder = Some(folder);
                    self.refilter(engine);
                }
                Err(error) => {
                    self.pending = None;
                    self.error = Some(error.to_string());
                }
            }
        }
        if let Some((filter, task)) = self.filtering.take() {
            match task.poll() {
                Ok(None) => self.filtering = Some((filter, task)),
                Ok(Some(ids)) if filter == self.filter() => {
                    self.rows = Some(ids);
                    self.selected = None;
                }
                Ok(Some(_)) => self.refilter(engine),
                Err(e) => self.error = Some(e.to_string()),
            }
        }
    }
    pub fn busy(&self) -> bool {
        self.pending.is_some() || self.filtering.is_some()
    }
    pub fn len(&self) -> usize {
        self.rows.as_ref().map_or_else(
            || self.folder.as_ref().map_or(0, |f| f.entries().len()),
            Vec::len,
        )
    }
    pub fn entry(&self, index: usize) -> Option<&Entry> {
        let id = match &self.rows {
            Some(ids) => *ids.get(index)?,
            None => index,
        };
        self.folder.as_ref()?.entries().get(id)
    }
}

pub fn label(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

pub fn bytes(n: Option<u64>) -> String {
    let Some(n) = n else { return "—".into() };
    if n < 1024 {
        return format!("{n} B");
    }
    let mut value = n as f64;
    let mut unit = "B";
    for next in ["KB", "MB", "GB", "TB", "PB", "EB"] {
        if value < 1024.0 {
            break;
        }
        value /= 1024.;
        unit = next;
    }
    format!("{value:.1} {unit}")
}

pub fn file_type(entry: &Entry) -> String {
    match entry.kind {
        Kind::Directory => "Folder".into(),
        Kind::File => entry
            .path
            .extension()
            .map(|ext| format!("{} file", ext.to_string_lossy().to_uppercase()))
            .unwrap_or_else(|| "File".into()),
        Kind::Symlink => "Link".into(),
        Kind::Other => "Other".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        time::{Duration, Instant},
    };

    fn settle(tab: &mut Tab, engine: &Engine) {
        let start = Instant::now();
        while tab.busy() {
            assert!(start.elapsed() < Duration::from_secs(8));
            tab.poll(engine);
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn tab_rejects_stale_results_and_keeps_navigation_local() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_owned();
        let child = root.join("folder");
        fs::create_dir(&child).unwrap();
        fs::write(root.join("alpha.txt"), b"hello").unwrap();
        fs::write(root.join("beta.rs"), b"code").unwrap();
        let engine = Engine::new(1 << 20, Duration::from_secs(8)).unwrap();
        let mut tab = Tab::new(root.clone(), &engine);
        settle(&mut tab, &engine);
        assert_eq!(tab.len(), 3);
        tab.query = "alpha".into();
        tab.refilter(&engine);
        tab.query = ".RS".into();
        tab.refilter(&engine);
        settle(&mut tab, &engine);
        assert_eq!(tab.len(), 1);
        assert_eq!(label(&tab.entry(0).unwrap().path), "beta.rs");
        tab.navigate(child.clone(), &engine);
        settle(&mut tab, &engine);
        assert_eq!(tab.len(), 0);
        assert!(tab.error.is_none());
        tab.history(true, &engine);
        settle(&mut tab, &engine);
        assert_eq!(tab.root, root);
        assert_eq!(tab.len(), 3);
        tab.history(false, &engine);
        assert_eq!(tab.root, child);
        tab.navigate(root.join("missing"), &engine);
        settle(&mut tab, &engine);
        assert!(tab.error.is_some());
        assert_eq!(tab.len(), 0);
    }
}
