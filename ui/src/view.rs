use super::{Action, Command, Edit, Explorer, Layout, Place, Sort, preview::Preview};
use crate::browser::{bytes, file_type, label};
use gpui::{prelude::*, *};
use irafiles::Kind;
use std::path::PathBuf;
struct TabDrag(usize);
struct FilesDrag {
    paths: std::cell::OnceCell<Vec<PathBuf>>,
    path: PathBuf,
}
struct Badge(String);
impl Render for Badge {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .bg(rgb(SURFACE))
            .text_color(rgb(INK))
            .p_2()
            .child(self.0.clone())
    }
}
fn destination<T: InteractiveElement>(el: T, path: PathBuf, cx: &mut Context<Explorer>) -> T {
    let target = path.clone();
    el.on_drop(cx.listener(move |this, d: &FilesDrag, w, cx| {
        cx.stop_propagation();
        let Some(paths) = d.paths.get().cloned() else {
            return;
        };
        if paths.iter().any(|p| target.starts_with(p)) {
            return;
        }
        this.action(Action::DropFiles(paths, target.clone()), w, cx);
    }))
    .on_drop(cx.listener(move |this, d: &ExternalPaths, w, cx| {
        cx.stop_propagation();
        this.action(Action::DropFiles(d.paths().to_vec(), path.clone()), w, cx);
    }))
}

const CANVAS: u32 = 0x000000;
const SURFACE: u32 = 0x0c0c0c;
const INK: u32 = 0xe5e5e5;
const MUTED: u32 = 0x929292;
const WHITE: u32 = 0xffffff;
const VIOLET: u32 = 0xb6acff;
const TAB_HEIGHT: f32 = 40.;
const TOOLBAR_HEIGHT: f32 = 48.;
const HEADER_HEIGHT: f32 = TAB_HEIGHT + TOOLBAR_HEIGHT;

const FOLDER: &str = "\u{e8b7}";
const GOLD: u32 = 0xffbd58;

// Fast opens should never flash a loading bar. Its left edge and width
// always fit the address field, regardless of the window size.
fn activity_position(elapsed: std::time::Duration) -> Option<f32> {
    let elapsed = elapsed.checked_sub(std::time::Duration::from_millis(180))?;
    let phase = (elapsed.as_millis() % 1600) as f32 / 800.;
    Some(0.39 * (1. - (phase * std::f32::consts::PI).cos()))
}

fn wash(angle: f32, from: u32, to: u32) -> Background {
    linear_gradient(
        angle,
        linear_color_stop(rgb(from), 0.),
        linear_color_stop(rgb(to), 1.),
    )
}
fn order(reverse: bool) -> [usize; 2] {
    if reverse { [1, 0] } else { [0, 1] }
}
// Keep motion on a single surface, never on every virtualized entry.
// Relative offsets leave siblings and the list's scroll geometry in place.
fn enter(view: Div, id: impl Into<ElementId>, enabled: bool) -> AnyElement {
    if !enabled {
        return view.into_any_element();
    }
    view.with_animation(
        id,
        Animation::new(std::time::Duration::from_millis(100))
            .with_easing(|t| 1. - (1. - t).powi(3)),
        |view, t| view.opacity(0.65 + 0.35 * t).top(px(5. * (1. - t))),
    )
    .into_any_element()
}

// Overlay selection marks so rows and tabs keep their dimensions.
fn selection_outline() -> Div {
    div()
        .absolute()
        .inset_0()
        .border_1()
        .border_color(rgb(WHITE))
}

fn selection_mark(seq: u64, animate: bool) -> AnyElement {
    let mark = selection_outline();
    if !animate {
        return mark.into_any_element();
    }
    mark.with_animation(
        ("select-outline", seq),
        Animation::new(std::time::Duration::from_millis(60)).with_easing(|t| 1. - (1. - t).powi(3)),
        |view, t| view.opacity(0.35 + 0.65 * t),
    )
    .into_any_element()
}

fn drop_pulse(seq: u64) -> AnyElement {
    div()
        .absolute()
        .inset_0()
        .border_1()
        .border_color(rgb(GOLD))
        .with_animation(
            ("drop-pulse", seq),
            Animation::new(std::time::Duration::from_millis(140))
                .with_easing(|t| 1. - (1. - t).powi(3)),
            |view, t| view.opacity(1. - t),
        )
        .into_any_element()
}

fn side_mark() -> Div {
    div()
        .absolute()
        .left_0()
        .top(px(6.))
        .bottom(px(6.))
        .w(px(1.))
        .bg(rgb(WHITE))
}
fn underline() -> Div {
    div()
        .absolute()
        .bottom_0()
        .left_0()
        .right_0()
        .h(px(1.))
        .bg(rgb(WHITE))
}

fn tab_underline(seq: u64, enabled: bool) -> AnyElement {
    if !enabled || seq == 0 {
        return underline().into_any_element();
    }
    div()
        .absolute()
        .bottom_0()
        .left_0()
        .h(px(1.))
        .bg(rgb(WHITE))
        .with_animation(
            ("tab-line", seq),
            Animation::new(std::time::Duration::from_millis(80))
                .with_easing(|t| 1. - (1. - t).powi(3)),
            |view, t| view.w(relative(0.35 + 0.65 * t)).opacity(0.35 + 0.65 * t),
        )
        .into_any_element()
}

fn tab_enter(view: Div, id: u64, enabled: bool) -> AnyElement {
    if !enabled {
        return view.into_any_element();
    }
    view.with_animation(
        ("tab-open", id),
        Animation::new(std::time::Duration::from_millis(90)).with_easing(|t| 1. - (1. - t).powi(3)),
        |view, t| view.opacity(t).top(px(4. * (1. - t))),
    )
    .into_any_element()
}

