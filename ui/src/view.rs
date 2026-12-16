use super::{Action, Edit, Explorer, Place, Sort};
use crate::browser::{bytes, file_type, label};
use gpui::{prelude::*, *};
use irafiles::Kind;

const CANVAS: u32 = 0x191a1e;
const RAIL: u32 = 0x111216;
const SURFACE: u32 = 0x222329;
const LINE: u32 = 0x303137;
const ACCENT: u32 = 0xb4c2ff;
const ACTIVE: u32 = 0x30364e;
const INK: u32 = 0xf3f3f5;
const MUTED: u32 = 0xaaaeb9;
const FOLDER: &str = "\u{e8b7}";
const GOLD: u32 = 0xf5c777;

// Only animate small decorations outside the virtual list. GPUI stops
// requesting frames when a non-repeating animation reaches its end.
fn transition() -> Animation {
    Animation::new(std::time::Duration::from_millis(150)).with_easing(|t| 1. - (1. - t).powi(3))
}

// Cut the rail color out of a small square to join the tab to the toolbar.
fn tab_corner(left: bool) -> Div {
    div()
        .absolute()
        .bottom_0()
        .size(px(10.))
        .overflow_hidden()
        .bg(rgb(SURFACE))
        .when(left, |s| s.left(px(-10.)))
        .when(!left, |s| s.right(px(-10.)))
        .child(
            div()
                .absolute()
                .bottom_0()
                .size(px(20.))
                .when(left, |s| s.right_0())
                .when(!left, |s| s.left_0())
                .bg(rgb(RAIL))
                .when(left, |s| s.rounded_br(px(10.)))
                .when(!left, |s| s.rounded_bl(px(10.))),
        )
}

fn row() -> Div {
    div().flex().flex_row().items_center()
}
fn icon(glyph: &'static str, color: u32, size: f32) -> Div {
    // Keep the folder tab distinct from document glyphs at small sizes.
    if glyph == FOLDER {
        return div()
            .flex()
            .flex_col()
            .justify_center()
            .size(px(size))
            .child(
                div()
                    .w(px(size * 0.46))
                    .h(px(size * 0.15))
                    .rounded_t(px(1.5))
                    .bg(rgb(color)),
            )
            .child(
                div()
                    .w_full()
                    .h(px(size * 0.62))
                    .rounded_b(px(2.))
                    .rounded_tr(px(2.))
                    .bg(rgb(color)),
            );
    }
    div()
        .font_family("Segoe MDL2 Assets")
        .text_size(px(size))
        .text_color(rgb(color))
        .child(glyph)
}

