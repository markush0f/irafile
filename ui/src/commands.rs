use super::Action;
use super::*;
use std::io;

#[derive(Clone, Copy)]
pub enum Report {
    Usage,
    Duplicates,
    Compare,
}

pub enum Outcome {
    Queue(Vec<PathBuf>, PathBuf, PathBuf, Option<PathBuf>),
    Created(PathBuf),
    Refresh,
    Renamed(files::Batch, Option<String>, Option<bool>, files::Batch),
}

impl Explorer {
    pub fn switch(&mut self, i: usize, cx: &mut App) {
        if self.active == i {
            return;
        }
        self.notify_navigation(cx);
        if self.side == Some(i) {
            self.side = Some(self.active);
        }
        self.active = i;
        self.tab_switch = self.tab_switch.wrapping_add(1).max(1);
    }

    pub fn commands(&self) -> Vec<(&'static str, Action)> {
        use super::Action::*;
        let mut entries = vec![
            ("Indexed search   Ctrl Shift F", Prompt(Edit::Indexed)),
            ("Live NTFS search with USN Journal", Usn),
            ("Rebuild and replace saved search index", Snapshot(true)),
            ("Search saved index (may be stale)", Snapshot(false)),
            ("New folder   Ctrl Shift N", Prompt(Edit::Create(true))),
            ("New file   Ctrl N", Prompt(Edit::Create(false))),
            ("Rename selection   F2", Prompt(Edit::Rename)),
            ("Copy   Ctrl C", Shell(Command::Copy)),
            ("Cut   Ctrl X", Shell(Command::Cut)),
            ("Paste   Ctrl V", Shell(Command::Paste)),
            ("Duplicate files   Ctrl D", Shell(Command::Duplicate)),
            ("Recycle   Delete", Prompt(Edit::Confirm(Command::Trash))),
            (
                "Delete permanently   Shift Delete",
                Prompt(Edit::Confirm(Command::Delete)),
            ),
            ("Undo rename or move   Ctrl Z", Undo(false)),
            ("Redo rename or move   Ctrl Y", Undo(true)),
            ("Compress ZIP", Prompt(Edit::Zip)),
            ("Extract ZIP", Extract),
            ("Open with", Shell(Command::OpenWith)),
            ("Properties   Alt Enter", Shell(Command::Properties)),
            ("Preview   Space", Preview),
            ("Copy path   Ctrl Shift C", CopyPath),
            ("Toggle favorite", Favorite),
            ("Terminal here", Terminal),
            ("Verified copy to other pane (data stream only)", VerifyCopy),
            (
                "Compare files in both panes (current level)",
                Report(self::Report::Compare),
            ),
            (
                "Sync tree to other pane (recursive, missing only, data only)",
                SyncTree,
            ),
            (
                "Copy all missing files to other pane (current level, data only)",
                CopyMissing,
            ),
            (
                "Retry interrupted copies between these panes (missing files only)",
                RetryMissing,
            ),
            (
                "Move selected files to other pane (same volume)",
                MoveSelection,
            ),
            (
                "Find duplicate contents in tree",
                Report(self::Report::Duplicates),
            ),
            ("Analyze folder space", Report(self::Report::Usage)),
            ("Split panes   F6", Split),
            (
                "New window   Ctrl Shift W",
                NewWindow(self.tab().root.clone()),
            ),
            ("Duplicate tab   Ctrl T", NewTab),
            ("Reopen tab   Ctrl Shift T", Reopen),
            ("Toggle command bar", ToggleCommandBar),
            ("Toggle sidebar   Ctrl B", ToggleSidebar),
            ("Locate current folder in sidebar tree", RevealInTree),
            ("Collapse sidebar tree", CollapseTree),
            (
                match self.theme {
                    Theme::Black => "Theme: OLED Black (switch to Dark)",
                    Theme::Dark => "Theme: Dark (switch to Light)",
                    Theme::Light => "Theme: Light (switch to OLED Black)",
                },
                CycleTheme,
            ),
            ("Grid", Layout(browser::Layout::Grid)),
            ("List", Layout(browser::Layout::List)),
            ("Details", Layout(browser::Layout::Details)),
            ("Extra large icons", Preset(browser::Layout::Grid, 84)),
            ("Large icons", Preset(browser::Layout::Grid, 56)),
            ("Medium icons", Preset(browser::Layout::Grid, 36)),
            ("Small icons", Preset(browser::Layout::List, 16)),
            ("Group by: None", Group(browser::GroupBy::None)),
            ("Group by: Name", Group(browser::GroupBy::Name)),
            ("Group by: Date modified", Group(browser::GroupBy::Modified)),
            ("Group by: Type", Group(browser::GroupBy::Type)),
            ("Group by: Size", Group(browser::GroupBy::Size)),
            ("Toggle Date modified column", ToggleColumn(2)),
            ("Toggle Date created column", ToggleColumn(3)),
            ("Larger icons", Zoom(8)),
            ("Smaller icons", Zoom(-8)),
            ("Toggle hidden files", Hidden),
            ("Toggle extensions", Extensions),
            (
                if self.motion {
                    "Turn off animations"
                } else {
                    "Turn on animations"
                },
                ToggleMotion,
            ),
            ("Toggle preview pane   Space", Preview),
            ("Toggle selection details", ToggleDetails),
            ("Sort by name", Order(Sort::Name)),
            ("Sort by size", Order(Sort::Size)),
            ("Sort by modified date", Order(Sort::Modified)),
            ("Sort by created date", Order(Sort::Created)),
            ("Sort by type", Order(Sort::Extension)),
            ("Swap size and type columns", SwapColumns),
            ("Wider type column", Width(0, 20)),
            ("Narrower type column", Width(0, -20)),
            ("Wider size column", Width(1, 20)),
            ("Narrower size column", Width(1, -20)),
            ("Select all", All),
            ("Search   Ctrl F", Search),
            ("This PC", ThisPc),
            ("Open Recycle Bin", RecycleBin),
            ("Empty Recycle Bin", EmptyRecycleBin),
            ("Refresh   F5", Refresh),
        ];
        let query = self.input.as_str().to_ascii_lowercase();
        entries.retain(|(label, _)| label.to_ascii_lowercase().contains(&query));
        entries
    }