fn row() -> Div {
    div().flex().flex_row().items_center()
}
fn icon(glyph: &'static str, color: u32, size: f32) -> Div {
    // Keep the folder tab distinct from document glyphs at small sizes.
    if glyph == FOLDER {
        let gold = color == GOLD;
        return div()
            .opacity(0.8)
            .relative()
            .size(px(size))
            .flex_shrink_0()
            .child(
                div()
                    .absolute()
                    .top(px(size * 0.1))
                    .w(px(size * 0.46))
                    .h(px(size * 0.32))
                    .rounded_t(px(size * 0.1))
                    .bg(rgb(if gold { 0xf39b3d } else { color })),
            )
            .child(
                div()
                    .absolute()
                    .top(px(size * 0.23))
                    .w_full()
                    .h(px(size * 0.62))
                    .rounded(px(size * 0.11))
                    .bg(rgb(if gold { 0xffe6a3 } else { color })),
            )
            .child(
                div()
                    .absolute()
                    .top(px(size * 0.35))
                    .w_full()
                    .h(px(size * 0.54))
                    .rounded(px(size * 0.1))
                    .bg(if gold {
                        wash(150., 0xffd675, 0xffac43)
                    } else {
                        wash(145., 0xdfd8ff, color)
                    }),
            );
    }
    div()
        .opacity(0.8)
        .font_family("Segoe MDL2 Assets")
        .text_size(px(size))
        .text_color(rgb(color))
        .child(glyph)
}

fn button(id: impl Into<ElementId>, action: Action, cx: &mut Context<Explorer>) -> Stateful<Div> {
    row()
        .id(id)
        .hover(|s| s.text_color(rgb(WHITE)))
        .justify_center()
        .active(|s| s.opacity(0.72))
        .on_click(cx.listener(move |this, _, window, cx| this.action(action.clone(), window, cx)))
}

fn tool(
    id: &'static str,
    glyph: &'static str,
    action: Action,
    enabled: bool,
    cx: &mut Context<Explorer>,
) -> Stateful<Div> {
    button(id, action, cx)
        .size(px(31.))
        .flex_shrink_0()
        .child(icon(glyph, if enabled { INK } else { 0x595c6a }, 14.))
}

fn heading(text: &'static str) -> Div {
    div()
        .mt(px(24.))
        .mb(px(9.))
        .px(px(12.))
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(MUTED))
        .child(text)
}

impl Explorer {
    fn places(&self, places: &[Place], group: &'static str, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap(px(3.))
            .children(places.iter().enumerate().map(|(i, place)| {
                let active = self.tab().root == place.path;
                let tint = match place.glyph {
                    "\u{e80f}" => VIOLET,
                    "\u{e7f4}" => 0x77bdff,
                    "\u{e896}" => 0x51dab6,
                    "\u{e8a5}" => 0x8cafff,
                    "\u{eb9f}" => 0xef91c3,
                    "\u{e8d6}" => 0xc69cff,
                    "\u{e714}" => 0xff937c,
                    "\u{e734}" => GOLD,
                    _ => 0x78d6ed,
                };
                button((group, i), Action::Visit(place.path.clone()), cx)
                    .justify_start()
                    .gap(px(12.))
                    .px(px(13.))
                    .h(px(36.))
                    .when(active, |s| {
                        s.font_weight(FontWeight::SEMIBOLD)
                            .child(selection_outline())
                    })
                    .child(
                        row()
                            .justify_center()
                            .size(px(26.))
                            .flex_shrink_0()
                            .child(icon(place.glyph, tint, 15.)),
                    )
                    .child(div().truncate().child(place.title.clone()))
            }))
    }

    fn sidebar(&self, cx: &mut Context<Self>) -> Div {
        div()
            .w(px(192.))
            .h_full()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("side-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(11.))
                    // .child(heading("QUICK ACCESS").mt(px(20.)))
                    .child(self.places(&self.pins, "pin", cx))
                    .child(enter(
                        self.places(&self.favorites, "favorites", cx),
                        ("favorite-list", self.favorites.len()),
                        self.motion && !self.favorites.is_empty(),
                    ))
                    .child(
                        button("favorite", Action::Favorite, cx)
                            .mt(px(8.))
                            .h(px(31.))
                            .w_full()
                            .gap(px(7.))
                            .child(icon("\u{e734}", GOLD, 13.))
                            .text_color(rgb(MUTED))
                            .child(
                                if self.favorites.iter().any(|p| p.path == self.tab().root) {
                                    "Remove favorite"
                                } else {
                                    "Add favorite"
                                },
                            ),
                    )
                    .child(heading("THIS PC"))
                    .child(self.places(&self.drives, "drive", cx)),
            )
            .child(
                row()
                    .mx(px(16.))
                    .h(px(53.))
                    .gap(px(10.))
                    .child(icon("\u{e765}", MUTED, 15.))
                    .child(
                        div()
                            .text_color(rgb(MUTED))
                            .text_size(px(12.))
                            .child("Ctrl + L   Go to path"),
                    ),
            )
    }

