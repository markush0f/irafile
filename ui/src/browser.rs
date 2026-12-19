use gpui::UniformListScrollHandle;
use irafiles::Watch;
use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_TAB_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Layout {
    #[default]
    Details,
    List,
    Grid,
}
#[derive(Clone)]
pub struct View {
    pub layout: Layout,
    pub icon: u16,
    pub extensions: bool,
    pub hidden: bool,
    pub sort: Sort,
    pub descending: bool,
    pub widths: [u16; 2],
    pub reversed: bool,
}
impl Default for View {
    fn default() -> Self {
        Self {
            layout: Layout::Details,
            icon: 18,
            extensions: true,
            hidden: true,
            sort: Sort::Name,
            descending: false,
            widths: [120, 94],
            reversed: false,
        }
    }
}

use irafiles::{Engine, Entry, Folder, Kind, Location, Task};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

pub use irafiles::FolderOrder as Sort;
#[derive(Clone, PartialEq, Eq)]
struct Filter {
    text: String,
    hidden: bool,
    sort: Sort,
    descending: bool,
}

pub struct Tab {
    pub id: u64,
    pub root: PathBuf,
    pub back: Vec<PathBuf>,
    pub forward: Vec<PathBuf>,
    pub selected: Option<usize>,
    pub error: Option<String>,
    pub scroll: UniformListScrollHandle,
    pub query: String,
    pub view: View,
    saved: HashMap<PathBuf, (View, UniformListScrollHandle)>,
    pub marked: BTreeSet<usize>,
    anchor: Option<usize>,
    watch: Option<Watch>,
    arming: Option<Task<Watch>>,
    pub reveal: Vec<PathBuf>,
    pub center_reveal: bool,
    restore: Option<UniformListScrollHandle>,
    folder: Option<Arc<Folder>>,
    pending: Option<Task<Arc<Folder>>>,
    rows: Option<Vec<usize>>,
    filtering: Option<(Filter, Task<Vec<usize>>)>,
}

impl Tab {
    pub fn new(root: PathBuf, engine: &Engine) -> Self {
        let mut tab = Self {
            id: NEXT_TAB_ID.fetch_add(1, Ordering::Relaxed),
            root,
            back: vec![],
            forward: vec![],
            selected: None,
            error: None,
            scroll: UniformListScrollHandle::new(),
            query: String::new(),
            view: View::default(),
            saved: HashMap::new(),
            marked: BTreeSet::new(),
            anchor: None,
            watch: None,
            arming: None,
            reveal: vec![],
            center_reveal: false,
            restore: None,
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
        self.remember();
        self.back.push(std::mem::replace(&mut self.root, path));
        self.forward.clear();
        self.load(engine);
    }

    pub fn history(&mut self, back: bool, engine: &Engine) {
        self.remember();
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
        (self.view, self.restore) = self
            .saved
            .get(&self.root)
            .map(|(v, s)| (v.clone(), Some(s.clone())))
            .unwrap_or_default();
        self.reveal.clear();
        self.center_reveal = false;
        self.watch = None;
        self.arming = engine.watch(self.root.clone(), Location::Local, false).ok();
        self.query.clear();
        self.reload(engine);
    }

    fn remember(&mut self) {
        self.saved
            .insert(self.root.clone(), (self.view.clone(), self.scroll.clone()));
    }

    pub fn refresh(&mut self, engine: &Engine) {
        self.restore = Some(self.scroll.clone());
        if self.reveal.is_empty() {
            self.reveal = self.paths();
        }
        self.reload(engine);
    }

    fn reload(&mut self, engine: &Engine) {
        self.pending = None;
        self.folder = None;
        self.error = None;
        self.rows = None;
        self.clear_selection();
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
            sort: self.view.sort,
            hidden: self.view.hidden,
            descending: self.view.descending,
        }
    }

