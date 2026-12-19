#![windows_subsystem = "windows"]
mod browser;
mod commands;
mod document;
mod drag;
mod files;
mod media;
mod platform;
mod preview;
mod search;
mod session;
mod shell;
mod transfer;
mod view;
use browser::Layout;
use commands::Outcome;
use shell::Command;

use browser::{Sort, Tab};
use gpui::{prelude::*, *};
use irafiles::{Engine, Kind};
use platform::Place;
use std::{path::PathBuf, thread::JoinHandle, time::Duration};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Edit {
    None,
    Search,
    Address,
    Palette,
    Indexed,
    Create(bool),
    Rename,
    Zip,
    Confirm(Command),
}

// Suppress selection fade during held-key repeats so GPUI stays idle-friendly.
const SELECT_REPEAT_WINDOW: std::time::Duration = std::time::Duration::from_millis(80);

#[derive(Default)]
struct SelectMotion {
    last: Option<std::time::Instant>,
    seq: u64,
    animate: bool,
}

impl SelectMotion {
    fn record(&mut self, now: std::time::Instant) -> bool {
        let rapid = self
            .last
            .is_some_and(|prev| now.saturating_duration_since(prev) < SELECT_REPEAT_WINDOW);
        self.last = Some(now);
        if rapid {
            self.animate = false;
        } else {
            self.seq = self.seq.wrapping_add(1).max(1);
            self.animate = true;
        }
        self.animate
    }
}

struct Explorer {
    rail: Entity<view::Navigation>,
    header: Entity<view::Navigation>,
    search: search::Search,
    hover: Option<drag::Hover>,
    marquee: Option<(usize, Point<Pixels>, Point<Pixels>)>,
    transfers: Vec<transfer::Transfer>,
    jobs: Vec<JoinHandle<std::io::Result<Outcome>>>,
    undo: Vec<files::Batch>,
    redo: Vec<files::Batch>,
    cut: std::collections::HashSet<PathBuf>,
    sequence: u32,
    favorites: Vec<Place>,
    closed: Vec<PathBuf>,
    side: Option<usize>,
    input: String,
    targets: Vec<PathBuf>,
    directories: Vec<bool>,
    preview: preview::Pane,
    report: Option<preview::Preview>,
    thumbnails: preview::Thumbnails,
    engine: std::sync::Arc<Engine>,
    focus: FocusHandle,
    tabs: Vec<Tab>,
    active: usize,
    title_root: PathBuf,
    motion: bool,
    opened_tab: Option<u64>,
    tab_switch: u64,
    drop_pulse: Option<(PathBuf, u64)>,
    select_motion: SelectMotion,
    busy_since: Option<std::time::Instant>,
    copied: bool,
    show_details: bool,
    pins: Vec<Place>,
    drives: Vec<Place>,
    edit: Edit,
    address: String,
    completion: Option<irafiles::Task<std::sync::Arc<irafiles::Folder>>>,
    replace: bool,
    opening: Option<JoinHandle<Result<(), String>>>,
    message: Option<String>,
}

#[derive(Clone)]
enum Action {
    Visit(PathBuf),
    Reveal(PathBuf),
    Page(bool),
    Snapshot(bool),
    Usn,
    Back,
    Forward,
    Parent,
    Refresh,
    NewTab,
    Close(usize),
    Switch(usize),
    Search,
    Address,
    Reset,
    CopyPath,
    ToggleDetails,
    ToggleMotion,
    Order(Sort),
    Activate(usize),
    Select(usize, bool, bool),
    All,
    Reopen,
    Tab(PathBuf),
    MoveTab(usize, usize),
    Favorite,
    Split,
    Terminal,
    Complete,
    Layout(Layout),
    Zoom(i16),
    Hidden,
    Extensions,
    SwapColumns,
    Width(usize, i16),
    Prompt(Edit),
    Submit,
    Cancel,
    Undo(bool),
    Shell(Command),
    Extract,
    VerifyCopy,
    Report(commands::Report),
    SyncTree,
    CopyMissing,
    RetryMissing,
    MoveSelection,
    Control(usize, bool),
    Preview,
    DropFiles(Vec<PathBuf>, PathBuf),
}