    fn tabs(&self, cx: &mut Context<Self>) -> Div {
        row()
            .h(px(TAB_HEIGHT))
            .flex_shrink_0()
            .pl(px(4.))
            .pr(px(12.))
            .gap(px(10.))
            .child(
                row()
                    .id("tabs")
                    .min_w_0()
                    .overflow_x_scroll()
                    .px(px(10.))
                    .gap(px(10.))
                    .children(self.tabs.iter().enumerate().map(|(i, t)| {
                        let active = i == self.active;
                        let item = row()
                            .w(px(178.))
                            .relative()
                            .h_full()
                            .flex_shrink_0()
                            .px(px(4.))
                            .when(active, |s| {
                                s.font_weight(FontWeight::SEMIBOLD)
                                    .child(tab_underline(self.tab_switch, self.motion))
                            })
                            .when_some(
                                self.drop_pulse
                                    .as_ref()
                                    .filter(|(p, _)| self.motion && p == &t.root),
                                |s, (_, seq)| s.child(drop_pulse(*seq)),
                            )
                            .child(
                                destination(
                                    button(("tab", i), Action::Switch(i), cx),
                                    t.root.clone(),
                                    cx,
                                )
                                .on_mouse_down(
                                    MouseButton::Middle,
                                    cx.listener(move |this, _, w, cx| {
                                        this.action(Action::Close(i), w, cx)
                                    }),
                                )
                                .on_drag(TabDrag(i), |_, _, _, cx| {
                                    cx.new(|_| Badge("Move tab".into()))
                                })
                                .on_drop(cx.listener(move |this, d: &TabDrag, w, cx| {
                                    this.action(Action::MoveTab(d.0, i), w, cx)
                                }))
                                .flex_1()
                                .min_w_0()
                                .h(px(30.))
                                .pl(px(8.))
                                .justify_start()
                                .gap(px(10.))
                                .child(icon(FOLDER, GOLD, 14.))
                                .child(div().truncate().child(label(&t.root))),
                            )
                            .when(self.tabs.len() > 1, |s| {
                                s.child(
                                    button(("close", i), Action::Close(i), cx)
                                        .size(px(22.))
                                        .child(icon("\u{e711}", MUTED, 10.)),
                                )
                            });
                        tab_enter(item, t.id, self.motion && self.opened_tab == Some(t.id))
                    })),
            )
            .child(tool("add", "\u{e710}", Action::NewTab, true, cx))
    }

    fn toolbar(&self, compact: bool, cx: &mut Context<Self>) -> Div {
        let t = self.tab();
        let address = self.edit == Edit::Address;
        let search = self.edit == Edit::Search;
        let mut path = row()
            .id("path")
            .h(px(36.))
            .min_w_0()
            .flex_1()
            .bg(rgb(CANVAS))
            .when(address, |s| s.child(underline()))
            .px(px(10.))
            .overflow_hidden();
        if address {
            path = path.child(enter(
                div()
                    .truncate()
                    .when(self.replace, |s| s.bg(rgb(0x444444)))
                    .child(format!("{}│", self.address)),
                "edit-location",
                self.motion,
            ));
        } else {
            let mut crumbs: Vec<_> = t
                .root
                .ancestors()
                .take(if compact { 1 } else { 3 })
                .collect();
            crumbs.reverse();
            path = path.child(
                button("edit-path", Action::Address, cx)
                    .size(px(24.))
                    .child(icon(FOLDER, VIOLET, 15.)),
            );
            for (i, p) in crumbs.into_iter().enumerate() {
                path = path.child(icon("\u{e76c}", MUTED, 10.).mx(px(4.))).child(
                    button(
                        ("crumb", i),
                        if p == t.root {
                            Action::Address
                        } else {
                            Action::Visit(p.to_owned())
                        },
                        cx,
                    )
                    .h(px(27.))
                    .px(px(5.))
                    .min_w_0()
                    .child(div().truncate().child(label(p))),
                );
            }
            path = path.child(button("address", Action::Address, cx).flex_1().h_full());
        }
        let empty = t.query.is_empty();
        let text = if !search && empty {
            "Filter this folder".to_owned()
        } else if search {
            format!("{}│", t.query)
        } else {
            t.query.clone()
        };
        row()
            .px(px(16.))
            .h(px(TOOLBAR_HEIGHT))
            .flex_shrink_0()
            .gap(px(4.))
            .child(tool(
                "back",
                "\u{e72b}",
                Action::Back,
                !t.back.is_empty(),
                cx,
            ))
            .child(tool(
                "forward",
                "\u{e72a}",
                Action::Forward,
                !t.forward.is_empty(),
                cx,
            ))
            .child(tool(
                "up",
                "\u{e74a}",
                Action::Parent,
                t.root.parent().is_some(),
                cx,
            ))
            .child(path.ml(px(7.)))
            .child(
                row()
                    .ml(px(8.))
                    .w(px(if compact { 156. } else { 194. }))
                    .flex_shrink_0()
                    .h(px(36.))
                    .px(px(10.))
                    .bg(rgb(CANVAS))
                    .when(search, |s| s.child(underline()))
                    .child(
                        button("search", Action::Search, cx)
                            .justify_start()
                            .gap(px(9.))
                            .h_full()
                            .flex_1()
                            .min_w_0()
                            .child(enter(
                                icon("\u{e721}", if search { WHITE } else { MUTED }, 14.),
                                "search-focus",
                                self.motion && search,
                            ))
                            .child(
                                div()
                                    .truncate()
                                    .when(search && self.replace, |s| s.bg(rgb(0x444444)))
                                    .text_color(rgb(if empty && !search { MUTED } else { INK }))
                                    .child(text),
                            ),
                    )
                    .when(empty && !search && !compact, |s| {
                        s.child(
                            div()
                                .text_size(px(11.))
                                .text_color(rgb(MUTED))
                                .px(px(5.))
                                .py(px(1.))
                                .child("Ctrl+F"),
                        )
                    })
                    .when(!empty, |s| {
                        s.child(
                            button("clear", Action::Reset, cx)
                                .size(px(20.))
                                .child(icon("\u{e711}", MUTED, 11.)),
                        )
                    }),
            )
            .child(tool("preview-pane", "\u{e8a1}", Action::Preview, true, cx))
            .child(
                button("palette", Action::Prompt(Edit::Palette), cx)
                    .flex_shrink_0()
                    .h(px(32.))
                    .px_2()
                    .gap_2()
                    .child(icon("\u{e712}", INK, 16.))
                    .when(!compact, |s| {
                        s.child("Actions").child(
                            div()
                                .text_size(px(11.))
                                .text_color(rgb(MUTED))
                                .child("Ctrl+K"),
                        )
                    }),
            )
    }

