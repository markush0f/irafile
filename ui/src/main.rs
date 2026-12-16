#![windows_subsystem = "windows"]
mod browser;
mod platform;
mod view;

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
}

struct Explorer {
    engine: Engine,
    focus: FocusHandle,
    tabs: Vec<Tab>,
    active: usize,
    title_root: PathBuf,
    animate_tab: bool,
    copied: bool,
    show_details: bool,
    pins: Vec<Place>,
    drives: Vec<Place>,
    edit: Edit,
    address: String,
    replace: bool,
    opening: Option<JoinHandle<Result<(), String>>>,
    message: Option<String>,
}

#[derive(Clone)]
enum Action {
    Visit(PathBuf),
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
    Order(Sort),
    Activate(usize),
    Select(usize),
}

impl Explorer {
    fn new(root: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window);
        let engine =
            Engine::new(64 << 20, Duration::from_secs(8)).expect("Failed to initialize engine");
        let (pins, drives) = platform::places();
        let tabs = vec![Tab::new(root.clone(), &engine)];
        Self {
            engine,
            focus,
            tabs,
            active: 0,
            title_root: root,
            animate_tab: true,
            copied: false,
            show_details: false,
            pins,
            drives,
            edit: Edit::None,
            address: String::new(),
            replace: false,
            opening: None,
            message: None,
        }
    }

    fn tab(&self) -> &Tab {
        &self.tabs[self.active]
    }
    fn action(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window);
        self.edit = Edit::None;
        self.message = None;
        self.copied = false;
        self.replace = false;
        let tab = &mut self.tabs[self.active];
        // Switching existing tabs should never start a frame loop.
        self.animate_tab = matches!(action, Action::NewTab);
        match action {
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
                tab.load(&self.engine);
            }
            Action::NewTab => {
                let root = tab.root.clone();
                self.tabs.push(Tab::new(root, &self.engine));
                self.active = self.tabs.len() - 1;
            }
            Action::Close(i) => {
                if self.tabs.len() == 1 {
                    window.remove_window();
                    return;
                }
                self.tabs.remove(i);
                if self.active > i {
                    self.active -= 1;
                }
                self.active = self.active.min(self.tabs.len() - 1);
            }
            Action::Switch(i) => self.active = i,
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
            Action::ToggleDetails => self.show_details = !self.show_details,
            Action::Order(sort) => {
                tab.descending = if sort == tab.sort {
                    !tab.descending
                } else {
                    sort == Sort::Size
                };
                tab.sort = sort;
                tab.refilter(&self.engine);
            }
            Action::Select(i) => tab.selected = Some(i),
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

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        let ctrl = key.modifiers.control;
        let alt = key.modifiers.alt;
        let name = key.key.as_str();
        let editing = self.edit != Edit::None;
        let action = match name {
            "t" if ctrl => Some(Action::NewTab),
            "w" if ctrl => Some(Action::Close(self.active)),
            "tab" if ctrl => Some(Action::Switch((self.active + 1) % self.tabs.len())),
            "l" if ctrl => Some(Action::Address),
            "f" if ctrl => Some(Action::Search),
            "c" if ctrl && !editing => Some(Action::CopyPath),
            "f5" => Some(Action::Refresh),
            "left" if alt => Some(Action::Back),
            "right" if alt => Some(Action::Forward),
            "up" if alt => Some(Action::Parent),
            "backspace" if !editing => Some(Action::Parent),
            "escape" if self.edit == Edit::Address => {
                self.edit = Edit::None;
                None
            }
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
                    Some(Action::Select(0))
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
                t.scroll.scroll_to_item(index, ScrollStrategy::Center);
                Some(Action::Select(index))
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
            _ => None,
        };
        if let Some(action) = action {
            self.action(action, window, cx);
        } else {
            cx.notify();
        }
    }
}

fn main() {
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