    pub fn prompt(&mut self, edit: Edit) {
        if edit == Edit::Indexed {
            self.search.start(self.tab().root.clone(), &self.engine);
        }
        self.targets = if matches!(
            edit,
            Edit::Confirm(_) | Edit::Rename | Edit::InlineRename(_) | Edit::Zip
        ) {
            self.tab().paths()
        } else {
            vec![]
        };
        if self.targets.is_empty()
            && matches!(
                edit,
                Edit::Confirm(_) | Edit::Rename | Edit::InlineRename(_) | Edit::Zip
            )
        {
            self.message = Some("Select items first".into());
            return;
        }
        if matches!(edit, Edit::Rename | Edit::InlineRename(_)) {
            let tab = self.tab();
            self.directories = tab
                .marked
                .iter()
                .filter_map(|&i| tab.entry(i))
                .map(|entry| entry.kind == Kind::Directory)
                .collect();
        }
        let initial = match edit {
            Edit::Create(true) => "New folder".into(),
            Edit::Create(false) => "New file.txt".into(),
            Edit::Rename | Edit::InlineRename(_) if self.targets.len() == 1 => {
                let path = &self.targets[0];
                let dir = self
                    .tab()
                    .selected
                    .and_then(|i| self.tab().entry(i))
                    .is_some_and(|e| e.kind == Kind::Directory);
                if dir {
                    path.file_name()
                } else {
                    path.file_stem()
                }
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
            }
            Edit::Rename => "{name}-{n}".into(),
            Edit::Zip => "Archive.zip".into(),
            _ => String::new(),
        };
        if edit == Edit::Create(false)
            && let Some(dot) = initial.rfind('.')
        {
            self.input.set_with_selection(initial, 0..dot);
        } else {
            self.input.set(initial, true);
        }
        self.edit = edit;
    }

    pub fn submit(&mut self, edit: Edit, window: &mut Window, cx: &mut Context<Self>) {
        if edit == Edit::Indexed {
            if let Some(path) = self.search.hits.first().cloned() {
                self.search = Default::default();
                self.action(Action::Reveal(path), window, cx);
            } else {
                self.edit = Edit::Indexed;
            }
            return;
        }
        if edit == Edit::Palette {
            if let Some((_, action)) = self.commands().into_iter().next() {
                self.action(action, window, cx);
            }
            return;
        }
        let paths = std::mem::take(&mut self.targets);
        let root = self.tab().root.clone();
        let name = self.input.as_str().to_owned();
        self.input.clear();
        if let Edit::Confirm(command) = edit {
            self.transfer(command, paths, root);
            return;
        }
        self.jobs.push(std::thread::spawn(move || match edit {
            Edit::Create(dir) => {
                irafiles::operations::create(&root, name.as_ref(), dir).map(Outcome::Created)
            }
            Edit::Rename | Edit::InlineRename(_) => {
                let (inverse, error) = files::apply(files::plan(&paths, &name)?);
                Ok(Outcome::Renamed(inverse, error, None, vec![]))
            }
            Edit::Zip => {
                irafiles::operations::validate_name(name.as_ref())?;
                files::compress(&paths, &root.join(name)).map(Outcome::Created)
            }
            _ => unreachable!(),
        }));
    }