    fn cell(
        &self,
        pane: usize,
        i: usize,
        entry: &irafiles::Entry,
        details: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let t = &self.tabs[pane];
        let (glyph, tint) = match entry.kind {
            Kind::Directory => (FOLDER, GOLD),
            Kind::Symlink => ("\u{e71b}", VIOLET),
            _ => match entry
                .path
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase()
                .as_str()
            {
                "png" | "jpg" | "jpeg" | "bmp" | "gif" | "webp" => ("\u{eb9f}", 0x83dbc9),
                "rs" | "ts" | "js" | "css" | "html" | "py" | "cpp" => ("\u{e943}", 0xb5abff),
                "doc" | "docx" | "rtf" => ("\u{e8a5}", 0x74afff),
                "xls" | "xlsx" | "csv" => ("\u{e80a}", 0x58d9ad),
                "pdf" => ("\u{ea90}", 0xff8087),
                "ppt" | "pptx" => ("\u{e7f4}", 0xff996f),
                "mp4" | "avi" | "mov" | "mkv" => ("\u{e714}", 0xe796ed),
                "mp3" | "flac" | "wav" | "m4a" => ("\u{e8d6}", 0xc89aff),
                "md" | "txt" => ("\u{e8a5}", 0xb7c9dc),
                "zip" | "7z" | "rar" => ("\u{e7b8}", 0xe4ac78),
                _ => ("\u{e7c3}", MUTED),
            },
        };
        let selected = t.marked.contains(&i);
        let grid = t.columns() > 1;
        let size = t.view.icon as f32 + if grid { 34. } else { 0. };
        let name = if !t.view.extensions && entry.kind == Kind::File {
            entry
                .path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        } else {
            label(&entry.path)
        };
        let mut cell = row()
            .id(("entry", i))
            .flex_1()
            .min_w_0()
            .h(px(if grid {
                size + 44.
            } else {
                (size + 16.).max(36.)
            }))
            .relative()
            .px(px(12.))
            .gap(px(6.))
            .when(grid, |s| s.flex_col().justify_center())
            .when(selected, |s| {
                let animate = self.motion
                    && self.select_motion.animate
                    && pane == self.active
                    && t.selected == Some(i);
                s.child(selection_mark(self.select_motion.seq, animate))
            })
            .when_some(
                self.drop_pulse
                    .as_ref()
                    .filter(|(p, _)| self.motion && p == &entry.path),
                |s, (_, seq)| s.child(drop_pulse(*seq)),
            )
            .when_some(
                self.hover
                    .as_ref()
                    .filter(|h| h.pane == pane && h.path == entry.path),
                |s, h| {
                    s.child(
                        div()
                            .absolute()
                            .bottom_0()
                            .left_0()
                            .h(px(2.))
                            .w(relative(if self.motion { h.progress() } else { 1. }))
                            .bg(rgb(GOLD)),
                    )
                },
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, w, cx| {
                this.switch(pane, cx);
                let m = event.modifiers();
                this.action(
                    if event.click_count() == 2 {
                        Action::Activate(i)
                    } else {
                        Action::Select(i, m.control, m.shift)
                    },
                    w,
                    cx,
                );
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, w, cx| {
                    this.switch(pane, cx);
                    if !this.tab().marked.contains(&i) {
                        this.tabs[pane].select(i, false, false);
                    }
                    if let Ok(handle) = raw_window_handle::HasWindowHandle::window_handle(w)
                        && let raw_window_handle::RawWindowHandle::Win32(owner) = handle.as_raw()
                    {
                        this.action(Action::Shell(Command::Menu(owner.hwnd.get())), w, cx);
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, w, cx| {
                    if event.modifiers.alt {
                        cx.stop_propagation();
                        this.switch(pane, cx);
                        if !this.tab().marked.contains(&i) {
                            this.tabs[pane].select(i, false, false);
                        }
                        this.action(Action::Shell(Command::Drag), w, cx);
                    }
                }),
            )
            .on_drag(
                FilesDrag {
                    paths: Default::default(),
                    path: entry.path.clone(),
                },
                {
                    let entity = cx.entity();
                    move |drag: &FilesDrag, _, _, cx| {
                        let t = &entity.read(cx).tabs[pane];
                        let paths = if t.marked.contains(&i) {
                            t.paths()
                        } else {
                            vec![drag.path.clone()]
                        };
                        let _ = drag.paths.set(paths);
                        cx.new(|_| Badge(label(&drag.path)))
                    }
                },
            );
        if entry.kind == Kind::Directory {
            let path = entry.path.clone();
            let hover_path = path.clone();
            cell = destination(cell, path.clone(), cx)
                .on_drag_move(
                    cx.listener(move |this, event: &DragMoveEvent<FilesDrag>, _, cx| {
                        if event.bounds.contains(&event.event.position)
                            && !hover_path.starts_with(&event.drag(cx).path)
                        {
                            this.hover_folder(pane, &hover_path, event.bounds, cx);
                        }
                    }),
                )
                .on_mouse_down(
                    MouseButton::Middle,
                    cx.listener(move |this, _, w, cx| {
                        this.action(Action::Tab(path.clone()), w, cx)
                    }),
                );
        }
        let cut = self.cut.contains(&entry.path);
        if grid && let Some(Preview::Image(bitmap)) = self.thumbnails.get(&entry.path) {
            cell = cell.child(
                img(bitmap.clone())
                    .when(cut, |s| s.opacity(0.45))
                    .size(px(size))
                    .object_fit(ObjectFit::Contain),
            );
        } else {
            cell = cell.child(icon(glyph, tint, size).when(cut, |s| s.opacity(0.36)));
        }
        cell = cell.child(
            div()
                .when(!grid, |s| s.flex_1())
                .when(selected, |s| s.font_weight(FontWeight::SEMIBOLD))
                .when(cut, |s| s.opacity(0.45))
                .truncate()
                .child(name),
        );
        if details {
            for col in order(t.view.reversed) {
                cell = cell.child(
                    div()
                        .w(px(t.view.widths[col] as f32))
                        .text_size(px(13.))
                        .when(col == 1, |s| s.text_right())
                        .truncate()
                        .text_color(rgb(MUTED))
                        .child(if col == 0 {
                            file_type(entry)
                        } else {
                            bytes(entry.bytes)
                        }),
                );
            }
        }
        cell
    }

    fn content(&self, pane: usize, cx: &mut Context<Self>) -> Div {
        let t = &self.tabs[pane];
        let count = t.len();
        let columns = t.columns();
        let details =
            t.view.layout == Layout::Details && self.side.is_none() && !self.preview.visible;
        let mut header = row()
            .h(px(38.))
            .mx(px(20.))
            .px(px(12.))
            .flex_shrink_0()
            .text_size(px(12.))
            .gap(px(6.))
            .text_color(rgb(MUTED));
        let sort_label = |name: &'static str, sort| {
            row()
                .gap_1()
                .when(t.view.sort == sort, |s| {
                    s.font_weight(FontWeight::SEMIBOLD).child(icon(
                        if t.view.descending {
                            "\u{e70d}"
                        } else {
                            "\u{e70e}"
                        },
                        MUTED,
                        10.,
                    ))
                })
                .child(name)
        };

        if self.side.is_some() {
            header = header.child(
                button(("pane", pane), Action::Switch(pane), cx)
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .justify_start()
                    .when(pane == self.active, |s| {
                        s.font_weight(FontWeight::SEMIBOLD).child(underline())
                    })
                    .child(icon(FOLDER, GOLD, 14.))
                    .child(div().truncate().child(label(&t.root))),
            );
        } else {
            header = header.child(
                button("order-name", Action::Order(Sort::Name), cx)
                    .flex_1()
                    .justify_start()
                    .child(sort_label("Name", Sort::Name)),
            );
            if details {
                for i in order(t.view.reversed) {
                    header = header.child(
                        button(
                            ("column", i),
                            Action::Order([Sort::Extension, Sort::Size][i]),
                            cx,
                        )
                        .w(px(t.view.widths[i] as f32))
                        .when(i == 0, |s| s.justify_start())
                        .when(i == 1, |s| s.justify_end())
                        .child(sort_label(
                            ["Type", "Size"][i],
                            [Sort::Extension, Sort::Size][i],
                        )),
                    );
                }
            }
        }
        let mut content = destination(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                        this.start_rectangle(pane, e.position, cx);
                    }),
                )
                .child(header),
            t.root.clone(),
            cx,
        );
        if count == 0 {
            let empty = if let Some(error) = &t.error {
                error.clone()
            } else if t.busy() {
                "Opening folder…".into()
            } else if t.query.is_empty() {
                "This folder is empty".into()
            } else {
                "No matching items".into()
            };
            content = content.child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(14.))
                    .text_color(rgb(MUTED))
                    .child(icon(
                        if t.error.is_some() {
                            "\u{e7ba}"
                        } else {
                            FOLDER
                        },
                        WHITE,
                        33.,
                    ))
                    .child(empty)
                    .when(t.error.is_some(), |s| {
                        s.child(
                            button("retry", Action::Refresh, cx)
                                .px(px(15.))
                                .py(px(6.))
                                .text_color(rgb(WHITE))
                                .child("Try again"),
                        )
                    }),
            );
        } else {
            content = content.child(
                uniform_list(
                    ("rows", pane),
                    count.div_ceil(columns),
                    cx.processor(move |this, range: std::ops::Range<usize>, window, cx| {
                        this.request_thumbnails(
                            pane,
                            range.start * columns..range.end * columns,
                            window,
                            cx,
                        );
                        let t = &this.tabs[pane];
                        range
                            .map(|line| {
                                let mut group = row().w_full().gap(px(4.));
                                for i in line * columns..(line + 1) * columns {
                                    let Some(entry) = t.entry(i) else {
                                        group = group.child(div().flex_1());
                                        continue;
                                    };
                                    let cell = this.cell(pane, i, entry, details, cx);
                                    group = group.child(cell);
                                }
                                group
                            })
                            .collect::<Vec<_>>()
                    }),
                )
                .track_scroll(t.scroll.clone())
                .mx(px(20.))
                .mt(px(5.))
                .mb(px(8.))
                .flex_1()
                .min_h_0(),
            );
        }
        let status = self
            .message
            .clone()
            .or_else(|| t.error.clone())
            .unwrap_or_else(|| {
                if t.busy() {
                    "Working…".into()
                } else if !self.jobs.is_empty() {
                    format!("{} active operations", self.jobs.len())
                } else if t.marked.len() > 1 {
                    format!("{} selected", t.marked.len())
                } else if let Some(item) = t.selected.and_then(|i| t.entry(i)) {
                    label(&item.path)
                } else if !t.query.is_empty() {
                    "Filtered".into()
                } else {
                    "Ready".into()
                }
            });
        content
            .when(self.show_details, |s| {
                let details = t.selected.and_then(|i| t.entry(i)).map_or_else(
                    || "Select an item to see its details".into(),
                    |entry| {
                        format!(
                            "{}   ·   {}   ·   {}",
                            entry.path.display(),
                            file_type(entry),
                            bytes(entry.bytes)
                        )
                    },
                );
                s.child(enter(
                    div()
                        .px(px(24.))
                        .py(px(8.))
                        .text_size(px(12.))
                        .truncate()
                        .child(details),
                    ("details-reveal", pane),
                    self.motion,
                ))
            })
            .child(
                row()
                    .px(px(24.))
                    .h(px(35.))
                    .flex_shrink_0()
                    .gap(px(9.))
                    .text_size(px(12.))
                    .text_color(rgb(MUTED))
                    .when(self.copied, |s| {
                        s.child(div().w(px(16.)).child(enter(
                            icon("\u{e73e}", 0x84dfbc, 13.),
                            "copied",
                            self.motion,
                        )))
                    })
                    .when(!self.copied, |s| {
                        s.child(
                            div()
                                .size(px(7.))
                                .rounded_full()
                                .bg(rgb(if t.error.is_some() {
                                    0xf5898a
                                } else if t.busy() {
                                    GOLD
                                } else {
                                    0x6fd4b0
                                })),
                        )
                    })
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .child(status)
                            .when(self.copied, |s| s.text_color(rgb(0x84dfbc))),
                    )
                    .child(format!(
                        "{count} {}",
                        if count == 1 { "item" } else { "items" }
                    )),
            )
    }
}