impl Explorer {
    fn new(root: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window);
        let engine =
            Engine::new(64 << 20, Duration::from_secs(8)).expect("Failed to initialize engine");
        let (pins, drives) = platform::places();
        let tabs = vec![Tab::new(root.clone(), &engine)];
        let owner = cx.weak_entity();
        let mut this = Self {
            rail: cx.new(|_| view::Navigation::Rail(owner.clone())),
            header: cx.new(|_| view::Navigation::Header(owner)),
            search: Default::default(),
            hover: None,
            marquee: None,
            transfers: vec![],
            jobs: vec![],
            undo: vec![],
            redo: vec![],
            cut: Default::default(),
            sequence: 0,
            favorites: vec![],
            closed: vec![],
            side: None,
            input: String::new(),
            targets: vec![],
            directories: vec![],
            preview: Default::default(),
            report: None,
            thumbnails: Default::default(),
            engine: std::sync::Arc::new(engine),
            focus,
            tabs,
            active: 0,
            title_root: root,
            motion: platform::animations_enabled(),
            opened_tab: None,
            tab_switch: 0,
            drop_pulse: None,
            select_motion: SelectMotion::default(),
            busy_since: None,
            copied: false,
            show_details: false,
            pins,
            drives,
            edit: Edit::None,
            address: String::new(),
            completion: None,
            replace: false,
            opening: None,
            message: None,
        };
        this.restore();
        let weak = cx.weak_entity();
        window.on_window_should_close(cx, move |_, app| {
            weak.update(app, |this, cx| this.close_ready(cx))
                .unwrap_or(true)
        });
        window.set_window_title(&browser::label(&this.tab().root));
        this.title_root = this.tab().root.clone();
        cx.spawn(async move |weak, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(450))
                    .await;
                if weak.update(cx, |this, cx| this.tick(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        this
    }

    fn tab(&self) -> &Tab {
        &self.tabs[self.active]
    }
    fn action(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window);
        self.completion = None;
        if let Action::Page(forward) = action {
            self.search.page(forward, &self.engine);
            cx.notify();
            return;
        }
        self.report = None;
        let edit = self.edit;
        // Selection and overlay frames reuse both navigation surfaces.
        if !matches!(
            action,
            Action::Select(..)
                | Action::All
                | Action::Split
                | Action::Preview
                | Action::Cancel
                | Action::Prompt(_)
                | Action::Control(..)
        ) || matches!(edit, Edit::Search | Edit::Address)
            || (matches!(action, Action::Split) && self.tabs.len() == 1)
            || self.title_root != self.tab().root
        {
            self.notify_navigation(cx);
        }
        if edit == Edit::Indexed && !matches!(action, Action::Submit) {
            self.search = Default::default();
        }
        self.edit = Edit::None;
        self.message = None;
        self.copied = false;
        self.replace = false;
        let tab = &mut self.tabs[self.active];
        // Switching existing tabs should never start a frame loop.
        match action {
            Action::Page(_) => unreachable!(),
            Action::Usn => {
                self.input.clear();
                self.edit = Edit::Indexed;
                self.search.start_usn(tab.root.clone(), &self.engine);
            }
            Action::Snapshot(rebuild) => {
                self.input.clear();
                self.edit = Edit::Indexed;
                self.search
                    .snapshot(tab.root.clone(), &self.engine, rebuild);
            }
            Action::Reveal(path) => {
                if let Some(parent) = path.parent() {
                    tab.navigate(parent.to_owned(), &self.engine);
                    tab.query.clear();
                    tab.reveal = vec![path];
                    tab.center_reveal = true;
                    tab.refresh(&self.engine);
                }
            }
            Action::Visit(path) => tab.navigate(path, &self.engine),
            Action::Back => tab.history(true, &self.engine),
            Action::Forward => tab.history(false, &self.engine),
            Action::Parent => {
                if let Some(path) = tab.root.parent() {
                    tab.navigate(path.to_owned(), &self.engine);
                }
            }
            Action::Refresh => {
                self.engine.invalidate();
                self.thumbnails.clear();
                self.drives = platform::places().1;
                tab.refresh(&self.engine);
            }
            Action::NewTab => {
                let created = Tab::new(tab.root.clone(), &self.engine);
                self.opened_tab = Some(created.id);
                self.tabs.push(created);
                self.active = self.tabs.len() - 1;
                self.tab_switch = self.tab_switch.wrapping_add(1).max(1);
            }
            Action::Close(i) => {
                if self.tabs.len() == 1 {
                    if self.close_ready(cx) {
                        window.remove_window();
                    }
                    return;
                }
                self.side = None;
                self.closed.push(self.tabs.remove(i).root);
                if self.active > i {
                    self.active -= 1;
                }
                self.active = self.active.min(self.tabs.len() - 1);
            }
            Action::Switch(i) => self.switch(i, cx),
            Action::Search => {
                self.edit = Edit::Search;
                self.replace = true;
            }
            Action::Address => {
                self.address = tab.root.to_string_lossy().into_owned();
                self.edit = Edit::Address;
                self.replace = true;
            }
            Action::Reset => {
                tab.query.clear();
                tab.refilter(&self.engine);
            }
            Action::CopyPath => {
                let path = tab
                    .selected
                    .and_then(|i| tab.entry(i))
                    .map(|e| &e.path)
                    .unwrap_or(&tab.root);
                cx.write_to_clipboard(ClipboardItem::new_string(
                    path.to_string_lossy().into_owned(),
                ));
                self.copied = true;
                self.message = Some("Path copied".into());
            }
            Action::ToggleMotion => {
                self.motion = !self.motion;
                self.message = Some(
                    if self.motion {
                        "Animations on"
                    } else {
                        "Animations off"
                    }
                    .into(),
                );
            }
            Action::ToggleDetails => self.show_details = !self.show_details,
            Action::Order(sort) => {
                tab.view.descending = if sort == tab.view.sort {
                    !tab.view.descending
                } else {
                    sort == Sort::Size
                };
                tab.view.sort = sort;
                tab.refilter(&self.engine);
            }
            Action::Select(i, ctrl, shift) => {
                let before = tab.selected;
                tab.select(i, ctrl, shift);
                if tab.selected != before {
                    self.select_motion.record(std::time::Instant::now());
                }
            }
            Action::All => {
                if !tab.busy() && tab.len() > 0 {
                    tab.select(0, false, false);
                    tab.select(tab.len() - 1, false, true);
                }
            }
            Action::Reopen => {
                if let Some(path) = self.closed.pop() {
                    self.action(Action::Tab(path), window, cx);
                }
            }
            Action::Tab(path) => {
                let created = Tab::new(path, &self.engine);
                self.opened_tab = Some(created.id);
                self.tabs.push(created);
                self.active = self.tabs.len() - 1;
                self.tab_switch = self.tab_switch.wrapping_add(1).max(1);
            }
            Action::MoveTab(from, to) => {
                self.side = None;
                let tab = self.tabs.remove(from);
                self.tabs.insert(to, tab);
                self.active = to;
            }
            Action::Split => {
                if self.side.take().is_none() {
                    if self.tabs.len() == 1 {
                        let path = self.tab().root.clone();
                        self.tabs.push(Tab::new(path, &self.engine));
                    }
                    self.side = Some((self.active + 1) % self.tabs.len());
                }
            }
            Action::Favorite => {
                if let Some(i) = self.favorites.iter().position(|p| p.path == tab.root) {
                    self.favorites.remove(i);
                } else {
                    self.favorites.push(session::favorite(tab.root.clone()));
                }
            }
            Action::Terminal => {
                if let Err(e) = std::process::Command::new(
                    r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe",
                )
                .arg("-NoProfile")
                .current_dir(&tab.root)
                .spawn()
                {
                    self.message = Some(e.to_string());
                }
            }
            Action::Layout(layout) => {
                tab.view.layout = layout;
                tab.scroll = UniformListScrollHandle::new();
            }
            Action::Zoom(delta) => {
                tab.view.icon = tab.view.icon.saturating_add_signed(delta).clamp(14, 96)
            }
            Action::Extensions => tab.view.extensions = !tab.view.extensions,
            Action::Hidden => {
                tab.view.hidden = !tab.view.hidden;
                tab.refilter(&self.engine);
            }
            Action::SwapColumns => tab.view.reversed = !tab.view.reversed,
            Action::Width(i, d) => {
                tab.view.widths[i] = tab.view.widths[i].saturating_add_signed(d).clamp(64, 230)
            }
            Action::Preview => self.preview.visible = !self.preview.visible,
            Action::Cancel => {}
            Action::Complete => {
                self.edit = Edit::Address;
                self.address = self.address.trim_matches('"').replace('/', "\\");
                let path = PathBuf::from(&self.address);
                let base = if self.address.ends_with('\\') {
                    Some(path.as_path())
                } else {
                    path.parent()
                };
                if let Some(base) = base.filter(|p| p.is_absolute()) {
                    match self.engine.open(base.into(), irafiles::Location::Local) {
                        Ok(task) => self.completion = Some(task),
                        Err(e) => self.message = Some(e.to_string()),
                    }
                } else if let Some(place) = self
                    .drives
                    .iter()
                    .chain(&self.pins)
                    .chain(&self.favorites)
                    .find(|p| {
                        p.path
                            .to_string_lossy()
                            .to_ascii_lowercase()
                            .starts_with(&self.address.to_ascii_lowercase())
                    })
                {
                    self.address = place.path.to_string_lossy().into_owned();
                }
            }
            Action::Prompt(mode) => self.prompt(mode),
            Action::Submit => self.submit(edit, window, cx),
            Action::Undo(redo) => self.undo_rename(redo),
            Action::Shell(command) => self.shell(command, cx),
            Action::VerifyCopy => self.verify_copy(),
            Action::Report(kind) => self.report(kind),
            Action::SyncTree => self.copy_missing(false, true),
            Action::CopyMissing => self.copy_missing(false, false),
            Action::RetryMissing => self.copy_missing(true, false),
            Action::MoveSelection => self.move_selection(),
            Action::Control(i, cancel) => {
                if let Some(job) = self.transfers.get(i) {
                    job.progress.control(cancel);
                }
            }
            Action::Extract => {
                if let Some(path) = tab.paths().first().cloned() {
                    self.jobs.push(std::thread::spawn(move || {
                        files::extract(&path).map(Outcome::Created)
                    }));
                }
            }
            Action::DropFiles(paths, to) => {
                let next = self
                    .drop_pulse
                    .as_ref()
                    .map_or(1, |(_, n)| n.wrapping_add(1).max(1));
                self.drop_pulse = Some((to.clone(), next));
                self.transfer(Command::Transfer, paths, to);
            }
            Action::Activate(i) => {
                if tab.busy() {
                    return;
                }
                if let Some(entry) = tab.entry(i) {
                    let path = entry.path.clone();
                    match entry.kind {
                        Kind::Directory => tab.navigate(path, &self.engine),
                        Kind::File if self.opening.is_none() => {
                            self.opening =
                                Some(std::thread::spawn(move || platform::open_file(&path)));
                        }
                        Kind::File => {}
                        _ => self.message = Some("Opening links is disabled".into()),
                    }
                }
            }
        }
        if self.title_root != self.tab().root {
            self.title_root = self.tab().root.clone();
            window.set_window_title(&browser::label(&self.tab().root));
        }
        cx.notify();
    }

