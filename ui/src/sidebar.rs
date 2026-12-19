//! Resizable left sidebar state: async expandable folder tree, collapsible
//! sections, and recent folders list.
use irafiles::{Engine, Folder, Kind, Location, Task};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::Arc,
};

pub const DEFAULT_WIDTH: f32 = 244.;
pub const MIN_WIDTH: f32 = 180.;
pub const MAX_WIDTH: f32 = 420.;
const MAX_DEPTH: usize = 16;
const MAX_CHILDREN: usize = 250;
const MAX_RECENT: usize = 6;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Section {
    QuickAccess = 0,
    Favorites = 1,
    Drives = 2,
    Recent = 3,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeRow {
    pub path: PathBuf,
    pub depth: usize,
    pub expanded: bool,
    pub loading: bool,
    pub error: Option<String>,
    /// Count of omitted subdirectories when a folder exceeds MAX_CHILDREN.
    pub overflow: usize,
}

pub struct Sidebar {
    pub visible: bool,
    pub width: f32,
    pub collapsed: [bool; 4],
    pub recent: VecDeque<PathBuf>,
    expanded: HashSet<PathBuf>,
    children: HashMap<PathBuf, (Vec<PathBuf>, usize)>,
    loading: HashMap<PathBuf, Task<Arc<Folder>>>,
    errors: HashMap<PathBuf, String>,
}

impl Default for Sidebar {
    fn default() -> Self {
        Self {
            visible: true,
            width: DEFAULT_WIDTH,
            collapsed: [false; 4],
            recent: VecDeque::new(),
            expanded: HashSet::new(),
            children: HashMap::new(),
            loading: HashMap::new(),
            errors: HashMap::new(),
        }
    }
}

impl Sidebar {
    pub fn toggle_section(&mut self, section: Section) {
        let idx = section as usize;
        self.collapsed[idx] = !self.collapsed[idx];
    }

    pub fn is_collapsed(&self, section: Section) -> bool {
        self.collapsed[section as usize]
    }

    pub fn is_expanded(&self, path: &Path) -> bool {
        self.expanded.contains(path)
    }

    pub fn is_loading(&self, path: &Path) -> bool {
        self.loading.contains_key(path)
    }

    pub fn record_recent(&mut self, path: &Path) {
        if !path.is_absolute() {
            return;
        }
        if let Some(pos) = self.recent.iter().position(|p| p == path) {
            self.recent.remove(pos);
        }
        self.recent.push_front(path.to_path_buf());
        while self.recent.len() > MAX_RECENT {
            self.recent.pop_back();
        }
    }

    pub fn toggle_expand(&mut self, path: PathBuf, engine: &Engine) {
        if self.expanded.remove(&path) {
            self.loading.remove(&path);
            return;
        }
        self.expand(path, engine);
    }

    pub fn expand(&mut self, path: PathBuf, engine: &Engine) {
        self.expanded.insert(path.clone());
        if !self.children.contains_key(&path) && !self.loading.contains_key(&path) {
            self.request(path, engine);
        }
    }

    /// Expand every ancestor down to `target` so it becomes visible in the tree.
    pub fn reveal(&mut self, target: &Path, engine: &Engine) {
        self.collapsed[Section::Drives as usize] = false;
        let mut ancestors: Vec<PathBuf> =
            target.ancestors().skip(1).map(Path::to_path_buf).collect();
        ancestors.reverse();
        for ancestor in ancestors {
            self.expand(ancestor, engine);
        }
    }

    pub fn collapse_all(&mut self) {
        self.expanded.clear();
        self.loading.clear();
    }

    pub fn refresh(&mut self, engine: &Engine) {
        self.children.clear();
        self.errors.clear();
        self.loading.clear();
        let active: Vec<PathBuf> = self.expanded.iter().cloned().collect();
        for path in active {
            self.request(path, engine);
        }
    }

    fn request(&mut self, path: PathBuf, engine: &Engine) {
        self.errors.remove(&path);
        match engine.open(path.clone(), Location::Local) {
            Ok(task) => {
                self.loading.insert(path, task);
            }
            Err(e) => {
                self.errors.insert(path, e.to_string());
            }
        }
    }

    /// Poll pending async folder loads. Returns (still_loading, completed_any).
    pub fn poll(&mut self, show_hidden: bool) -> (bool, bool) {
        if self.loading.is_empty() {
            return (false, false);
        }
        let mut completed = false;
        let pending: Vec<(PathBuf, Task<Arc<Folder>>)> = self.loading.drain().collect();
        for (path, task) in pending {
            match task.poll() {
                Ok(None) => {
                    self.loading.insert(path, task);
                }
                Ok(Some(folder)) => {
                    completed = true;
                    let mut dirs = Vec::new();
                    let mut overflow = 0usize;
                    for entry in folder.entries() {
                        if entry.kind != Kind::Directory {
                            continue;
                        }
                        if !show_hidden && entry.is_hidden() {
                            continue;
                        }
                        if dirs.len() < MAX_CHILDREN {
                            dirs.push(entry.path.clone());
                        } else {
                            overflow += 1;
                        }
                    }
                    self.children.insert(path, (dirs, overflow));
                }
                Err(e) => {
                    completed = true;
                    self.errors.insert(path, e.to_string());
                }
            }
        }
        (!self.loading.is_empty(), completed)
    }

    /// Flatten visible descendant tree rows under `root` (depth starts at 1).
    pub fn descendants(&self, root: &Path) -> Vec<TreeRow> {
        let mut out = Vec::new();
        if self.expanded.contains(root) {
            self.collect(root, 1, &mut out);
        }
        out
    }

    fn collect(&self, parent: &Path, depth: usize, out: &mut Vec<TreeRow>) {
        if depth > MAX_DEPTH {
            return;
        }
        if let Some((dirs, overflow)) = self.children.get(parent) {
            for child in dirs {
                let expanded = self.expanded.contains(child);
                let loading = self.loading.contains_key(child);
                let error = self.errors.get(child).cloned();
                let child_overflow = self.children.get(child).map_or(0, |(_, o)| *o);
                out.push(TreeRow {
                    path: child.clone(),
                    depth,
                    expanded,
                    loading,
                    error,
                    overflow: if expanded { child_overflow } else { 0 },
                });
                if expanded {
                    self.collect(child, depth + 1, out);
                }
            }
            if *overflow > 0
                && let Some(last) = out.last_mut()
            {
                last.overflow = *overflow;
            }
        }
    }

    pub fn root_error(&self, root: &Path) -> Option<&str> {
        self.errors.get(root).map(String::as_str)
    }

    pub fn root_overflow(&self, root: &Path) -> usize {
        self.children.get(root).map_or(0, |(_, o)| *o)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn async_tree_expands_reveals_and_tracks_recent() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("alpha");
        let b = a.join("beta");
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(dir.path().join("file.txt"), b"x").unwrap();

        let engine = Engine::new(1 << 20, Duration::from_secs(8)).unwrap();
        let mut sb = Sidebar::default();

        sb.record_recent(&a);
        sb.record_recent(&b);
        sb.record_recent(&a);
        assert_eq!(sb.recent.front(), Some(&a));
        assert_eq!(sb.recent.len(), 2);

        sb.expand(dir.path().to_path_buf(), &engine);
        let start = Instant::now();
        while sb.poll(true).0 {
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(2));
        }
        let rows = sb.descendants(dir.path());
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].path, a);
        assert_eq!(rows[0].depth, 1);

        sb.expand(a.clone(), &engine);
        while sb.poll(true).0 {
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(2));
        }
        let rows = sb.descendants(dir.path());
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].path, b);
        assert_eq!(rows[1].depth, 2);

        sb.collapse_all();
        assert!(sb.descendants(dir.path()).is_empty());
    }
}