fn button(id: impl Into<ElementId>, action: Action, cx: &mut Context<Explorer>) -> Stateful<Div> {
    row()
        .id(id)
        .rounded_md()
        .justify_center()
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
                button((group, i), Action::Visit(place.path.clone()), cx)
                    .justify_start()
                    .gap(px(12.))
                    .px(px(13.))
                    .h(px(36.))
                    .when(active, |s| s.bg(rgb(ACTIVE)).text_color(rgb(ACCENT)))
                    .child(icon(place.glyph, if active { ACCENT } else { MUTED }, 16.))
                    .child(place.title.clone())
            }))
    }

    fn sidebar(&self, cx: &mut Context<Self>) -> Div {
        div()
            .w(px(184.))
            .h_full()
            .flex_shrink_0()
            .bg(rgb(RAIL))
            .border_r_1()
            .border_color(rgb(LINE))
            .flex()
            .flex_col()
            .child(
                div()
                    .id("side-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(11.))
                    .child(heading("Quick access").mt(px(20.)))
                    .child(self.places(&self.pins, "pin", cx))
                    .child(heading("This PC"))
                    .child(self.places(&self.drives, "drive", cx)),
            )
            .child(
                row()
                    .mx(px(16.))
                    .border_t_1()
                    .border_color(rgb(LINE))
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
            .h(px(46.))
            .pt(px(8.))
            .flex_shrink_0()
            .bg(rgb(RAIL))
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
                        row()
                            .w(px(178.))
                            .relative()
                            .h(px(38.))
                            .flex_shrink_0()
                            .px(px(4.))
                            .rounded_t(px(10.))
                            .text_color(rgb(if active { INK } else { MUTED }))
                            .when(active, |s| {
                                s.bg(rgb(SURFACE))
                                    .child(tab_corner(true))
                                    .child(tab_corner(false))
                            })
                            .child(
                                button(("tab", i), Action::Switch(i), cx)
                                    .flex_1()
                                    .min_w_0()
                                    .h(px(30.))
                                    .pl(px(8.))
                                    .justify_start()
                                    .gap(px(10.))
                                    .child({
                                        let folder =
                                            icon(FOLDER, if active { GOLD } else { MUTED }, 14.);
                                        if active && self.animate_tab {
                                            folder
                                                .with_animation(
                                                    ("tab-icon", i),
                                                    transition(),
                                                    |icon, t| icon.opacity(t).mt(px(6. * (1. - t))),
                                                )
                                                .into_any_element()
                                        } else {
                                            folder.into_any_element()
                                        }
                                    })
                                    .child(div().truncate().child(label(&t.root))),
                            )
                            .when(self.tabs.len() > 1, |s| {
                                s.child(
                                    button(("close", i), Action::Close(i), cx)
                                        .size(px(22.))
                                        .child(icon("\u{e711}", MUTED, 10.)),
                                )
                            })
                    })),
            )
            .child(tool("add", "\u{e710}", Action::NewTab, true, cx))
    }

    fn toolbar(&self, cx: &mut Context<Self>) -> Div {
        let t = self.tab();
        let address = self.edit == Edit::Address;
        let search = self.edit == Edit::Search;
        let mut path = row()
            .id("path")
            .h(px(36.))
            .min_w_0()
            .flex_1()
            .rounded_md()
            .bg(rgb(CANVAS))
            .border_1()
            .border_color(rgb(if address { ACCENT } else { LINE }))
            .px(px(10.))
            .overflow_hidden();
        if address {
            path = path.child(
                div()
                    .truncate()
                    .when(self.replace, |s| s.bg(rgb(0x444d73)))
                    .child(format!("{}│", self.address)),
            );
        } else {
            let mut crumbs: Vec<_> = t.root.ancestors().take(3).collect();
            crumbs.reverse();
            path = path.child(
                button("edit-path", Action::Address, cx)
                    .size(px(24.))
                    .child(icon(FOLDER, ACCENT, 15.)),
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
            .h(px(60.))
            .bg(rgb(SURFACE))
            .flex_shrink_0()
            .gap(px(4.))
            .border_b_1()
            .border_color(rgb(LINE))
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
                    .w(px(194.))
                    .h(px(36.))
                    .rounded_md()
                    .px(px(10.))
                    .bg(rgb(CANVAS))
                    .border_1()
                    .border_color(rgb(if search { ACCENT } else { LINE }))
                    .child(
                        button("search", Action::Search, cx)
                            .justify_start()
                            .gap(px(9.))
                            .h_full()
                            .flex_1()
                            .min_w_0()
                            .child(icon("\u{e721}", MUTED, 14.))
                            .child(
                                div()
                                    .truncate()
                                    .when(search && self.replace, |s| s.bg(rgb(0x444d73)))
                                    .text_color(rgb(if empty && !search { MUTED } else { INK }))
                                    .child(text),
                            ),
                    )
                    .when(empty && !search, |s| {
                        s.child(
                            div()
                                .text_size(px(11.))
                                .text_color(rgb(MUTED))
                                .px(px(5.))
                                .py(px(1.))
                                .rounded_sm()
                                .border_1()
                                .border_color(rgb(LINE))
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
    }
}

fn command(
    id: &'static str,
    glyph: &'static str,
    label: &'static str,
    action: Action,
    cx: &mut Context<Explorer>,
) -> Stateful<Div> {
    button(id, action, cx)
        .h(px(28.))
        .px(px(7.))
        .gap(px(7.))
        .flex_shrink_0()
        .child(icon(glyph, ACCENT, 13.))
        .child(label)
}

fn command_separator() -> Div {
    div().w(px(1.)).h(px(22.)).flex_shrink_0().bg(rgb(LINE))
}

impl Explorer {
    fn command_bar(&self, cx: &mut Context<Self>) -> Div {
        let tab = self.tab();
        let direction = if tab.descending {
            "\u{e70d}"
        } else {
            "\u{e70e}"
        };
        row()
            .h(px(40.))
            .flex_shrink_0()
            .px(px(12.))
            .gap(px(5.))
            .text_size(px(12.))
            .border_b_1()
            .border_color(rgb(LINE))
            .child(command(
                "new-tab-command",
                "\u{e710}",
                "New tab",
                Action::NewTab,
                cx,
            ))
            .child(command(
                "copy-path",
                "\u{e8c8}",
                "Copy path",
                Action::CopyPath,
                cx,
            ))
            .child(tool("refresh", "\u{e72c}", Action::Refresh, true, cx))
            .child(command_separator())
            .children(
                [
                    (Sort::Name, "sort-name-command", "Name"),
                    (Sort::Size, "sort-size-command", "Size"),
                ]
                .map(|(sort, id, label)| {
                    let active = tab.sort == sort;
                    command(
                        id,
                        if active { direction } else { "\u{e8cb}" },
                        label,
                        Action::Order(sort),
                        cx,
                    )
                    .when(active, |s| s.bg(rgb(ACTIVE)))
                }),
            )
            .child(command_separator())
            .child(
                command("filter-command", "\u{e71c}", "Filter", Action::Search, cx)
                    .when(self.edit == Edit::Search || !tab.query.is_empty(), |s| {
                        s.bg(rgb(ACTIVE))
                    }),
            )
            .child(div().flex_1())
            .child(
                command(
                    "details-command",
                    "\u{e946}",
                    "Details",
                    Action::ToggleDetails,
                    cx,
                )
                .when(self.show_details, |s| s.bg(rgb(ACTIVE))),
            )
    }

    fn content(&self, cx: &mut Context<Self>) -> Div {
        let t = self.tab();
        let arrow = if t.descending { "\u{e70d}" } else { "\u{e70e}" };
        let count = t.len();
        let header = row()
            .h(px(38.))
            .mx(px(20.))
            .px(px(12.))
            .flex_shrink_0()
            .border_b_1()
            .border_color(rgb(LINE))
            .text_size(px(12.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(MUTED))
            .child(
                button("order-name", Action::Order(Sort::Name), cx)
                    .h_full()
                    .gap(px(8.))
                    .justify_start()
                    .flex_1()
                    .child("Name")
                    .when(t.sort == Sort::Name, |s| s.child(icon(arrow, ACCENT, 11.))),
            )
            .child(div().w(px(150.)).child("Type"))
            .child(
                button("order-size", Action::Order(Sort::Size), cx)
                    .w(px(102.))
                    .h_full()
                    .justify_end()
                    .gap(px(7.))
                    .child("Size")
                    .when(t.sort == Sort::Size, |s| s.child(icon(arrow, ACCENT, 11.))),
            );
        let mut content = div().flex().flex_col().flex_1().min_h_0().child(header);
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
                        ACCENT,
                        33.,
                    ))
                    .child(empty)
                    .when(t.error.is_some(), |s| {
                        s.child(
                            button("retry", Action::Refresh, cx)
                                .px(px(15.))
                                .py(px(6.))
                                .bg(rgb(ACTIVE))
                                .text_color(rgb(ACCENT))
                                .child("Try again"),
                        )
                    }),
            );
        } else {
            content = content.child(
                uniform_list(
                    ("rows", self.active),
                    count,
                    cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                        let t = this.tab();
                        range
                            .filter_map(|i| {
                                let entry = t.entry(i)?;
                                let (glyph, tint) = match entry.kind {
                                    Kind::Directory => (FOLDER, GOLD),
                                    Kind::Symlink => ("\u{e71b}", ACCENT),
                                    _ => match entry
                                        .path
                                        .extension()
                                        .and_then(|s| s.to_str())
                                        .unwrap_or("")
                                        .to_ascii_lowercase()
                                        .as_str()
                                    {
                                        "png" | "jpg" | "jpeg" | "bmp" | "gif" | "webp" => {
                                            ("\u{eb9f}", 0x83dbc9)
                                        }
                                        "rs" | "ts" | "js" | "css" | "html" | "py" | "cpp" => {
                                            ("\u{e943}", 0xb5abff)
                                        }
                                        "md" | "txt" | "docx" => ("\u{e8a5}", 0xb7c9dc),
                                        "zip" | "7z" | "rar" => ("\u{e7b8}", 0xe4ac78),
                                        _ => ("\u{e7c3}", MUTED),
                                    },
                                };
                                let selected = t.selected == Some(i);
                                Some(
                                    row()
                                        .id(("entry", i))
                                        .w_full()
                                        .h(px(38.))
                                        .rounded_md()
                                        .px(px(12.))
                                        .when(selected, |s| s.bg(rgb(ACTIVE)))
                                        .on_click(cx.listener(
                                            move |this, event: &ClickEvent, window, cx| {
                                                this.action(
                                                    if event.click_count() == 2 {
                                                        Action::Activate(i)
                                                    } else {
                                                        Action::Select(i)
                                                    },
                                                    window,
                                                    cx,
                                                )
                                            },
                                        ))
                                        .child(
                                            row()
                                                .flex_1()
                                                .min_w_0()
                                                .gap(px(12.))
                                                .pr(px(16.))
                                                .child(icon(glyph, tint, 17.))
                                                .child(div().truncate().child(label(&entry.path))),
                                        )
                                        .child(
                                            div()
                                                .w(px(150.))
                                                .truncate()
                                                .text_color(rgb(MUTED))
                                                .child(file_type(entry)),
                                        )
                                        .child(
                                            div()
                                                .w(px(102.))
                                                .text_right()
                                                .text_color(rgb(MUTED))
                                                .child(bytes(entry.bytes)),
                                        ),
                                )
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
                s.child(
                    div()
                        .px(px(24.))
                        .py(px(8.))
                        .border_t_1()
                        .border_color(rgb(LINE))
                        .bg(rgb(SURFACE))
                        .text_size(px(12.))
                        .truncate()
                        .child(details),
                )
            })
            .child(
                row()
                    .border_t_1()
                    .border_color(rgb(LINE))
                    .px(px(24.))
                    .h(px(35.))
                    .flex_shrink_0()
                    .gap(px(9.))
                    .text_size(px(12.))
                    .text_color(rgb(MUTED))
                    .when(self.copied, |s| {
                        s.child(div().w(px(16.)).child(
                            icon("\u{e73e}", 0x84dfbc, 13.).with_animation(
                                "copied",
                                transition(),
                                |mark, t| mark.opacity(t).ml(px(5. * (1. - t))),
                            ),
                        ))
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

impl Render for Explorer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.tabs[self.active].poll(&self.engine);
        if self.opening.as_ref().is_some_and(|job| job.is_finished()) {
            self.message = self
                .opening
                .take()
                .unwrap()
                .join()
                .unwrap_or_else(|_| Err("Windows could not open this file".into()))
                .err();
        }
        if self.tab().busy() || self.opening.is_some() {
            cx.on_next_frame(window, |_, _, cx| cx.notify());
        }
        row()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .size_full()
            .bg(rgb(CANVAS))
            .font_family("Segoe UI")
            .text_size(px(14.))
            .text_color(rgb(INK))
            .child(self.sidebar(cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(self.tabs(cx))
                    .child(self.toolbar(cx))
                    .child(self.command_bar(cx))
                    .child(self.content(cx)),
            )
    }
}