    fn notify_navigation(&self, cx: &mut App) {
        cx.notify(self.header.entity_id());
        cx.notify(self.rail.entity_id());
    }

    fn poll_completion(&mut self, cx: &mut App) -> bool {
        if let Some(task) = self.completion.take() {
            match task.poll() {
                Ok(None) => {
                    self.completion = Some(task);
                    return true;
                }
                Err(e) => self.message = Some(e.to_string()),
                Ok(Some(folder)) => {
                    let prefix = self.address.to_ascii_lowercase();
                    if let Some(path) = folder
                        .entries()
                        .iter()
                        .filter(|e| e.kind == Kind::Directory)
                        .filter_map(|e| e.path.to_str())
                        .find(|s| s.to_ascii_lowercase().starts_with(&prefix))
                    {
                        self.address = format!("{path}\\");
                        cx.notify(self.header.entity_id());
                    } else {
                        self.message = Some("No matching folder".into());
                    }
                }
            }
        }
        false
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.completion = None;
        let key = &event.keystroke;
        let ctrl = key.modifiers.control;
        let alt = key.modifiers.alt;
        let name = key.key.as_str();
        let editing = self.edit != Edit::None;
        let shift = key.modifiers.shift;
        if self.report.is_some() {
            self.action(Action::Cancel, window, cx);
            return;
        }
        if !matches!(self.edit, Edit::None | Edit::Search | Edit::Address) {
            match name {
                "escape" => self.action(Action::Cancel, window, cx),
                "enter" => self.action(Action::Submit, window, cx),
                "a" if ctrl => self.replace = true,
                _ => {
                    if !matches!(self.edit, Edit::Confirm(_)) {
                        let text = match name {
                            "v" if ctrl => cx.read_from_clipboard().and_then(|c| c.text()),
                            "space" => Some(" ".into()),
                            "backspace" => {
                                self.input.pop();
                                Some(String::new())
                            }
                            _ if !ctrl && !alt => key.key_char.clone(),
                            _ => None,
                        };
                        if let Some(s) = text {
                            if self.replace {
                                self.input.clear();
                            }
                            self.replace = false;
                            self.input.extend(s.chars().filter(|c| !c.is_control()));
                        }
                    }
                }
            }
            cx.notify();
            return;
        }
        let action = match name {
            "f" if ctrl && shift => Some(Action::Prompt(Edit::Indexed)),
            "k" if ctrl => Some(Action::Prompt(Edit::Palette)),
            "t" if ctrl && shift => Some(Action::Reopen),
            "tab" if self.edit == Edit::Address && !ctrl => Some(Action::Complete),
            "n" if ctrl && !editing => Some(Action::Prompt(Edit::Create(shift))),
            "a" if ctrl && !editing => Some(Action::All),
            "c" if ctrl && shift && !editing => Some(Action::CopyPath),
            "x" if ctrl && !editing => Some(Action::Shell(Command::Cut)),
            "v" if ctrl && !editing => Some(Action::Shell(Command::Paste)),
            "d" if ctrl && !editing => Some(Action::Shell(Command::Duplicate)),
            "z" | "y" if ctrl && !editing => Some(Action::Undo(name == "y")),
            "f2" if !editing => Some(Action::Prompt(Edit::Rename)),
            "delete" if !editing => Some(Action::Prompt(Edit::Confirm(if shift {
                Command::Delete
            } else {
                Command::Trash
            }))),
            "enter" if alt && !editing => Some(Action::Shell(Command::Properties)),
            "space" if !editing => Some(Action::Preview),
            "f6" => Some(Action::Split),
            "t" if ctrl => Some(Action::NewTab),
            "w" if ctrl => Some(Action::Close(self.active)),
            "tab" if ctrl => Some(Action::Switch((self.active + 1) % self.tabs.len())),
            "l" if ctrl => Some(Action::Address),
            "f" if ctrl => Some(Action::Search),
            "c" if ctrl && !editing => Some(Action::Shell(Command::Copy)),
            "f5" => Some(Action::Refresh),
            "left" if alt => Some(Action::Back),
            "right" if alt => Some(Action::Forward),
            "up" if alt => Some(Action::Parent),
            "backspace" if !editing => Some(Action::Parent),
            "escape" if self.edit == Edit::Address => {
                self.edit = Edit::None;
                None
            }
            "escape" if !editing && self.preview.visible => Some(Action::Preview),
            "escape" => Some(Action::Reset),
            "enter" if self.edit == Edit::Address => {
                let path = PathBuf::from(self.address.trim_matches('"'));
                if path.is_absolute() {
                    Some(Action::Visit(path))
                } else {
                    self.message = Some("Enter an absolute path".into());
                    None
                }
            }
            "enter" if self.edit == Edit::Search => {
                self.edit = Edit::None;
                if self.tab().len() > 0 {
                    Some(Action::Select(0, false, false))
                } else {
                    None
                }
            }
            "enter" => self.tab().selected.map(Action::Activate),
            "down" | "up" if self.edit != Edit::Address && self.tab().len() > 0 => {
                let t = self.tab();
                let index = match t.selected {
                    None => 0,
                    Some(i) if name == "up" => i.saturating_sub(1),
                    Some(i) => (i + 1).min(t.len() - 1),
                };
                t.scroll
                    .scroll_to_item(index / t.columns(), ScrollStrategy::Center);
                Some(Action::Select(index, ctrl, shift))
            }
            "a" if ctrl && editing => {
                self.replace = true;
                None
            }
            _ if editing => {
                let field = if self.edit == Edit::Address {
                    &mut self.address
                } else {
                    &mut self.tabs[self.active].query
                };
                let typed = match name {
                    "v" if ctrl => cx.read_from_clipboard().and_then(|c| c.text()),
                    "space" if !ctrl => Some(" ".into()),
                    "backspace" => {
                        if self.replace {
                            field.clear();
                        } else {
                            field.pop();
                        }
                        Some(String::new())
                    }
                    _ if !ctrl && !alt => key.key_char.clone(),
                    _ => None,
                };
                if let Some(text) = typed {
                    if self.replace {
                        field.clear();
                    }
                    self.replace = false;
                    field.extend(text.chars().filter(|c| !c.is_control()));
                    if self.edit == Edit::Search {
                        self.tabs[self.active].refilter(&self.engine);
                    }
                }
                None
            }
            _ if !ctrl && !alt && key.key_char.is_some() => {
                self.edit = Edit::Search;
                self.tabs[self.active].query = key.key_char.clone().unwrap();
                self.tabs[self.active].refilter(&self.engine);
                None
            }
            _ => None,
        };
        if editing || matches!(self.edit, Edit::Search | Edit::Address) {
            App::notify(cx, self.header.entity_id());
        }
        if let Some(action) = action {
            self.action(action, window, cx);
        } else {
            cx.notify();
        }
    }
}

fn main() {
    platform::prefer_dark_menus();
    let root = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let root = std::path::absolute(root).expect("Invalid starting directory");
    Application::new().run(move |cx: &mut App| {
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let bounds = Bounds::centered(None, size(px(1080.), px(694.)), cx);
        cx.open_window(
            WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some(browser::label(&root).into()),
                    ..Default::default()
                }),
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(780.), px(480.))),
                ..Default::default()
            },
            |window, cx| cx.new(|cx| Explorer::new(root, window, cx)),
        )
        .expect("Failed to open IraFiles");
        cx.activate(true);
    });
}

#[cfg(test)]
mod motion_tests {
    use super::{SELECT_REPEAT_WINDOW, SelectMotion};
    use std::time::{Duration, Instant};

    #[test]
    fn suppresses_selection_animation_during_rapid_repeat() {
        let mut motion = SelectMotion::default();
        let t0 = Instant::now();
        assert!(motion.record(t0));
        let first = motion.seq;

        assert!(!motion.record(t0 + Duration::from_millis(30)));
        assert_eq!(motion.seq, first);

        assert!(motion.record(t0 + Duration::from_millis(30) + SELECT_REPEAT_WINDOW));
        assert!(motion.seq > first);
    }
}
