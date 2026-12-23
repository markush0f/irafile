use gpui::UniformListScrollHandle;
use irafiles::{Listing, Progressive, Watch};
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

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum GroupBy {
    #[default]
    None,
    Name,
    Modified,
    Type,
    Size,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DisplayRow {
    Header(String, usize),
    Entry(usize),
}

#[derive(Clone)]
pub struct View {
    pub layout: Layout,
    pub icon: u16,
    pub extensions: bool,
    pub hidden: bool,
    pub sort: Sort,
    pub descending: bool,
    /// Column widths: [Type, Size, Date Modified, Date Created].
    pub widths: [u16; 4],
    pub reversed: bool,
    pub show_modified: bool,
    pub show_created: bool,
    pub group_by: GroupBy,
    pub grid_columns: usize,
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
            widths: [120, 94, 138, 138],
            reversed: false,
            show_modified: true,
            show_created: false,
            group_by: GroupBy::None,
            grid_columns: 3,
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
    subscribing: Option<Task<irafiles::Subscription>>,
    events: Option<irafiles::Subscription>,
    fallback: bool,
    updating: Option<Task<Arc<Folder>>>,
    arming: Option<Task<Watch>>,
    pub reveal: Vec<PathBuf>,
    pub center_reveal: bool,
    restore: Option<UniformListScrollHandle>,
    folder: Option<Arc<Folder>>,
    pending: Option<Progressive>,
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
            subscribing: None,
            events: None,
            fallback: false,
            updating: None,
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
        self.subscribing = None;
        self.events = None;
        self.fallback = false;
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
        self.updating = None;
        self.folder = None;
        self.error = None;
        self.rows = None;
        self.clear_selection();
        self.filtering = None;
        self.scroll = UniformListScrollHandle::new();
        match engine.open_progressive(self.root.clone(), Location::Local) {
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
        if self.pending.is_some() {
            self.folder = None;
            return;
        }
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
    pub fn wait_for_listing(&self, ready: &async_channel::Sender<()>) {
        if let Some(stream) = &self.pending {
            let signal = ready.clone();
            stream.on_ready(move || {
                let _ = signal.try_send(());
            });
        }
    }
    pub fn needs_frame(&self) -> bool {
        self.updating.is_some() || self.filtering.is_some()
    }
    pub fn listen(&mut self, engine: &Engine, wake: &async_channel::Sender<()>) {
        if self.fallback || self.events.is_some() {
            return;
        }
        if self.subscribing.is_none() {
            let tx = wake.clone();
            match engine.subscribe(self.root.clone(), Location::Local, move || {
                let _ = tx.try_send(());
            }) {
                Ok(task) => self.subscribing = Some(task),
                Err(_) => {
                    self.fallback = true;
                    return;
                }
            }
        }
        match self.subscribing.as_ref().unwrap().poll() {
            Ok(None) => return,
            Ok(Some(subscription)) => {
                self.events = Some(subscription);
                // Keep the original signal until we check the handoff gap.
                if self.changed(engine) || self.watch.is_none() {
                    engine.invalidate_folder(&self.root);
                    self.refresh(engine);
                }
                self.watch = None;
                self.arming = None;
            }
            Err(_) => self.fallback = true,
        }
        self.subscribing = None;
    }

    pub fn apply_changes(
        &mut self,
        engine: &Engine,
        thumbs: &mut crate::preview::Thumbnails,
    ) -> bool {
        if self.busy() {
            return false;
        }
        let Some(events) = &self.events else {
            return false;
        };
        let changes = events.drain();
        if changes.stopped {
            self.events = None;
            self.fallback = true;
            self.arming = engine.watch(self.root.clone(), Location::Local, false).ok();
        }
        if !changes.rescan && !changes.stopped && changes.names.is_empty() {
            return false;
        }
        if !changes.rescan
            && !changes.stopped
            && self.error.is_none()
            && let Some(view) = self.folder.clone()
        {
            for name in &changes.names {
                thumbs.remove(&self.root.join(name));
            }
            if let Ok(task) = engine.reconcile_folder(view, changes) {
                self.updating = Some(task);
                return true;
            }
        }
        engine.invalidate_folder(&self.root);
        self.refresh(engine);
        thumbs.retain(|p, _| p.parent() != Some(&self.root));
        true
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
            .filter_map(|&i| self.entry(i).map(|e| e.path))
            .collect()
    }
    pub fn columns(&self) -> usize {
        if self.view.layout == Layout::Grid {
            self.view.grid_columns.max(1)
        } else {
            1
        }
    }

    pub fn update_grid_columns(&mut self, avail_width: f32) {
        if self.view.layout == Layout::Grid {
            let tile = (self.view.icon as f32 + 96.).max(120.);
            self.view.grid_columns = ((avail_width - 40.) / tile).floor().clamp(2., 8.) as usize;
        }
    }

    /// Build virtualizable grouped rows when GroupBy is active.
    pub fn display_rows(&self) -> Option<Vec<DisplayRow>> {
        if self.view.group_by == GroupBy::None || self.view.layout == Layout::Grid {
            return None;
        }
        let now = std::time::SystemTime::now();
        let mut buckets: Vec<(String, Vec<usize>)> = Vec::new();
        for i in 0..self.len() {
            let Some(entry) = self.entry(i) else {
                continue;
            };
            let key = group_key(&entry, self.view.group_by, now);
            if let Some((_, list)) = buckets.iter_mut().find(|(k, _)| k == &key) {
                list.push(i);
            } else {
                buckets.push((key, vec![i]));
            }
        }
        let mut out = Vec::with_capacity(self.len() + buckets.len());
        for (title, items) in buckets {
            let count = items.len();
            out.push(DisplayRow::Header(title, count));
            for i in items {
                out.push(DisplayRow::Entry(i));
            }
        }
        Some(out)
    }

    pub fn poll(&mut self, engine: &Engine) {
        if let Some(task) = &self.updating {
            match task.poll() {
                Ok(None) => return,
                Ok(Some(folder)) => {
                    self.updating = None;
                    self.restore = Some(self.scroll.clone());
                    self.reveal = self.paths();
                    self.folder = Some(folder);
                    self.filtering = None;
                    self.rows = None;
                    self.refilter(engine);
                }
                Err(_) => {
                    self.updating = None;
                    self.refresh(engine);
                    return;
                }
            }
        }
        if let Some(job) = &mut self.pending {
            match job.poll() {
                Ok(None) => return,
                Ok(Some(Listing::Initial(view) | Listing::Progress(view))) => {
                    if self.query.is_empty()
                        && self.view.hidden
                        && self.view.sort == Sort::Name
                        && !self.view.descending
                    {
                        self.folder = Some(view);
                    }
                    return;
                }
                Ok(Some(Listing::PartialError(view, error))) => {
                    self.pending = None;
                    self.folder = Some(view);
                    self.error = Some(format!("Incomplete listing: {error}"));
                    self.refilter(engine);
                }
                Ok(Some(Listing::Cancelled)) => {
                    self.pending = None;
                    self.folder = None;
                }
                Ok(Some(Listing::Complete(folder))) => {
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
                let paths: BTreeSet<_> = std::mem::take(&mut self.reveal)
                    .into_iter()
                    .filter(|p| p.parent() == Some(&self.root))
                    .filter_map(|p| p.file_name().map(ToOwned::to_owned))
                    .collect();
                for i in 0..self.len() {
                    if self.record(i).is_some_and(|e| paths.contains(e.name)) {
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
        self.pending.is_some() || self.needs_frame()
    }
    pub fn len(&self) -> usize {
        self.rows
            .as_ref()
            .map_or_else(|| self.folder.as_ref().map_or(0, |f| f.len()), Vec::len)
    }
    pub fn entry(&self, index: usize) -> Option<Entry> {
        Some(self.record(index)?.to_entry())
    }
    pub fn record(&self, index: usize) -> Option<irafiles::EntryRef<'_>> {
        let id = match &self.rows {
            Some(ids) => *ids.get(index)?,
            None => index,
        };
        self.folder.as_ref()?.entry(id)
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

pub fn format_time(time: Option<std::time::SystemTime>) -> String {
    let Some(time) = time else {
        return "—".into();
    };
    let Ok(dur) = time.duration_since(std::time::UNIX_EPOCH) else {
        return "—".into();
    };
    let secs = dur.as_secs();
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}")
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (y + i64::from(m <= 2), m as u32, d as u32)
}

fn group_key(entry: &Entry, group: GroupBy, now: std::time::SystemTime) -> String {
    match group {
        GroupBy::None => String::new(),
        GroupBy::Name => {
            let name = label(&entry.path);
            match name.chars().next() {
                Some(c) if c.is_ascii_alphabetic() => c.to_ascii_uppercase().to_string(),
                Some(c) if c.is_ascii_digit() => "0–9".into(),
                _ => "#".into(),
            }
        }
        GroupBy::Type => file_type(entry),
        GroupBy::Size => match entry.bytes {
            None => "Folders".into(),
            Some(0) => "Empty (0 B)".into(),
            Some(b) if b < 16 * 1024 => "Tiny (< 16 KB)".into(),
            Some(b) if b < 1024 * 1024 => "Small (< 1 MB)".into(),
            Some(b) if b < 128 * 1024 * 1024 => "Medium (< 128 MB)".into(),
            Some(_) => "Large (128 MB+)".into(),
        },
        GroupBy::Modified => match entry.modified.and_then(|t| now.duration_since(t).ok()) {
            None => "Unknown date".into(),
            Some(d) if d.as_secs() < 86_400 => "Today".into(),
            Some(d) if d.as_secs() < 2 * 86_400 => "Yesterday".into(),
            Some(d) if d.as_secs() < 7 * 86_400 => "Earlier this week".into(),
            Some(d) if d.as_secs() < 30 * 86_400 => "Earlier this month".into(),
            Some(_) => "Older".into(),
        },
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
        tab.view.group_by = GroupBy::Type;
        let rows = tab.display_rows().unwrap();
        assert!(
            rows.iter()
                .any(|r| matches!(r, DisplayRow::Header(t, 1) if t == "Folder"))
        );
        tab.view.layout = Layout::Grid;
        tab.update_grid_columns(900.);
        assert!(tab.columns() >= 4);
        assert_eq!(format_time(Some(std::time::UNIX_EPOCH)), "1970-01-01 00:00");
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