    pub fn move_selection(&mut self) {
        let Some(side) = self.side else {
            self.message = Some("Open a second pane with F6".into());
            return;
        };
        let paths = self.tab().paths();
        if paths.is_empty() {
            self.message = Some("Select files first".into());
            return;
        }
        let target = self.tabs[side].root.clone();
        self.jobs.push(std::thread::spawn(move || {
            let (inverse, error) = files::apply(files::plan_move(&paths, &target)?);
            Ok(Outcome::Renamed(inverse, error, None, vec![]))
        }));
    }

    pub fn copy_missing(&mut self, retry: bool, recursive: bool) {
        if retry && (!self.transfers.is_empty() || !self.jobs.is_empty()) {
            self.message = Some("Wait for pending operations".into());
            return;
        }
        let Some(side) = self.side else {
            self.message = Some("Open a second pane with F6".into());
            return;
        };
        let source = self.tab().root.clone();
        let target = self.tabs[side].root.clone();
        self.jobs.push(std::thread::spawn(move || {
            let (paths, journal) = if retry {
                transfer::retry(&source, &target)?
            } else if recursive {
                (irafiles::insights::sync_missing(&source, &target)?, None)
            } else {
                (irafiles::insights::missing(&source, &target)?, None)
            };
            Ok(Outcome::Queue(paths, source, target, journal))
        }));
    }

    pub fn report(&mut self, kind: Report) {
        use irafiles::{Index, insights};
        let root = self.tab().root.clone();
        let other = self.side.map(|i| self.tabs[i].root.clone());
        self.report = Some(preview::Preview::Reading(std::thread::spawn(move || {
            let mut rows = vec![root.display().to_string()];
            match kind {
                Report::Usage => {
                    let totals = insights::usage(&Index::build(&root)?)?;
                    let max = totals.first().map_or(1, |x| x.1.max(1));
                    rows.push(format!(
                        "Logical size by item ({} items, largest 500 shown)",
                        totals.len()
                    ));
                    for (path, size) in totals.into_iter().take(500) {
                        let bar = "#".repeat((24. * size as f64 / max as f64).ceil() as usize);
                        rows.push(format!(
                            "{bar:24} {:>12}  {}",
                            browser::bytes(Some(size)),
                            path.file_name().unwrap().to_string_lossy()
                        ));
                    }
                }
                Report::Duplicates => {
                    let groups = insights::duplicates(&Index::build(&root)?)?;
                    rows.push(format!("{} matching groups (nonempty data streams, includes hard links). First 500 paths:", groups.len()));
                    rows.extend(
                        groups
                            .iter()
                            .enumerate()
                            .flat_map(|(i, g)| {
                                g.iter().map(move |p| format!("{}  {}", i + 1, p.display()))
                            })
                            .take(500),
                    );
                }
                Report::Compare => {
                    let other =
                        other.ok_or_else(|| io::Error::other("Open a second pane with F6"))?;
                    rows.push(format!(
                        "Other pane: {} (direct files, data streams only)",
                        other.display()
                    ));
                    for (label, paths) in [
                        ("Only here", insights::missing(&root, &other)?),
                        ("Only there", insights::missing(&other, &root)?),
                        (
                            "Content or type conflict",
                            insights::conflicts(&root, &other)?,
                        ),
                    ] {
                        rows.push(format!("{label}: {} (first 200 shown)", paths.len()));
                        rows.extend(paths.iter().take(200).map(|p| p.display().to_string()));
                    }
                }
            }
            Ok(document::format(rows.join("\n"), ""))
        })));
    }

    pub fn undo_rename(&mut self, redo: bool) {
        if !self.jobs.is_empty() {
            self.message = Some("Wait for pending operations".into());
            return;
        }
        let history = if redo { &mut self.redo } else { &mut self.undo };
        if let Some(batch) = history.pop() {
            self.jobs.push(std::thread::spawn(move || {
                let (inverse, error) = files::apply(batch.clone());
                let remaining = batch.into_iter().skip(inverse.len()).collect();
                Ok(Outcome::Renamed(inverse, error, Some(redo), remaining))
            }));
        } else {
            self.message = Some("No rename or move to replay".into());
        }
    }

