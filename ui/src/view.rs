use super::{Action, Edit, Explorer, Place, Sort};
use crate::browser::{bytes, file_type, label};
use gpui::{prelude::*, *};
use irafiles::Kind;

const CANVAS: u32 = 0x15161c;
const RAIL: u32 = 0x1c1d25;
const SURFACE: u32 = 0x242630;
const HOVER: u32 = 0x2b2e3b;
const LINE: u32 = 0x30323c;
const ACCENT: u32 = 0xb6abff;
const ACTIVE: u32 = 0x36324f;
const INK: u32 = 0xeff0f7;
const MUTED: u32 = 0xa2a6b8;
const GOLD: u32 = 0xf5c777;

fn row() -> Div {
    div().flex().flex_row().items_center()
}
fn icon(glyph: &'static str, color: u32, size: f32) -> Div {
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
        .cursor_pointer()
        .justify_center()
        .hover(|s| s.bg(rgb(HOVER)))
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
        .text_size(px(11.))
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
            .w(px(208.))
            .h_full()
            .flex_shrink_0()
            .bg(rgb(RAIL))
            .border_r_1()
            .border_color(rgb(LINE))
            .flex()
            .flex_col()
            .child(
                row()
                    .h(px(67.))
                    .pl(px(22.))
                    .gap(px(11.))
                    .flex_shrink_0()
                    .child(
                        row()
                            .size(px(31.))
                            .bg(rgb(0x9581fa))
                            .rounded_lg()
                            .justify_center()
                            .child(icon("\u{e8b7}", 0xffffff, 19.)),
                    )
                    .child(
                        div()
                            .text_size(px(20.))
                            .font_weight(FontWeight::BOLD)
                            .child("IraFiles"),
                    ),
            )
            .child(
                div()
                    .id("side-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(11.))
                    .child(heading("QUICK ACCESS").mt(px(9.)))
                    .child(self.places(&self.pins, "pin", cx))
                    .child(heading("THIS PC"))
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
            .h(px(49.))
            .flex_shrink_0()
            .bg(rgb(RAIL))
            .px(px(12.))
            .gap(px(6.))
            .child(
                row()
                    .id("tabs")
                    .min_w_0()
                    .overflow_x_scroll()
                    .gap(px(6.))
                    .children(self.tabs.iter().enumerate().map(|(i, t)| {
                        let active = i == self.active;
                        row()
                            .w(px(172.))
                            .h(px(33.))
                            .flex_shrink_0()
                            .px(px(4.))
                            .rounded_md()
                            .when(active, |s| s.bg(rgb(0x313341)))
                            .child(
                                button(("tab", i), Action::Switch(i), cx)
                                    .flex_1()
                                    .min_w_0()
                                    .h_full()
                                    .pl(px(8.))
                                    .justify_start()
                                    .gap(px(10.))
                                    .child(icon("\u{e8b7}", if active { GOLD } else { MUTED }, 14.))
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
            .bg(rgb(SURFACE))
            .border_1()
            .border_color(rgb(if address { ACCENT } else { LINE }))
            .px(px(10.))
            .overflow_hidden();
        if address {
            path = path.child(
                div()
                    .truncate()
                    .when(self.replace, |s| s.bg(rgb(0x514575)))
                    .child(format!("{}│", self.address)),
            );
        } else {
            let mut crumbs: Vec<_> = t.root.ancestors().take(3).collect();
            crumbs.reverse();
            path = path.child(
                button("edit-path", Action::Address, cx)
                    .size(px(24.))
                    .child(icon("\u{e8b7}", ACCENT, 15.)),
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
            .h(px(65.))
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
            .child(tool("refresh", "\u{e72c}", Action::Refresh, true, cx))
            .child(path.ml(px(7.)))
            .child(
                row()
                    .ml(px(8.))
                    .w(px(219.))
                    .h(px(36.))
                    .rounded_md()
                    .px(px(10.))
                    .bg(rgb(SURFACE))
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
                                    .when(search && self.replace, |s| s.bg(rgb(0x514575)))
                                    .text_color(rgb(if empty && !search { MUTED } else { INK }))
                                    .child(text),
                            ),
                    )
                    .when(empty && !search, |s| {
                        s.child(
                            div()
                                .text_size(px(11.))
                                .text_color(rgb(MUTED))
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

impl Explorer {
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
        let mut content = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(
                row()
                    .px(px(24.))
                    .h(px(72.))
                    .gap(px(14.))
                    .flex_shrink_0()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(24.))
                            .min_w_0()
                            .truncate()
                            .child(label(&t.root)),
                    )
                    .child(
                        div()
                            .bg(rgb(SURFACE))
                            .rounded_md()
                            .text_color(rgb(MUTED))
                            .text_size(px(12.))
                            .px(px(9.))
                            .py(px(3.))
                            .child(count.to_string()),
                    )
                    .child(div().flex_1())
                    .child(
                        button("copy-path", Action::CopyPath, cx)
                            .h(px(31.))
                            .px(px(10.))
                            .gap(px(8.))
                            .flex_shrink_0()
                            .border_1()
                            .border_color(rgb(LINE))
                            .child(icon("\u{e8c8}", ACCENT, 14.))
                            .child("Copy path"),
                    ),
            )
            .child(header);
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
                            "\u{e8b7}"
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
                                    Kind::Directory => ("\u{e8b7}", GOLD),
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
                                            ("\u{e943}", 0x92beff)
                                        }
                                        "md" | "txt" | "docx" => ("\u{e8a5}", 0x90bffa),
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
                                        .cursor_pointer()
                                        .when(selected, |s| s.bg(rgb(ACTIVE)))
                                        .when(!selected, |s| {
                                            s.hover(|style| style.bg(rgb(SURFACE)))
                                        })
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
        content.child(
            row()
                .border_t_1()
                .border_color(rgb(LINE))
                .px(px(24.))
                .h(px(35.))
                .flex_shrink_0()
                .gap(px(9.))
                .text_size(px(12.))
                .text_color(rgb(MUTED))
                .child(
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
                .child(div().flex_1().truncate().child(status))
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
                    .child(self.content(cx)),
            )
    }
}
