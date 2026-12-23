use irafiles::{Engine, Index, Kind, Location, Query, Task};
use std::{
    ffi::OsStr,
    path::PathBuf,
    sync::Arc,
    time::{Duration, SystemTime},
};

const PAGE: usize = 200;

struct ParsedQuery {
    contains: Option<String>,
    extension: Option<String>,
    kind: Option<Kind>,
    min_bytes: Option<u64>,
    max_bytes: Option<u64>,
    since: Option<SystemTime>,
}

fn parse_size(raw: &str) -> Option<u64> {
    let s = raw.trim().to_ascii_lowercase();
    let (num, mult) = if let Some(n) = s.strip_suffix("gb") {
        (n, 1024u64 * 1024 * 1024)
    } else if let Some(n) = s.strip_suffix("mb") {
        (n, 1024u64 * 1024)
    } else if let Some(n) = s.strip_suffix("kb") {
        (n, 1024u64)
    } else if let Some(n) = s.strip_suffix('b') {
        (n, 1u64)
    } else {
        (s.as_str(), 1u64)
    };
    num.parse::<u64>().ok()?.checked_mul(mult)
}

fn parse_query(raw: &str) -> ParsedQuery {
    let mut parsed = ParsedQuery {
        contains: None,
        extension: None,
        kind: None,
        min_bytes: None,
        max_bytes: None,
        since: None,
    };
    let mut free = Vec::new();
    for token in raw.split_whitespace() {
        if let Some(ext) = token.strip_prefix("ext:") {
            if !ext.is_empty() {
                parsed.extension = Some(ext.trim_start_matches('.').to_owned());
            }
        } else if let Some(kind) = token.strip_prefix("kind:") {
            parsed.kind = match kind.to_ascii_lowercase().as_str() {
                "file" | "files" => Some(Kind::File),
                "dir" | "folder" | "folders" => Some(Kind::Directory),
                "link" | "symlink" => Some(Kind::Symlink),
                _ => None,
            };
        } else if let Some(size) = token.strip_prefix("size:") {
            if let Some(v) = size.strip_prefix(">=").or_else(|| size.strip_prefix('>')) {
                parsed.min_bytes = parse_size(v);
            } else if let Some(v) = size.strip_prefix("<=").or_else(|| size.strip_prefix('<')) {
                parsed.max_bytes = parse_size(v);
            } else if let Some(v) = parse_size(size) {
                parsed.min_bytes = Some(v);
                parsed.max_bytes = Some(v);
            }
        } else if let Some(m) = token.strip_prefix("modified:") {
            let secs = match m.to_ascii_lowercase().as_str() {
                "today" => Some(86_400),
                "week" => Some(7 * 86_400),
                "month" => Some(30 * 86_400),
                _ => None,
            };
            if let Some(s) = secs {
                parsed.since = SystemTime::now().checked_sub(Duration::from_secs(s));
            }
        } else {
            free.push(token);
        }
    }
    if !free.is_empty() {
        parsed.contains = Some(free.join(" "));
    }
    parsed
}

#[derive(Default)]
pub struct Search {
    tracking: Option<Task<irafiles::TrackedIndex>>,
    tree: Option<irafiles::TrackedIndex>,
    live_root: Option<PathBuf>,
    building: Option<Task<Arc<Index>>>,
    index: Option<Arc<Index>>,
    pending: Option<Task<Vec<PathBuf>>>,
    query: String,
    offset: usize,
    pub more: bool,
    saved: bool,
    untracked: bool,
    usn: Option<bool>,
    pub hits: Vec<PathBuf>,
    pub error: Option<String>,
}

fn root_key(root: &std::path::Path) -> u64 {
    // Stable FNV-1a file name. The snapshot header is authoritative.
    root.as_os_str()
        .as_encoded_bytes()
        .iter()
        .fold(0xcbf29ce484222325, |h, &v| {
            (h ^ u64::from(v)).wrapping_mul(0x100000001b3)
        })
}
impl Search {
    pub fn start(&mut self, root: PathBuf, engine: &Arc<Engine>) {
        *self = Self::default();
        self.live_root = Some(root.clone());
        match engine.track(root, Location::Local) {
            Ok(task) => self.tracking = Some(task),
            Err(_) => self.fallback(engine),
        }
    }

    pub fn start_usn(&mut self, root: PathBuf, engine: &Arc<Engine>) {
        *self = Self::default();
        self.live_root = Some(root.clone());
        self.usn = Some(false);
        match engine.track_usn(root) {
            Ok(task) => self.tracking = Some(task),
            Err(_) => self.fallback(engine),
        }
    }

    fn fallback(&mut self, engine: &Engine) {
        self.untracked = true;
        self.index = None;
        self.pending = None;
        self.hits.clear();
        self.query.clear();
        self.more = false;
        self.offset = 0;
        if let Some(root) = self.live_root.take() {
            match engine.index(root, None, Location::Local, true) {
                Ok(task) => self.building = Some(task),
                Err(e) => self.error = Some(e.to_string()),
            }
        }
    }

    pub fn refresh(&mut self, engine: &Arc<Engine>) -> bool {
        let Some(tree) = self.tree.take() else {
            return false;
        };
        match engine.update(tree) {
            Ok(task) => self.tracking = Some(task),
            Err(_) => self.fallback(engine),
        }
        true
    }