// GPUI retains layout, hit testing and paint commands for these siblings.
// Keep their bounds fixed and notify them only when their inputs change.
pub enum Navigation {
    Rail(WeakEntity<Explorer>),
    Header(WeakEntity<Explorer>),
}
impl Render for Navigation {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rail = matches!(self, Self::Rail(_));
        let (Self::Rail(owner) | Self::Header(owner)) = self;
        owner
            .update(cx, |explorer, cx| {
                if rail {
                    explorer.sidebar(cx)
                } else {
                    div()
                        .size_full()
                        .flex()
                        .flex_col()
                        .child(explorer.tabs(cx))
                        .child(explorer.toolbar(window.viewport_size().width < px(940.), cx))
                }
            })
            .unwrap_or_else(|_| div())
    }
}

impl Render for Explorer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let searching = self.edit == Edit::Indexed && self.search.poll(&self.input, &self.engine);
        let completing = self.poll_completion(cx);
        let dragging = self.drag_frame(window, cx);
        self.tabs[self.active].poll(&self.engine);
        if let Some(i) = self.side {
            self.tabs[i].poll(&self.engine);
        }
        let previewing = self.poll_previews();
        if self.opening.as_ref().is_some_and(|job| job.is_finished()) {
            self.message = self
                .opening
                .take()
                .unwrap()
                .join()
                .unwrap_or_else(|_| Err("Windows could not open this file".into()))
                .err();
        }
        let waiting = searching
            || completing
            || previewing
            || self.tab().busy()
            || self.side.is_some_and(|i| self.tabs[i].busy())
            || self.opening.is_some();
        if self.motion && waiting {
            self.busy_since.get_or_insert_with(std::time::Instant::now);
        } else {
            self.busy_since = None;
        }
        // Coalesce the pollers. The activity indicator never schedules frames.
        if waiting || dragging {
            window.request_animation_frame();
        }
        row()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| this.rectangle(e, cx)))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.marquee = None;
                    cx.notify();
                }),
            )
            .when_some(self.marquee, |s, (_, start, end)| {
                s.child(
                    div()
                        .absolute()
                        .left(start.x.min(end.x))
                        .top(start.y.min(end.y))
                        .w((start.x - end.x).abs())
                        .h((start.y - end.y).abs())
                        .border_1()
                        .border_color(rgb(WHITE)),
                )
            })
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|this, _, w, cx| this.action(Action::Back, w, cx)),
            )
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Forward),
                cx.listener(|this, _, w, cx| this.action(Action::Forward, w, cx)),
            )
            .size_full()
            .bg(rgb(CANVAS))
            .font_family("Segoe UI")
            .text_size(px(14.))
            .text_color(rgb(INK))
            .child(
                AnyView::from(self.rail.clone()).cached(
                    StyleRefinement::default()
                        .w(px(192.))
                        .h_full()
                        .flex_shrink_0(),
                ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(
                        AnyView::from(self.header.clone()).cached(
                            StyleRefinement::default()
                                .w_full()
                                .h(px(HEADER_HEIGHT))
                                .flex_shrink_0(),
                        ),
                    )
                    .when_some(
                        self.busy_since
                            .and_then(|start| activity_position(start.elapsed())),
                        |s, x| {
                            s.child(
                                div()
                                    .absolute()
                                    .top(px(HEADER_HEIGHT - 2.))
                                    .left(relative(x))
                                    .w(relative(0.22))
                                    .h(px(2.))
                                    .bg(rgb(WHITE)),
                            )
                        },
                    )
                    // Do not animate entire work surfaces or schedule frames for file previews.
                    .child(self.body(cx))
                    .when(!self.transfers.is_empty(), |s| {
                        s.child(
                            div()
                                .id("transfers")
                                .max_h(px(124.))
                                .overflow_y_scroll()
                                .children(self.transfers.iter().enumerate().map(|(i, job)| {
                                    row()
                                        .gap_3()
                                        .px_4()
                                        .h(px(36.))
                                        .bg(rgb(SURFACE))
                                        .text_size(px(12.))
                                        .child(
                                            div()
                                                .absolute()
                                                .left_0()
                                                .bottom_0()
                                                .h(px(2.))
                                                .w(relative(job.fraction()))
                                                .bg(rgb(if job.progress.paused() {
                                                    GOLD
                                                } else {
                                                    WHITE
                                                })),
                                        )
                                        .child(div().flex_1().truncate().child(job.label()))
                                        .child(
                                            button(("pause", i), Action::Control(i, false), cx)
                                                .text_color(rgb(WHITE))
                                                .child(if job.progress.paused() {
                                                    "Resume"
                                                } else {
                                                    "Pause"
                                                }),
                                        )
                                        .child(
                                            button(("stop", i), Action::Control(i, true), cx)
                                                .child("Cancel"),
                                        )
                                })),
                        )
                    }),
            )
    }
}

