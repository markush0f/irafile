#![windows_subsystem = "windows"]
mod browser;
mod commands;
mod document;
mod drag;
mod drop_target;
mod files;
mod input;
mod media;
mod platform;
mod preview;
mod search;
mod session;
mod shell;
mod sidebar;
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

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Theme {
    Black,
    #[default]
    Dark,
    Light,
}

impl Theme {
    pub fn next(self) -> Self {
        match self {
            Self::Black => Self::Dark,
            Self::Dark => Self::Light,
            Self::Light => Self::Black,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Black => "OLED Black",
            Self::Dark => "Graphite",
            Self::Light => "Ivory",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Edit {
    None,
    Search,
    Address,
    Palette,
    Indexed,
    Create(bool),
    Rename,
    InlineRename(usize),
    Zip,
    ThisPc,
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
    incoming: std::rc::Rc<drop_target::Receiver>,
    pending_menu: Option<gpui::Task<()>>,
    marquee: Option<(usize, Point<Pixels>, Point<Pixels>)>,
    resizing_col: Option<(usize, usize, f32, u16)>,
    resizing_sidebar: Option<(f32, f32)>,
    sidebar: sidebar::Sidebar,
    transfers: Vec<transfer::Transfer>,
    jobs: Vec<JoinHandle<std::io::Result<Outcome>>>,
    undo: Vec<files::Batch>,
    redo: Vec<files::Batch>,
    cut: std::collections::HashSet<PathBuf>,
    sequence: u32,
    favorites: Vec<Place>,
    closed: Vec<PathBuf>,
    side: Option<usize>,
    input: input::TextInput,
    targets: Vec<PathBuf>,
    directories: Vec<bool>,
    preview: preview::Pane,
    report: Option<preview::Preview>,
    thumbnails: preview::Thumbnails,
    wake: async_channel::Sender<()>,
    listing_ready: async_channel::Sender<()>,
    prefetch: Option<(PathBuf, gpui::Task<()>)>,
    speculative: Option<irafiles::Task<std::sync::Arc<irafiles::Folder>>>,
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
    show_command_bar: bool,
    theme: Theme,
    pins: Vec<Place>,
    drives: Vec<Place>,
    drive_mask: u32,
    loading_places: Option<gpui::Task<()>>,
    edit: Edit,
    address: input::TextInput,
    filter_input: input::TextInput,
    completion: Option<irafiles::Task<std::sync::Arc<irafiles::Folder>>>,
    confirm_trash: bool,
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
    Preset(Layout, u16),
    Group(browser::GroupBy),
    ToggleColumn(usize),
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
    ThisPc,
    RecycleBin,
    EmptyRecycleBin,
    NewWindow(PathBuf),
    ToggleCommandBar,
    ToggleSidebar,
    ToggleSection(sidebar::Section),
    ToggleTree(PathBuf),
    RevealInTree,
    CollapseTree,
    UnpinFavorite(PathBuf),
    ContextMenuPath(isize, PathBuf),
    CycleTheme,
    DropFiles(Vec<PathBuf>, PathBuf, bool, bool),
}

fn open_window(initial: Tab, engine: std::sync::Arc<Engine>, restore: bool, cx: &mut App) {
    let bounds = Bounds::centered(None, size(px(1080.), px(694.)), cx);
    let _ = cx.open_window(
        WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some(browser::label(&initial.root).into()),
                ..Default::default()
            }),
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(780.), px(480.))),
            ..Default::default()
        },
        move |window, cx| cx.new(|cx| Explorer::new(initial, engine, restore, window, cx)),
    );
}

impl Explorer {
    fn new(
        initial: Tab,
        engine: std::sync::Arc<Engine>,
        restore_session: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window);