    pub fn snapshot(&mut self, root: PathBuf, engine: &Engine, rebuild: bool) {
        *self = Self::default();
        self.saved = true;
        let result = (|| {
            let legacy = super::session::cache_path()?;
            let cache = legacy.with_file_name(format!("search-{:016x}.idx", root_key(&root)));
            // Index::load also checks the exact native root before returning results.
            let cache = if !rebuild && !cache.try_exists()? {
                legacy
            } else {
                cache
            };
            if rebuild {
                engine.save_index(root, cache)
            } else {
                engine.saved_index(root, cache)
            }
        })();
        match result {
            Ok(task) => self.building = Some(task),
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    pub fn previous(&self) -> bool {
        self.offset > 0
    }
    pub fn label(&self) -> String {
        if let Some(e) = &self.error {
            return e.clone();
        }
        let status = if self.saved {
            "Saved snapshot (may be stale) | "
        } else if self.untracked {
            "Live updates unavailable | "
        } else if self.usn == Some(true) {
            "USN | "
        } else if self.usn == Some(false) && self.ready() {
            "USN unavailable, full scans | "
        } else {
            ""
        };
        if !self.ready() {
            return format!("{status}Loading index...");
        }
        if self.pending.is_some() {
            return format!("{status}Searching...");
        }
        if self.hits.is_empty() {
            return format!("{status}0 results");
        }
        format!(
            "{status}Results {}-{}{}",
            self.offset + 1,
            self.offset + self.hits.len(),
            if self.more { " (more available)" } else { "" }
        )
    }

    pub fn page(&mut self, forward: bool, engine: &Engine) {
        if self.pending.is_some() || (forward && !self.more) || (!forward && !self.previous()) {
            return;
        }
        self.offset = if forward {
            self.offset + PAGE
        } else {
            self.offset - PAGE
        };
        self.request(engine);
    }

    fn request(&mut self, engine: &Engine) {
        self.pending = None;
        self.hits.clear();
        self.more = false;
        self.error = None;
        if let Some(index) = &self.index
            && !self.query.trim().is_empty()
        {
            let parsed = parse_query(&self.query);
            let q = Query {
                contains: parsed.contains.as_deref(),
                extension: parsed.extension.as_deref().map(OsStr::new),
                kind: parsed.kind,
                min_bytes: parsed.min_bytes,
                max_bytes: parsed.max_bytes,
                since: parsed.since,
                ..Default::default()
            };
            let task = if let Some(pat) = parsed.contains.as_deref()
                && (pat.contains('*') || pat.contains('?'))
            {
                engine.search_glob_page(
                    index.clone(),
                    Query {
                        contains: None,
                        ..q
                    },
                    pat,
                    true,
                    self.offset,
                    PAGE + 1,
                )
            } else {
                engine.search_page(index.clone(), q, self.offset, PAGE + 1)
            };
            match task {
                Ok(task) => self.pending = Some(task),
                Err(e) => self.error = Some(e.to_string()),
            }
        }
    }

    pub fn poll(&mut self, text: &str, engine: &Engine) -> bool {
        if let Some(task) = self.tracking.take() {
            match task.poll() {
                Ok(None) => self.tracking = Some(task),
                Ok(Some(tree)) => {
                    self.usn = self.usn.map(|_| tree.using_usn());
                    let snapshot = tree.snapshot();
                    if self
                        .index
                        .as_ref()
                        .is_none_or(|old| !Arc::ptr_eq(old, &snapshot))
                    {
                        self.index = Some(snapshot);
                        self.offset = 0;
                        self.query = text.into();
                        self.request(engine);
                    }
                    self.tree = Some(tree);
                }
                Err(_) => self.fallback(engine),
            }
        }
        if let Some(task) = self.building.take() {
            match task.poll() {
                Ok(None) => {
                    self.building = Some(task);
                    return true;
                }
                Ok(Some(index)) => self.index = Some(index),
                Err(e) => self.error = Some(e.to_string()),
            }
        }
        if self.ready() && self.query != text {
            self.query = text.into();
            self.offset = 0;
            self.request(engine);
        }
        if let Some(task) = self.pending.take() {
            match task.poll() {
                Ok(None) => {
                    self.pending = Some(task);
                    return true;
                }
                Ok(Some(mut paths)) => {
                    self.more = paths.len() > PAGE;
                    paths.truncate(PAGE);
                    self.hits = paths;
                }
                Err(e) => self.error = Some(e.to_string()),
            }
        }
        self.tracking.is_some()
    }
    pub fn ready(&self) -> bool {
        self.index.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    #[test]
    fn latest_query_wins() {
        let root = tempfile::tempdir().unwrap();
        let child = root.path().join("child");
        std::fs::create_dir(&child).unwrap();
        let path = child.join("nested.txt");
        std::fs::write(&path, b"data").unwrap();
        let engine = Arc::new(Engine::new(1 << 20, Duration::from_secs(8)).unwrap());
        let mut search = Search::default();
        search.start(root.path().to_owned(), &engine);
        search.poll("wrong", &engine);
        let start = Instant::now();
        while search.poll("nested", &engine) {
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(search.error, None);
        assert_eq!(search.hits, [path]);
        for i in 0..PAGE {
            std::fs::write(child.join(format!("nested-{i}")), b"").unwrap();
        }
        assert!(search.refresh(&engine));
        while search.poll("nested", &engine) {
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(search.more);
        assert_eq!(search.hits.len(), PAGE);
        search.page(true, &engine);
        while search.poll("nested", &engine) {
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(search.previous());
        assert!(!search.more);
        assert_eq!(search.hits.len(), 1);
    }

    #[test]
    fn parses_structured_filters_and_sizes() {
        let q = parse_query("ext:.rs kind:file size:>10kb size:<2mb modified:today report");
        assert_eq!(q.extension.as_deref(), Some("rs"));
        assert_eq!(q.kind, Some(Kind::File));
        assert_eq!(q.min_bytes, Some(10 * 1024));
        assert_eq!(q.max_bytes, Some(2 * 1024 * 1024));
        assert!(q.since.is_some());
        assert_eq!(q.contains.as_deref(), Some("report"));
    }
}