    pub fn shell_path(&mut self, hwnd: isize, path: PathBuf, cx: &mut Context<Self>) {
        let root = path
            .parent()
            .map(std::path::Path::to_path_buf)
            .unwrap_or_else(|| path.clone());
        let paths = vec![path];
        cx.spawn(async move |weak, cx| {
            if let Err(error) = shell::run(Command::Menu(hwnd), &paths, &root) {
                let _ = weak.update(cx, |this, cx| {
                    this.message = Some(error.to_string());
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn shell(&mut self, cmd: Command, cx: &mut Context<Self>) {
        use Command::*;
        let paths = self.tab().paths();
        let root = self.tab().root.clone();
        if cmd == Paste {
            if let Some(ClipboardEntry::Image(img)) = cx
                .read_from_clipboard()
                .and_then(|c| c.into_entries().next())
            {
                self.jobs.push(std::thread::spawn(move || {
                    files::paste_image(&root, img).map(Outcome::Created)
                }));
                return;
            }
        } else if paths.is_empty() && !matches!(cmd, BackgroundMenu(_)) {
            self.message = Some("Select items first".into());
            return;
        }
        if cmd == Duplicate {
            self.transfer(cmd, paths, root);
            return;
        }
        if matches!(cmd, Menu(_) | ExtendedMenu(_) | BackgroundMenu(_)) {
            // TrackPopupMenu pumps messages, including our refresh timer. Run it
            // on the UI thread after the click handler releases the GPUI borrow.
            cx.spawn(async move |weak, cx| {
                if let Err(error) = shell::run(cmd, &paths, &root) {
                    let _ = weak.update(cx, |this, cx| {
                        this.message = Some(error.to_string());
                        cx.notify();
                    });
                }
            })
            .detach();
            return;
        }
        match shell::run(cmd, &paths, &root) {
            Err(e) => self.message = Some(e.to_string()),
            Ok(()) => match cmd {
                Copy | Cut => {
                    self.cut.clear();
                    self.sequence = shell::sequence();
                    if cmd == Cut {
                        self.cut.extend(paths);
                    }
                    self.message = Some("Selection on clipboard".into());
                }
                Paste => {
                    self.cut.clear();
                }
                _ => {}
            },
        }
    }

    pub fn transfer(&mut self, cmd: Command, paths: Vec<PathBuf>, root: PathBuf) {
        if paths.is_empty() {
            return;
        }
        self.jobs.push(std::thread::spawn(move || {
            shell::run(cmd, &paths, &root).map_err(io::Error::other)?;
            Ok(Outcome::Refresh)
        }));
    }

    pub fn tick(&mut self, cx: &mut Context<Self>) {
        let mask = platform::drive_mask();
        if mask != self.drive_mask {
            self.drive_mask = mask;
            self.drives = platform::drives();
            self.notify_navigation(cx);
            cx.notify();
        }
        if !self.cut.is_empty() && self.sequence != shell::sequence() {
            self.cut.clear();
            cx.notify();
        }
        if cx.has_active_drag() || self.marquee.is_some() {
            return;
        }
        if self.edit == Edit::Indexed && self.search.refresh(&self.engine) {
            cx.notify();
        }
        if !self.transfers.is_empty() {
            self.dispatch_copy();
            for t in &mut self.transfers {
                t.sample();
            }
            cx.notify();
        }
        let mut refresh = false;
        while let Some(i) = self.jobs.iter().position(|j| j.is_finished()) {
            let result = self
                .jobs
                .swap_remove(i)
                .join()
                .unwrap_or_else(|_| Err(io::Error::other("Operation failed")));
            refresh = true;
            let mut select = vec![];
            let error = match result {
                Err(e) => Some(e.to_string()),
                Ok(Outcome::Created(p)) => {
                    select.push(p);
                    None
                }
                Ok(Outcome::Renamed(batch, error, replay, remaining)) => {
                    if !remaining.is_empty() {
                        if replay == Some(true) {
                            self.redo.push(remaining);
                        } else {
                            self.undo.push(remaining);
                        }
                    }
                    if !batch.is_empty() {
                        select = files::destinations(&batch);
                        if replay == Some(false) {
                            self.redo.push(batch);
                        } else {
                            self.undo.push(batch);
                            if replay.is_none() {
                                self.redo.clear();
                            }
                        }
                    }
                    error
                }
                Ok(Outcome::Queue(paths, source, target, journal)) => {
                    if paths.is_empty() {
                        self.message = Some("No missing files".into());
                    } else {
                        self.queue_copy(paths, source, target, journal);
                    }
                    None
                }
                Ok(Outcome::Refresh) => None,
            };
            if let Some(error) = error {
                self.message = Some(error);
            }
            for tab in &mut self.tabs {
                if select
                    .first()
                    .is_some_and(|p| p.parent() == Some(&tab.root))
                {
                    tab.query.clear();
                    tab.reveal = select.clone();
                    tab.center_reveal = true;
                }
            }
        }
        if refresh {
            self.notify_navigation(cx);
            self.engine.invalidate();
        }
        for tab in &mut self.tabs {
            if refresh || (!tab.busy() && tab.changed(&self.engine)) {
                tab.refresh(&self.engine);
                self.thumbnails.clear();
                cx.notify();
            }
        }
    }
}