impl Explorer {
    fn preview_pane(&self, cx: &mut Context<Self>) -> Div {
        let path = self.preview.path.as_deref();
        let title = path.map(label).unwrap_or_else(|| "Preview".into());
        let header = row()
            .h(px(38.))
            .flex_shrink_0()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(
                button("dismiss-preview", Action::Preview, cx)
                    .size(px(28.))
                    .child(icon("\u{e711}", MUTED, 12.)),
            );
        let panel = div()
            .flex()
            .flex_col()
            .w(relative(0.42))
            .flex_shrink_0()
            .min_h_0()
            .px_4()
            .pb_3()
            .gap_2()
            .bg(rgb(SURFACE))
            .overflow_hidden()
            .child(header);
        if path.is_none() {
            return panel.child(
                div()
                    .text_color(rgb(MUTED))
                    .child("Select a file to preview"),
            );
        };
        match &self.preview.content {
            Some(Preview::Image(image)) => panel.child(
                img(image.clone())
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .object_fit(ObjectFit::Contain),
            ),
            Some(Preview::Document(blocks)) => {
                let truncated = self
                    .tab()
                    .selected
                    .and_then(|i| self.tab().entry(i))
                    .and_then(|entry| entry.bytes)
                    .is_some_and(|size| size > crate::preview::TEXT_LIMIT);
                panel
                    .child(
                        div()
                            .id(("preview", self.preview.revision))
                            .flex()
                            .flex_col()
                            .gap_3()
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .children(blocks.iter().map(|b| b.render())),
                    )
                    .when(truncated, |s| {
                        s.child(
                            div()
                                .text_size(px(12.))
                                .text_color(rgb(MUTED))
                                .child("Showing first 64 KiB"),
                        )
                    })
            }
            Some(Preview::Text(text)) => {
                panel.child(div().text_color(rgb(MUTED)).child(text.clone()))
            }
            _ => panel.child(div().text_color(rgb(MUTED)).child("Loading?")),
        }
    }