    pub fn refilter(&mut self, engine: &Engine) {
        self.clear_selection();
        self.scroll = UniformListScrollHandle::new();
        let Some(folder) = self.folder.clone() else {
            return;
        };
        if self.filtering.is_some() {
            return;
        }
        if self.query.is_empty()
            && self.view.hidden
            && self.view.sort == Sort::Name
            && !self.view.descending
        {
            self.rows = None;
            return;
        }
        let filter = self.filter();
        // Keep only one running computation per tab. Edits are coalesced in poll.
        match engine.folder_view(
            folder,
            filter.text.clone(),
            filter.sort,
            filter.descending,
            filter.hidden,
        ) {
            Ok(task) => self.filtering = Some((filter, task)),
            Err(e) => self.error = Some(e.to_string()),
        }
    }
    pub fn changed(&mut self, engine: &Engine) -> bool {
        if let Some(task) = &self.arming {
            match task.poll() {
                Ok(None) => return false,
                Ok(Some(w)) => {
                    self.watch = Some(w);
                    self.arming = None;
                }
                Err(e) => {
                    self.arming = None;
                    self.error = Some(format!("Watch unavailable: {e}"));
                }
            }
        }
        if let Some(w) = &mut self.watch {
            match engine.poll_changes(w) {
                Ok(result) => return result,
                Err(e) => {
                    self.watch = None;
                    self.error = Some(format!("Watch stopped: {e}"));
                }
            }
        }
        false
    }

    pub fn clear_selection(&mut self) {
        self.selected = None;
        self.anchor = None;
        self.marked.clear();
    }
    pub fn select(&mut self, i: usize, ctrl: bool, shift: bool) {
        if i >= self.len() || self.busy() {
            return;
        }
        if !ctrl {
            self.marked.clear();
        }
        if shift {
            let a = *self.anchor.get_or_insert(i);
            self.marked.extend(a.min(i)..=a.max(i));
        } else {
            self.anchor = Some(i);
            if !self.marked.insert(i) {
                self.marked.remove(&i);
            }
        }
        self.selected = if self.marked.contains(&i) {
            Some(i)
        } else {
            self.marked.last().copied()
        };
    }
    pub fn paths(&self) -> Vec<PathBuf> {
        self.marked
            .iter()
            .filter_map(|&i| self.entry(i).map(|e| e.path.clone()))
            .collect()
    }
    pub fn columns(&self) -> usize {
        if self.view.layout == Layout::Grid {
            3
        } else {
            1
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
                    self.clear_selection();
                }
                Ok(Some(_)) => self.refilter(engine),
                Err(e) => self.error = Some(e.to_string()),
            }
        }
        if !self.busy() {
            let restore = self.restore.take();
            if let Some(scroll) = restore {
                self.scroll = scroll;
            }
            if !self.reveal.is_empty() {
                let paths: BTreeSet<_> = std::mem::take(&mut self.reveal).into_iter().collect();
                for i in 0..self.len() {
                    if self.entry(i).is_some_and(|e| paths.contains(&e.path)) {
                        self.select(i, true, false);
                    }
                }
                if std::mem::take(&mut self.center_reveal)
                    && let Some(i) = self.selected
                {
                    self.scroll
                        .scroll_to_item(i / self.columns(), gpui::ScrollStrategy::Center);
                }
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
        tab.select(0, false, false);
        tab.select(2, true, false);
        assert_eq!(tab.paths().len(), 2);
        tab.select(0, false, true);
        assert_eq!(tab.paths().len(), 3);
        tab.select(1, true, false);
        assert_eq!(tab.paths().len(), 2);
        let selected = tab.paths();
        tab.refresh(&engine);
        settle(&mut tab, &engine);
        assert_eq!(tab.paths(), selected);
        tab.view.sort = Sort::Extension;
        tab.refilter(&engine);
        settle(&mut tab, &engine);
        assert!(tab.marked.is_empty());
        assert_eq!(label(&tab.entry(1).unwrap().path), "beta.rs");
        tab.view.sort = Sort::Modified;
        tab.refilter(&engine);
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
    #[test]
    fn watch_refresh_preserves_filter_and_selection() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("first.txt");
        fs::write(&file, b"first").unwrap();
        let engine = Engine::new(1 << 20, Duration::from_secs(8)).unwrap();
        let mut tab = Tab::new(dir.path().to_owned(), &engine);
        settle(&mut tab, &engine);
        let start = Instant::now();
        while tab.arming.is_some() {
            tab.changed(&engine);
            assert!(start.elapsed() < Duration::from_secs(8));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(tab.watch.is_some());
        tab.query = ".txt".into();
        tab.refilter(&engine);
        settle(&mut tab, &engine);
        tab.select(0, false, false);
        fs::write(dir.path().join("a.txt"), b"second").unwrap();
        while !tab.changed(&engine) {
            assert!(start.elapsed() < Duration::from_secs(8));
            std::thread::sleep(Duration::from_millis(5));
        }
        tab.refresh(&engine);
        settle(&mut tab, &engine);
        assert_eq!(tab.query, ".txt");
        assert_eq!(tab.len(), 2);
        assert_eq!(tab.paths(), [file]);
    }
}