        let root = initial.root.clone();
        let tabs = vec![initial];
        let owner = cx.weak_entity();
        let (listing_ready, receiver) = async_channel::bounded(1);
        cx.spawn(async move |weak, cx| {
            while receiver.recv().await.is_ok() {
                if weak.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        })
        .detach();
        let (wake, signals) = async_channel::bounded(1);
        cx.spawn(async move |weak, cx| {
            while signals.recv().await.is_ok() {
                cx.background_executor()
                    .timer(Duration::from_millis(20))
                    .await;
                if weak.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        })
        .detach();
        let mut this = Self {
            wake,
            listing_ready,
            prefetch: None,
            speculative: None,
            rail: cx.new(|_| view::Navigation::Rail(owner.clone())),
            header: cx.new(|_| view::Navigation::Header(owner)),
            search: Default::default(),
            hover: None,
            incoming: Default::default(),
            pending_menu: None,
            marquee: None,
            resizing_col: None,
            resizing_sidebar: None,
            sidebar: sidebar::Sidebar::default(),
            transfers: vec![],
            jobs: vec![],
            undo: vec![],
            redo: vec![],
            cut: Default::default(),
            sequence: 0,
            favorites: vec![],
            closed: vec![],
            side: None,
            input: input::TextInput::default(),
            targets: vec![],
            directories: vec![],
            preview: Default::default(),
            report: None,
            thumbnails: Default::default(),
            engine,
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
            show_command_bar: false,
            theme: Theme::default(),
            pins: Vec::new(),
            drives: Vec::new(),
            loading_places: None,
            drive_mask: platform::drive_mask(),
            edit: Edit::None,
            address: input::TextInput::default(),
            filter_input: input::TextInput::default(),
            completion: None,
            confirm_trash: false,
            opening: None,
            message: None,
        };
        this.load_places(cx);
        if restore_session {
            this.restore();
        }
        if let Err(error) = drop_target::install(window, this.incoming.clone()) {
            this.message = Some(format!("File drops unavailable: {error}"));
        }
        let initial_root = this.tab().root.clone();
        this.sidebar.record_recent(&initial_root);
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

    fn load_places(&mut self, cx: &mut Context<Self>) {
        let places = cx.background_executor().spawn(async { platform::places() });
        self.loading_places = Some(cx.spawn(async move |weak, cx| {
            let (pins, drives) = places.await;
            let _ = weak.update(cx, |this, cx| {
                this.pins = pins;
                this.drives = drives;
                this.notify_rail(cx);
                cx.notify();
            });
        }));
    }

    fn tab(&self) -> &Tab {
        &self.tabs[self.active]
    }
    fn action(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        self.pending_menu = None;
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
                self.drive_mask = platform::drive_mask();
                self.sidebar.refresh(&self.engine);
                tab.refresh(&self.engine);
                self.load_places(cx);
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
                self.filter_input.set(tab.query.clone(), true);
            }
            Action::Address => {
                self.address
                    .set(tab.root.to_string_lossy().into_owned(), true);
                self.edit = Edit::Address;
            }
            Action::Reset => {
                tab.query.clear();
                self.filter_input.clear();
                tab.refilter(&self.engine);
            }
            Action::CopyPath => {
                let path = tab
                    .selected
                    .and_then(|i| tab.entry(i))
                    .map(|e| e.path)
                    .unwrap_or_else(|| tab.root.clone());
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
            Action::Preset(layout, icon) => {
                tab.view.layout = layout;
                tab.view.icon = icon;
                tab.scroll = UniformListScrollHandle::new();
            }
            Action::Group(group) => {
                tab.view.group_by = group;
                tab.scroll = UniformListScrollHandle::new();
            }
            Action::ToggleColumn(col) => match col {
                2 => tab.view.show_modified = !tab.view.show_modified,
                3 => tab.view.show_created = !tab.view.show_created,
                _ => {}
            },
            Action::Zoom(delta) => {
                tab.view.icon = tab.view.icon.saturating_add_signed(delta).clamp(14, 96)
            }
            Action::Extensions => tab.view.extensions = !tab.view.extensions,
            Action::Hidden => {
                tab.view.hidden = !tab.view.hidden;
                self.sidebar.refresh(&self.engine);
                tab.refilter(&self.engine);
            }
            Action::SwapColumns => tab.view.reversed = !tab.view.reversed,
            Action::Width(i, d) => {
                if let Some(w) = tab.view.widths.get_mut(i) {
                    *w = w.saturating_add_signed(d).clamp(64, 280);
                }
            }
            Action::Preview => self.preview.visible = !self.preview.visible,
            Action::ThisPc => {
                self.drive_mask = platform::drive_mask();
                self.load_places(cx);
                self.edit = Edit::ThisPc;
            }
            Action::RecycleBin => {
                let path = PathBuf::from("shell:RecycleBinFolder");
                if self.opening.is_none() {
                    self.opening = Some(std::thread::spawn(move || platform::open_file(&path)));
                }
            }
            Action::EmptyRecycleBin => {
                if let Ok(handle) = raw_window_handle::HasWindowHandle::window_handle(window)
                    && let raw_window_handle::RawWindowHandle::Win32(owner) = handle.as_raw()
                {
                    let hwnd = owner.hwnd.get();
                    if let Err(e) = platform::empty_recycle_bin(hwnd) {
                        self.message = Some(e);
                    }
                }
            }
            Action::NewWindow(path) => {
                open_window(Tab::new(path, &self.engine), self.engine.clone(), false, cx);
            }
            Action::ToggleCommandBar => {
                self.show_command_bar = !self.show_command_bar;
                self.notify_navigation(cx);
            }
            Action::ToggleSidebar => {
                self.sidebar.visible = !self.sidebar.visible;
                self.notify_navigation(cx);
            }
            Action::ToggleSection(section) => {
                self.sidebar.toggle_section(section);
                self.notify_rail(cx);
            }
            Action::ToggleTree(path) => {
                self.sidebar.toggle_expand(path, &self.engine);
                self.notify_rail(cx);
            }
            Action::RevealInTree => {
                let root = self.tab().root.clone();
                self.sidebar.visible = true;
                self.sidebar.reveal(&root, &self.engine);
                self.notify_rail(cx);
            }
            Action::CollapseTree => {
                self.sidebar.collapse_all();
                self.notify_rail(cx);
            }
            Action::UnpinFavorite(path) => {
                self.favorites.retain(|p| p.path != path);
                self.notify_rail(cx);
            }
            Action::ContextMenuPath(hwnd, path) => {
                self.shell_path(hwnd, path, cx);
            }
            Action::CycleTheme => {
                self.theme = self.theme.next();
                self.message = Some(format!("Theme: {}", self.theme.name()));
                self.notify_navigation(cx);
            }
            Action::Cancel => {}
            Action::Complete => {
                self.edit = Edit::Address;
                let normalized = self.address.as_str().trim_matches('"').replace('/', "\\");
                self.address.set(normalized, false);
                let addr = self.address.as_str();
                let path = PathBuf::from(addr);
                let base = if addr.ends_with('\\') {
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
                            .starts_with(&addr.to_ascii_lowercase())
                    })
                {
                    self.address
                        .set(place.path.to_string_lossy().into_owned(), false);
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
            Action::DropFiles(paths, to, force_copy, force_move) => {
                let next = self
                    .drop_pulse
                    .as_ref()
                    .map_or(1, |(_, n)| n.wrapping_add(1).max(1));
                self.drop_pulse = Some((to.clone(), next));
                let cmd = if force_copy {
                    Command::Transfer
                } else if force_move || paths.iter().all(|p| shell::same_volume(p, &to)) {
                    Command::Move
                } else {
                    Command::Transfer
                };
                self.transfer(cmd, paths, to);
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
            self.prefetch = None;
            self.speculative = None;
            self.title_root = self.tab().root.clone();
            self.sidebar.record_recent(&self.title_root);
            window.set_window_title(&browser::label(&self.tab().root));
            self.notify_rail(cx);
        }
        cx.notify();
    }

    fn notify_rail(&self, cx: &mut App) {
        cx.notify(self.rail.entity_id());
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
                    let prefix = self.address.as_str().to_ascii_lowercase();
                    if let Some(path) = folder
                        .iter()
                        .take_while(|e| e.kind() == Kind::Directory)
                        .filter_map(|e| e.to_entry().path.into_os_string().into_string().ok())
                        .find(|s| s.to_ascii_lowercase().starts_with(&prefix))
                    {
                        self.address.set(format!("{path}\\"), false);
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
        if name == "escape" && self.pending_menu.take().is_some() {
            self.message = None;
            cx.notify();
            return;
        }
        if name == "escape" && cx.stop_active_drag(window) {
            self.hover = None;
            self.marquee = None;
            cx.stop_propagation();
            cx.notify();
            return;
        }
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
                _ if !matches!(self.edit, Edit::Confirm(_)) => {
                    let clip = cx.read_from_clipboard().and_then(|c| c.text());
                    let (_, copied) = self.input.handle_key(key, clip);
                    if let Some(text) = copied {
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                    }
                }
                _ => {}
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
            "f2" if !editing => {
                if self.tab().marked.len() == 1
                    && let Some(i) = self.tab().selected
                {
                    Some(Action::Prompt(Edit::InlineRename(i)))
                } else {
                    Some(Action::Prompt(Edit::Rename))
                }
            }
            "delete" if !editing => {
                if shift || self.confirm_trash {
                    Some(Action::Prompt(Edit::Confirm(if shift {
                        Command::Delete
                    } else {
                        Command::Trash
                    })))
                } else {
                    let paths = self.tab().paths();
                    if paths.is_empty() {
                        self.message = Some("Select items first".into());
                    } else {
                        let root = self.tab().root.clone();
                        self.transfer(Command::Trash, paths, root);
                    }
                    None
                }
            }
            "f10" if shift && !editing => {
                if let Ok(handle) = raw_window_handle::HasWindowHandle::window_handle(window)
                    && let raw_window_handle::RawWindowHandle::Win32(owner) = handle.as_raw()
                {
                    Some(Action::Shell(Command::Menu(owner.hwnd.get())))
                } else {
                    None
                }
            }
            "menu" | "contextmenu" if !editing => {
                if let Ok(handle) = raw_window_handle::HasWindowHandle::window_handle(window)
                    && let raw_window_handle::RawWindowHandle::Win32(owner) = handle.as_raw()
                {
                    Some(Action::Shell(Command::Menu(owner.hwnd.get())))
                } else {
                    None
                }
            }
            "enter" if alt && !editing => Some(Action::Shell(Command::Properties)),
            "space" if !editing => Some(Action::Preview),
            "f6" => Some(Action::Split),
            "b" if ctrl && !editing => Some(Action::ToggleSidebar),
            "t" if ctrl => Some(Action::NewTab),
            "w" if ctrl && shift => Some(Action::NewWindow(self.tab().root.clone())),
            "w" if ctrl => Some(Action::Close(self.active)),
            "tab" if ctrl && shift => {
                let prev = if self.active == 0 {
                    self.tabs.len() - 1
                } else {
                    self.active - 1
                };
                Some(Action::Switch(prev))
            }
            "tab" if ctrl => Some(Action::Switch((self.active + 1) % self.tabs.len())),
            "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" if ctrl && !editing => {
                let n = name.as_bytes()[0] - b'1';
                let target = if n == 8 {
                    self.tabs.len() - 1
                } else {
                    (n as usize).min(self.tabs.len() - 1)
                };
                Some(Action::Switch(target))
            }
            "l" if ctrl => Some(Action::Address),
            "d" if alt => Some(Action::Address),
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
                let path = PathBuf::from(self.address.as_str().trim_matches('"'));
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
            "down" | "up" | "left" | "right" | "home" | "end" | "pageup" | "pagedown"
                if !editing && self.tab().len() > 0 =>
            {
                let t = self.tab();
                let cols = t.columns();
                if matches!(name, "left" | "right") && cols == 1 {
                    None
                } else {
                    let last = t.len() - 1;
                    let page = 12 * cols;
                    let index = match (t.selected, name) {
                        (None, "end") => last,
                        (None, _) => 0,
                        (Some(_), "home") => 0,
                        (Some(_), "end") => last,
                        (Some(i), "up") => i.saturating_sub(cols),
                        (Some(i), "down") => (i + cols).min(last),
                        (Some(i), "left") => i.saturating_sub(1),
                        (Some(i), "right") => (i + 1).min(last),
                        (Some(i), "pageup") => i.saturating_sub(page),
                        (Some(i), "pagedown") => (i + page).min(last),
                        (Some(i), _) => i,
                    };
                    t.scroll
                        .scroll_to_item(index / cols, ScrollStrategy::Center);
                    Some(Action::Select(index, ctrl, shift))
                }
            }
            "down" | "up" if self.edit == Edit::Search && self.tab().len() > 0 => {
                let t = self.tab();
                let cols = t.columns();
                let index = match t.selected {
                    None => 0,
                    Some(i) if name == "up" => i.saturating_sub(cols),
                    Some(i) => (i + cols).min(t.len() - 1),
                };
                t.scroll
                    .scroll_to_item(index / cols, ScrollStrategy::Center);
                Some(Action::Select(index, ctrl, shift))
            }
            _ if editing => {
                let clip = cx.read_from_clipboard().and_then(|c| c.text());
                let (changed, copied) = if self.edit == Edit::Address {
                    self.address.handle_key(key, clip)
                } else {
                    self.filter_input.handle_key(key, clip)
                };
                if let Some(text) = copied {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
                if changed && self.edit == Edit::Search {
                    self.tabs[self.active].query = self.filter_input.as_str().to_owned();
                    self.tabs[self.active].refilter(&self.engine);
                }
                None
            }
            _ if !ctrl && !alt && key.key_char.is_some() => {
                let ch = key.key_char.clone().unwrap();
                self.edit = Edit::Search;
                self.filter_input.set(ch.clone(), false);
                self.tabs[self.active].query = ch;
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
    let engine = std::sync::Arc::new(
        Engine::new(64 << 20, Duration::from_secs(8)).expect("Failed to initialize engine"),
    );
    let initial = Tab::new(root, &engine);
    Application::new().run(move |cx: &mut App| {
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        open_window(initial, engine, true, cx);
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