    fn body(&self, cx: &mut Context<Self>) -> Div {
        let panel = div().flex().flex_col().flex_1().min_h_0().min_w_0();
        if let Some(report) = &self.report {
            return panel
                .p_4()
                .gap_3()
                .child(button("dismiss-report", Action::Cancel, cx).child("Close report    Esc"))
                .child(match report {
                    Preview::Document(blocks) => div()
                        .id("report")
                        .flex_1()
                        .overflow_y_scroll()
                        .children(blocks.iter().map(|b| b.render()))
                        .into_any_element(),
                    Preview::Text(text) => div().child(text.clone()).into_any_element(),
                    _ => div().child("Loading?").into_any_element(),
                });
        }
        let (glyph, title, hint, confirm) = match self.edit {
            Edit::Indexed => (
                "\u{e721}",
                "Indexed search",
                "Current folder and subfolders. 200 results per page.",
                "Locate",
            ),
            Edit::Palette => ("\u{e945}", "Actions", "Type to filter actions", "Run"),
            Edit::Create(true) => (FOLDER, "New folder", "Folder name", "Create"),
            Edit::Create(false) => (
                "\u{e7c3}",
                "New file",
                "Include the extension in the file name",
                "Create",
            ),
            Edit::Zip => ("\u{e7b8}", "New ZIP archive", "Archive name", "Compress"),
            Edit::Rename if self.targets.len() > 1 => (
                "\u{e8ac}",
                "Rename selection",
                "Use {name}, {n} or regex => replacement",
                "Rename",
            ),
            Edit::Rename => (
                "\u{e8ac}",
                "Rename",
                "File extensions are preserved",
                "Rename",
            ),
            Edit::Confirm(Command::Delete) => (
                "\u{e7ba}",
                "Delete permanently?",
                "This skips the Recycle Bin and cannot be undone.",
                "Delete permanently",
            ),
            Edit::Confirm(_) => (
                "\u{e74d}",
                "Move to Recycle Bin?",
                "Check the selection before continuing.",
                "Recycle",
            ),
            _ => {
                let mut panes = panel.flex_row();
                if let Some(side) = self.side {
                    for i in [side.min(self.active), side.max(self.active)] {
                        panes = panes.child(self.content(i, cx));
                    }
                } else {
                    panes = panes.child(self.content(self.active, cx));
                }
                return panes.when(self.preview.visible, |s| s.child(self.preview_pane(cx)));
            }
        };
        let danger = self.edit == Edit::Confirm(Command::Delete);
        let tint = if danger { 0xff9199 } else { WHITE };
        let dialog = div()
            .flex()
            .flex_col()
            .w_full()
            .max_w(px(640.))
            .max_h_full()
            .min_h_0()
            .when(matches!(self.edit, Edit::Palette | Edit::Indexed), |s| {
                s.flex_1()
            })
            .p(px(20.))
            .gap(px(12.))
            .bg(rgb(SURFACE))
            .child(
                row()
                    .gap_3()
                    .child(row().size(px(38.)).justify_center().child(icon(
                        glyph,
                        if glyph == FOLDER { GOLD } else { tint },
                        19.,
                    )))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(17.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .text_color(rgb(if danger { tint } else { MUTED }))
                                    .child(hint),
                            ),
                    ),
            )
            .when(!matches!(self.edit, Edit::Confirm(_)), |s| {
                s.child(
                    row()
                        .h(px(40.))
                        .flex_shrink_0()
                        .px_3()
                        .bg(rgb(CANVAS))
                        .child(underline())
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .when(self.replace, |s| s.bg(rgb(0x444444)))
                                .child(self.input.clone()),
                        )
                        .child(div().text_color(rgb(WHITE)).child("│")),
                )
            });
        let actions = row()
            .gap_3()
            .justify_end()
            .flex_shrink_0()
            .child(
                button("cancel", Action::Cancel, cx)
                    .px_3()
                    .h(px(32.))
                    .text_color(rgb(MUTED))
                    .child("Cancel   Esc"),
            )
            .child(
                button("submit", Action::Submit, cx)
                    .px_3()
                    .h(px(32.))
                    .gap_3()
                    .text_color(rgb(tint))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(confirm)
                    .child(div().text_size(px(11.)).px_1().child("Enter")),
            );
        let list = div().id("choices").w_full().min_h_0().overflow_y_scroll();
        let dialog = if self.edit == Edit::Indexed {
            dialog
                .child(
                    row()
                        .gap_3()
                        .child(self.search.label())
                        .when(self.search.previous(), |r| {
                            r.child(button("prev-page", Action::Page(false), cx).child("Previous"))
                        })
                        .when(self.search.more, |r| {
                            r.child(button("next-page", Action::Page(true), cx).child("Next"))
                        }),
                )
                .child(
                    list.flex_1()
                        .children(self.search.hits.iter().enumerate().map(|(i, path)| {
                            button(("hit", i), Action::Reveal(path.clone()), cx)
                                .w_full()
                                .h(px(32.))
                                .justify_start()
                                .truncate()
                                .child(path.to_string_lossy().into_owned())
                        })),
                )
        } else if self.edit == Edit::Palette {
            let commands = self.commands();
            dialog.child(
                list.flex_1()
                    .when(commands.is_empty(), |s| s.child("No matching actions"))
                    .children(commands.into_iter().enumerate().map(|(i, (text, action))| {
                        let (name, shortcut) = text.split_once("   ").unwrap_or((text, ""));
                        button(("choice", i), action, cx)
                            .w_full()
                            .h(px(34.))
                            .px_3()
                            .justify_between()
                            .when(i == 0, |s| {
                                s.font_weight(FontWeight::SEMIBOLD).child(side_mark())
                            })
                            .child(name)
                            .when(!shortcut.is_empty(), |s| {
                                s.child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(rgb(WHITE))
                                        .child(shortcut),
                                )
                            })
                    })),
            )
        } else {
            let rename = (self.edit == Edit::Rename)
                .then(|| super::files::naming(&self.input, self.targets.len() == 1));
            dialog.when(!self.targets.is_empty(), |s| {
                s.child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(MUTED))
                        .child(format!("{} selected", self.targets.len())),
                )
                .child(
                    list.max_h(px(180.))
                        .children(self.targets.iter().take(100).enumerate().map(|(i, p)| {
                            let item = div().w_full().py_1();
                            if let Some(rule) = &rename {
                                let name = match rule {
                                    Ok(rule) => rule(p, self.directories[i], i)
                                        .unwrap_or_else(|e| e.to_string()),
                                    Err(e) => e.to_string(),
                                };
                                item.child(format!("{} -> {name}", label(p)))
                            } else {
                                item.child(label(p))
                            }
                        }))
                        .when(self.targets.len() > 100, |s| {
                            s.child(format!("and {} more", self.targets.len() - 100))
                        }),
                )
            })
        };
        panel.items_center().justify_center().p_4().child(enter(
            dialog.child(actions),
            "palette-enter",
            self.motion && self.edit == Edit::Palette,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::activity_position;
    use std::time::Duration;

    #[test]
    fn loading_bar_skips_fast_opens_and_stays_inside_the_field() {
        let position = |ms| activity_position(Duration::from_millis(ms));
        assert_eq!(position(179), None);
        assert_eq!(position(180), Some(0.));
        assert_eq!(position(980), Some(0.78));
        assert_eq!(position(1780), Some(0.));
        for ms in 180..=1780 {
            assert!((0.0..=0.78).contains(&position(ms).unwrap()));
        }
    }
}
