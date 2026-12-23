use super::commands::MenuTarget;
use super::{Action, Command, Edit, Explorer, Layout, Sort, Theme, preview::Preview, sidebar};
use crate::browser::{self, bytes, file_type, label};
use gpui::{prelude::*, *};
use irafiles::Kind;
use std::path::PathBuf;
struct TabDrag(usize);
struct FilesDrag {
    // Exactly one destination consumes the selection, even after changing panes.
    paths: std::cell::Cell<Option<Vec<PathBuf>>>,
    path: PathBuf,
}
fn outside_client(pos: Point<Pixels>, size: Size<Pixels>) -> bool {
    pos.x < px(0.) || pos.y < px(0.) || pos.x >= size.width || pos.y >= size.height
}

impl Explorer {
    fn export_drag(&mut self, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        if cx.stop_active_drag(window) {
            self.hover = None;
            self.marquee = None;
            self.modal_shell(Command::Drag, paths, cx);
            cx.notify();
        }
    }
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
        let Some(paths) = d.paths.take() else {
            return;
        };
        if paths.iter().any(|p| target.starts_with(p)) {
            return;
        }
        let m = w.modifiers();
        this.action(
            Action::DropFiles(paths, target.clone(), m.control, m.shift),
            w,
            cx,
        );
    }))
    .on_mouse_move(cx.listener(move |this, _: &MouseMoveEvent, w, cx| {
        let Some(drop) = this.incoming.pending.take() else {
            return;
        };
        cx.stop_propagation();
        if drop
            .paths
            .iter()
            .any(|p| path.starts_with(p) || p.parent() == Some(path.as_path()))
        {
            this.incoming.pending.set(Some(drop));
            return;
        }
        this.action(
            Action::DropFiles(drop.paths, path.clone(), drop.force_copy, drop.shift),
            w,
            cx,
        );
    }))
}

const CANVAS: u32 = 0x000000;
const SURFACE: u32 = 0x0c0c0c;
const INK: u32 = 0xe5e5e5;
const MUTED: u32 = 0x929292;
const WHITE: u32 = 0xffffff;
const LAVENDER: u32 = 0xc5a5f1;
const GRAPHITE: u32 = 0x12141b;
const VIOLET: u32 = 0xb6acff;
#[derive(Clone, Copy)]
struct Palette {
    theme: Theme,
    canvas: u32,
    surface: u32,
    ink: u32,
    muted: u32,
    accent: u32,
    selection: u32,
    track: u32,
    danger: u32,
    success: u32,
    drive: u32,
}

impl Theme {
    fn palette(self) -> Palette {
        let c = sidebar_colors(self);
        let light = self == Theme::Light;
        Palette {
            theme: self,
            canvas: match self {
                Theme::Light => WHITE,
                Theme::Dark => GRAPHITE,
                Theme::Black => CANVAS,
            },
            surface: match self {
                Theme::Light => c.bg,
                Theme::Dark => c.bg,
                Theme::Black => SURFACE,
            },
            ink: c.ink,
            muted: c.muted,
            accent: match self {
                Theme::Light => 0x095932,
                Theme::Dark => LAVENDER,
                Theme::Black => WHITE,
            },
            selection: if self == Theme::Black {
                0x3a3a3a
            } else {
                c.active_bg
            },
            track: c.bar_track,
            danger: if light { 0xab2739 } else { 0xf5898a },
            success: if light { 0x166744 } else { 0x84dfbc },
            drive: if light { 0x20688b } else { 0x78d6ed },
        }
    }
}

impl Palette {
    fn icon(self, color: u32) -> u32 {
        if self.theme != Theme::Light {
            return color;
        }
        match color {
            VIOLET | 0x51dab6 | 0x58d9ad | 0x83dbc9 => self.success,
            0x77bdff | 0x8cafff | 0x74afff | 0x78d6ed | 0x62c6e8 => self.drive,
            0xef91c3 | 0xff8087 | 0xff937c | 0xe796ed => self.danger,
            0xc69cff | 0xb5abff | 0xc89aff => 0x6844a0,
            0xff996f | 0xe4ac78 => 0x95511d,
            0xb7c9dc => self.muted,
            _ => color,
        }
    }
}

const TAB_HEIGHT: f32 = 44.;
const TOOLBAR_HEIGHT: f32 = 44.;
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
fn selection_outline(colors: Palette) -> Div {
    div()
        .absolute()
        .inset_0()
        .border_1()
        .border_color(rgb(colors.accent))
        .when(colors.theme != Theme::Black, |s| s.rounded_sm())
}

fn selection_mark(colors: Palette, seq: u64, animate: bool) -> AnyElement {
    let mark = selection_outline(colors);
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

fn side_mark(accent: u32) -> Div {
    div()
        .absolute()
        .left_0()
        .top(px(6.))
        .bottom(px(6.))
        .w(px(1.))
        .bg(rgb(accent))
}
fn underline(accent: u32) -> Div {
    div()
        .absolute()
        .bottom_0()
        .left_0()
        .right_0()
        .h(px(1.))
        .bg(rgb(accent))
}

fn tab_underline(seq: u64, enabled: bool) -> AnyElement {
    if !enabled || seq == 0 {
        return underline(WHITE).into_any_element();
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

fn divider(colors: Palette) -> Div {
    div()
        .flex_shrink_0()
        .w(px(1.))
        .h(px(21.))
        .mx(px(7.))
        .bg(rgb(colors.track))
}

fn header_folder(color: u32) -> Div {
    // Draw the outline in two parts so the tab opens into the folder body.
    div()
        .relative()
        .flex_shrink_0()
        .w(px(17.))
        .h(px(14.))
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .w(px(9.))
                .h(px(5.))
                .rounded_t(px(2.))
                .border_2()
                .border_b_0()
                .border_color(rgb(color)),
        )
        .child(
            div()
                .absolute()
                .top(px(3.))
                .left_0()
                .w_full()
                .bottom_0()
                .rounded_b(px(3.))
                .border_2()
                .border_t_0()
                .border_color(rgb(color)),
        )
        .child(
            div()
                .absolute()
                .top(px(3.))
                .right_0()
                .w(px(10.))
                .h(px(2.))
                .rounded_tr(px(2.))
                .bg(rgb(color)),
        )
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

impl Explorer {
    fn button(
        &self,
        id: impl Into<ElementId>,
        action: Action,
        cx: &mut Context<Explorer>,
    ) -> Stateful<Div> {
        let hover = self.theme.palette().accent;
        row()
            .id(id)
            .hover(|s| s.text_color(rgb(hover)))
            .justify_center()
            .active(|s| s.opacity(0.72))
            .on_click(
                cx.listener(move |this, _, window, cx| this.action(action.clone(), window, cx)),
            )
    }

    fn tool(
        &self,
        id: &'static str,
        glyph: &'static str,
        action: Action,
        enabled: bool,
        cx: &mut Context<Explorer>,
    ) -> Stateful<Div> {
        self.button(id, action, cx)
            .size(px(31.))
            .flex_shrink_0()
            .child(icon(
                glyph,
                if enabled {
                    self.theme.palette().ink
                } else if self.theme == Theme::Light {
                    0xaaa79e
                } else {
                    0x595c6a
                },
                14.,
            ))
    }
}

struct SidebarColors {
    bg: u32,
    hover: u32,
    active_bg: u32,
    guide: u32,
    bar_track: u32,
    ink: u32,
    muted: u32,
}

fn sidebar_colors(theme: Theme) -> SidebarColors {
    match theme {
        Theme::Black => SidebarColors {
            bg: CANVAS,
            hover: 0x101010,
            active_bg: 0x181818,
            guide: 0x1c1c1c,
            bar_track: 0x1f1f1f,
            ink: INK,
            muted: MUTED,
        },
        Theme::Dark => SidebarColors {
            bg: 0x1c1e27,
            hover: 0x292b36,
            active_bg: 0x343043,
            guide: 0x424450,
            bar_track: 0x393b47,
            ink: 0xf2f2f5,
            muted: 0xb7b9c5,
        },
        Theme::Light => SidebarColors {
            bg: 0xf8f5ed,
            hover: 0xeeeade,
            active_bg: 0xdcebd9,
            guide: 0xdad6ca,
            bar_track: 0xdad6ca,
            ink: 0x20231f,
            muted: 0x55584f,
        },
    }
}

struct SidebarRow {
    path: PathBuf,
    title: String,
    glyph: &'static str,
    tint: u32,
    depth: usize,
    expandable: bool,
    unpin: bool,
    capacity: Option<(u64, u64)>,
}

fn sb_button(
    id: impl Into<ElementId>,
    action: Action,
    hover_bg: u32,
    cx: &mut Context<Explorer>,
) -> Stateful<Div> {
    row()
        .id(id)
        .hover(move |s| s.bg(rgb(hover_bg)))
        .justify_center()
        .cursor_pointer()
        .on_click(cx.listener(move |this, _, window, cx| this.action(action.clone(), window, cx)))
}

impl Explorer {
    fn section_header(
        &self,
        id: &'static str,
        title: &'static str,
        section: sidebar::Section,
        c: &SidebarColors,
        extra: Option<(&'static str, &'static str, Action)>,
        cx: &mut Context<Self>,
    ) -> Div {
        let collapsed = self.sidebar.is_collapsed(section);
        let mut bar = row()
            .mt(px(12.))
            .mb(px(3.))
            .px(px(6.))
            .h(px(24.))
            .gap(px(4.));
        bar = bar.child(
            sb_button(id, Action::ToggleSection(section), c.hover, cx)
                .flex_1()
                .min_w_0()
                .h_full()
                .justify_start()
                .gap(px(5.))
                .px(px(4.))
                .child(icon(
                    if collapsed { "\u{e76c}" } else { "\u{e70d}" },
                    c.muted,
                    8.,
                ))
                .child(
                    div()
                        .text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(c.muted))
                        .truncate()
                        .child(title),
                ),
        );
        if let Some((btn_id, glyph, action)) = extra {
            bar = bar.child(
                sb_button(btn_id, action, c.hover, cx)
                    .size(px(22.))
                    .child(icon(glyph, c.muted, 11.)),
            );
        }
        bar
    }

    fn sidebar_item_row(
        &self,
        nid: &mut usize,
        item: SidebarRow,
        c: &SidebarColors,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let SidebarRow {
            path,
            title,
            glyph,
            tint,
            depth,
            expandable,
            unpin,
            capacity,
        } = item;
        let id = *nid;
        *nid += 1;
        let active = self.edit != Edit::ThisPc && self.tab().root == path;
        let expanded = expandable && self.sidebar.is_expanded(&path);
        let loading = expandable && self.sidebar.is_loading(&path);
        let path_click = path.clone();
        let path_mid = path.clone();
        let path_ctx = path.clone();
        let path_toggle = path.clone();
        let path_drop = path.clone();
        let path_unpin = path;

        let indent = (depth as f32) * 14.;
        let height = if capacity.is_some() { 44. } else { 29. };
        let mut line = row()
            .id(("sb-row", id))
            .relative()
            .w_full()
            .h(px(height))
            .pl(px(6. + indent))
            .pr(px(6.))
            .gap(px(4.))
            .cursor_pointer()
            .when(active, |s| s.bg(rgb(c.active_bg)))
            .when(!active, |s| s.hover(|h| h.bg(rgb(c.hover))))
            .on_click(cx.listener(move |this, _, w, cx| {
                this.action(Action::Visit(path_click.clone()), w, cx);
            }))
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |this, _, w, cx| {
                    cx.stop_propagation();
                    this.action(Action::Tab(path_mid.clone()), w, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e: &MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    this.context_menu(
                        MenuTarget::Sidebar(path_ctx.clone()),
                        e.modifiers.shift,
                        w,
                        cx,
                    );
                }),
            );

        // Subtle vertical tree guide lines for nested levels.
        for level in 0..depth {
            line = line.child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(14. + (level as f32) * 14.))
                    .w(px(1.))
                    .bg(rgb(c.guide)),
            );
        }

        // Tree chevron (toggles children without navigating away).
        if expandable {
            let chevron = if loading {
                "\u{e895}"
            } else if expanded {
                "\u{e70d}"
            } else {
                "\u{e76c}"
            };
            line = line.child(
                div()
                    .id(("sb-exp", id))
                    .size(px(18.))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .hover(|s| s.bg(rgb(c.active_bg)))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _, w, cx| {
                        cx.stop_propagation();
                        this.action(Action::ToggleTree(path_toggle.clone()), w, cx);
                    }))
                    .child(icon(chevron, if loading { c.ink } else { c.muted }, 8.5)),
            );
        } else {
            line = line.child(div().w(px(6.)).flex_shrink_0());
        }

        // Folder / drive icon.
        line = line.child(
            row()
                .justify_center()
                .size(px(20.))
                .flex_shrink_0()
                .child(icon(
                    glyph,
                    if self.theme == Theme::Dark && glyph != FOLDER {
                        c.ink
                    } else {
                        self.theme.palette().icon(tint)
                    },
                    14.,
                )),
        );

        // Label (plus free space + capacity bar for drives).
        if let Some((free, total)) = capacity {
            let used_ratio =
                ((total.saturating_sub(free)) as f32 / total.max(1) as f32).clamp(0., 1.);
            let bar_color = if used_ratio > 0.9 {
                self.theme.palette().danger
            } else {
                self.theme.palette().drive
            };
            line = line.child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        row()
                            .gap(px(4.))
                            .min_w_0()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(12.5))
                                    .text_color(rgb(c.ink))
                                    .when(active, |s| s.font_weight(FontWeight::SEMIBOLD))
                                    .truncate()
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(rgb(c.muted))
                                    .flex_shrink_0()
                                    .child(bytes(Some(free))),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(px(2.))
                            .bg(rgb(c.bar_track))
                            .child(div().h_full().w(relative(used_ratio)).bg(rgb(bar_color))),
                    ),
            );
        } else {
            line = line.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(12.5))
                    .text_color(rgb(c.ink))
                    .when(active, |s| s.font_weight(FontWeight::SEMIBOLD))
                    .truncate()
                    .child(title),
            );
        }

        if unpin {
            line = line.child(
                div()
                    .id(("sb-unpin", id))
                    .size(px(18.))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .hover(|s| s.bg(rgb(c.active_bg)))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _, w, cx| {
                        cx.stop_propagation();
                        this.action(Action::UnpinFavorite(path_unpin.clone()), w, cx);
                    }))
                    .child(icon("\u{e711}", c.muted, 8.5)),
            );
        }

        destination(line, path_drop, cx)
    }

    fn sidebar_branch(
        &self,
        nid: &mut usize,
        root: &std::path::Path,
        c: &SidebarColors,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut items: Vec<AnyElement> = Vec::new();
        if !self.sidebar.is_expanded(root) {
            return items;
        }
        if let Some(err) = self.sidebar.root_error(root) {
            items.push(
                div()
                    .pl(px(34.))
                    .py(px(2.))
                    .text_size(px(11.))
                    .text_color(rgb(self.theme.palette().danger))
                    .truncate()
                    .child(err.to_owned())
                    .into_any_element(),
            );
            return items;
        }
        let rows = self.sidebar.descendants(root);
        if rows.is_empty() && !self.sidebar.is_loading(root) {
            items.push(
                div()
                    .pl(px(34.))
                    .py(px(2.))
                    .text_size(px(11.))
                    .text_color(rgb(c.muted))
                    .child("No subfolders")
                    .into_any_element(),
            );
            return items;
        }
        for node in rows {
            let folder_tint = if node.expanded { 0xffcf77 } else { GOLD };
            let name = label(&node.path);
            let row_el = self.sidebar_item_row(
                nid,
                SidebarRow {
                    path: node.path.clone(),
                    title: name,
                    glyph: FOLDER,
                    tint: folder_tint,
                    depth: node.depth,
                    expandable: true,
                    unpin: false,
                    capacity: None,
                },
                c,
                cx,
            );
            items.push(row_el.into_any_element());
            if let Some(err) = node.error {
                items.push(
                    div()
                        .pl(px(28. + (node.depth as f32) * 14.))
                        .py(px(2.))
                        .text_size(px(11.))
                        .text_color(rgb(self.theme.palette().danger))
                        .truncate()
                        .child(err)
                        .into_any_element(),
                );
            }
            if node.overflow > 0 {
                items.push(
                    div()
                        .pl(px(28. + (node.depth as f32) * 14.))
                        .py(px(2.))
                        .text_size(px(11.))
                        .text_color(rgb(c.muted))
                        .child(format!("… {} more folders", node.overflow))
                        .into_any_element(),
                );
            }
        }
        let root_overflow = self.sidebar.root_overflow(root);
        if root_overflow > 0 {
            items.push(
                div()
                    .pl(px(34.))
                    .py(px(2.))
                    .text_size(px(11.))
                    .text_color(rgb(c.muted))
                    .child(format!("… {root_overflow} more folders"))
                    .into_any_element(),
            );
        }
        items
    }

    fn sidebar(&self, cx: &mut Context<Self>) -> Div {
        let c = sidebar_colors(self.theme);
        let mut nid = 0usize;
        let is_fav = self.favorites.iter().any(|p| p.path == self.tab().root);

        let mut list = div()
            .id("side-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(6.))
            .pb(px(10.))
            .flex()
            .flex_col()
            .gap(px(1.));

        // 1. QUICK ACCESS (Pinned Windows folders, each expandable as a tree)
        list = list.child(self.section_header(
            "sec-quick",
            "QUICK ACCESS",
            sidebar::Section::QuickAccess,
            &c,
            None,
            cx,
        ));
        if !self.sidebar.is_collapsed(sidebar::Section::QuickAccess) {
            for place in &self.pins {
                let tint = match place.glyph {
                    "\u{e80f}" => VIOLET,
                    "\u{e7f4}" => 0x77bdff,
                    "\u{e896}" => 0x51dab6,
                    "\u{e8a5}" => 0x8cafff,
                    "\u{eb9f}" => 0xef91c3,
                    "\u{e8d6}" => 0xc69cff,
                    "\u{e714}" => 0xff937c,
                    _ => 0x78d6ed,
                };
                list = list.child(self.sidebar_item_row(
                    &mut nid,
                    SidebarRow {
                        path: place.path.clone(),
                        title: place.title.clone(),
                        glyph: place.glyph,
                        tint,
                        depth: 0,
                        expandable: true,
                        unpin: false,
                        capacity: None,
                    },
                    &c,
                    cx,
                ));
                list = list.children(self.sidebar_branch(&mut nid, &place.path, &c, cx));
            }
        }

        // 2. FAVORITES (User-starred folders, expandable + quick unpin)
        if !self.favorites.is_empty() {
            list = list.child(self.section_header(
                "sec-fav",
                "FAVORITES",
                sidebar::Section::Favorites,
                &c,
                None,
                cx,
            ));
            if !self.sidebar.is_collapsed(sidebar::Section::Favorites) {
                for fav in &self.favorites {
                    list = list.child(self.sidebar_item_row(
                        &mut nid,
                        SidebarRow {
                            path: fav.path.clone(),
                            title: fav.title.clone(),
                            glyph: "\u{e734}",
                            tint: GOLD,
                            depth: 0,
                            expandable: true,
                            unpin: true,
                            capacity: None,
                        },
                        &c,
                        cx,
                    ));
                    list = list.children(self.sidebar_branch(&mut nid, &fav.path, &c, cx));
                }
            }
        }

        // 3. THIS PC (Drives + full expandable filesystem tree)
        list = list.child(self.section_header(
            "sec-drives",
            "THIS PC",
            sidebar::Section::Drives,
            &c,
            Some(("sec-thispc", "\u{e7f4}", Action::ThisPc)),
            cx,
        ));
        if !self.sidebar.is_collapsed(sidebar::Section::Drives) {
            for drive in &self.drives {
                let tint = match drive.glyph {
                    "\u{e88e}" => GOLD,
                    "\u{e969}" => VIOLET,
                    _ => 0x62c6e8,
                };
                let cap = drive.free.zip(drive.total);
                list = list.child(self.sidebar_item_row(
                    &mut nid,
                    SidebarRow {
                        path: drive.path.clone(),
                        title: drive.title.clone(),
                        glyph: drive.glyph,
                        tint,
                        depth: 0,
                        expandable: true,
                        unpin: false,
                        capacity: cap,
                    },
                    &c,
                    cx,
                ));
                list = list.children(self.sidebar_branch(&mut nid, &drive.path, &c, cx));
            }
        }

        // 4. RECENT (Recently visited folders not already in pins)
        let recent_paths: Vec<PathBuf> = self
            .sidebar
            .recent
            .iter()
            .filter(|p| !self.pins.iter().any(|pin| &pin.path == *p))
            .cloned()
            .collect();
        if !recent_paths.is_empty() {
            list = list.child(self.section_header(
                "sec-recent",
                "RECENT",
                sidebar::Section::Recent,
                &c,
                None,
                cx,
            ));
            if !self.sidebar.is_collapsed(sidebar::Section::Recent) {
                for path in recent_paths {
                    let title = label(&path);
                    list = list.child(self.sidebar_item_row(
                        &mut nid,
                        SidebarRow {
                            path,
                            title,
                            glyph: "\u{e81c}",
                            tint: c.muted,
                            depth: 0,
                            expandable: false,
                            unpin: false,
                            capacity: None,
                        },
                        &c,
                        cx,
                    ));
                }
            }
        }

        // Top compact sidebar header aligned with Tab bar (40px)
        let top_bar = row()
            .h(px(TAB_HEIGHT))
            .px(px(12.))
            .gap(px(2.))
            .flex_shrink_0()
            .child(
                div()
                    .flex_1()
                    .text_size(px(11.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(c.muted))
                    .child("EXPLORER"),
            )
            .child(
                sb_button("sb-locate", Action::RevealInTree, c.hover, cx)
                    .size(px(24.))
                    .child(icon("\u{e81d}", c.muted, 12.)),
            )
            .child(
                sb_button("sb-collapse", Action::CollapseTree, c.hover, cx)
                    .size(px(24.))
                    .child(icon("\u{f165}", c.muted, 12.)),
            )
            .child(
                sb_button("sb-star", Action::Favorite, c.hover, cx)
                    .size(px(24.))
                    .child(icon("\u{e734}", if is_fav { GOLD } else { c.muted }, 12.)),
            );

        // Compact footer with Recycle Bin and Hide sidebar
        let footer = row()
            .h(px(36.))
            .px(px(8.))
            .gap(px(4.))
            .flex_shrink_0()
            .child(
                sb_button("recycle-bin-btn", Action::RecycleBin, c.hover, cx)
                    .flex_1()
                    .h(px(26.))
                    .px(px(6.))
                    .justify_start()
                    .gap(px(7.))
                    .text_size(px(12.))
                    .text_color(rgb(c.muted))
                    .child(icon("\u{e74d}", c.muted, 12.5))
                    .child("Recycle Bin"),
            )
            .child(
                sb_button("sb-hide", Action::ToggleSidebar, c.hover, cx)
                    .size(px(26.))
                    .child(icon("\u{e89f}", c.muted, 12.)),
            );

        div()
            .size_full()
            .bg(rgb(c.bg))
            .flex()
            .flex_col()
            .child(top_bar)
            .child(list)
            .child(footer)
    }

    fn tabs(&self, compact: bool, cx: &mut Context<Self>) -> Div {
        let colors = self.theme.palette();
        let t = self.tab();
        row()
            .h(px(TAB_HEIGHT))
            .text_size(px(14.))
            .flex_shrink_0()
            .border_b_1()
            .border_color(rgb(colors.track))
            .px(px(12.))
            .gap(px(4.))
            .when(!self.sidebar.visible, |s| {
                s.child(self.tool("sb-show", "\u{e8a0}", Action::ToggleSidebar, true, cx))
            })
            .child(self.tool("back", "\u{e72b}", Action::Back, !t.back.is_empty(), cx))
            .child(self.tool(
                "forward",
                "\u{e72a}",
                Action::Forward,
                !t.forward.is_empty(),
                cx,
            ))
            .child(self.tool(
                "up",
                "\u{e74a}",
                Action::Parent,
                t.root.parent().is_some(),
                cx,
            ))
            .child(divider(colors))
            .child(
                row()
                    .id("tabs")
                    .min_w_0()
                    .overflow_x_scroll()
                    .gap(px(5.))
                    .children(self.tabs.iter().enumerate().map(|(i, t)| {
                        let active = i == self.active;
                        let item = row()
                            .w(px(if compact { 136. } else { 164. }))
                            .relative()
                            .h(px(32.))
                            .flex_shrink_0()
                            .px(px(4.))
                            .rounded_lg()
                            .border_1()
                            .border_color(gpui::transparent_black())
                            .when(active, |s| {
                                s.font_weight(FontWeight::SEMIBOLD)
                                    .bg(rgb(colors.selection))
                                    .border_color(gpui::rgba((colors.accent << 8) | 0x40))
                                    .when(self.theme == Theme::Black, |s| {
                                        s.child(tab_underline(self.tab_switch, self.motion))
                                    })
                            })
                            .when(!active, |s| s.hover(|h| h.bg(rgb(colors.surface))))
                            .when_some(
                                self.drop_pulse
                                    .as_ref()
                                    .filter(|(p, _)| self.motion && p == &t.root),
                                |s, (_, seq)| s.child(drop_pulse(*seq)),
                            )
                            .child(
                                destination(
                                    self.button(("tab", i), Action::Switch(i), cx),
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
                                .child(header_folder(if active {
                                    colors.accent
                                } else {
                                    colors.muted
                                }))
                                .child(div().truncate().child(label(&t.root))),
                            )
                            .child(
                                self.button(("close", i), Action::Close(i), cx)
                                    .size(px(22.))
                                    .flex_shrink_0()
                                    .rounded_md()
                                    .hover(|s| s.bg(rgb(colors.track)))
                                    .child(icon(
                                        "\u{e711}",
                                        if active { colors.ink } else { colors.muted },
                                        10.,
                                    )),
                            );
                        tab_enter(item, t.id, self.motion && self.opened_tab == Some(t.id))
                    })),
            )
            .child(divider(colors))
            .child(self.tool("add", "\u{e710}", Action::NewTab, true, cx))
            .child(div().flex_1())
            .child(divider(colors))
            .child(
                self.button("palette", Action::Prompt(Edit::Palette), cx)
                    .flex_shrink_0()
                    .h(px(32.))
                    .px_2()
                    .gap_3()
                    .when(compact, |s| s.child(icon("\u{e712}", colors.ink, 16.)))
                    .when(!compact, |s| {
                        s.child("Actions").child(
                            div()
                                .text_size(px(11.))
                                .font_weight(FontWeight::MEDIUM)
                                .bg(rgb(colors.surface))
                                .border_1()
                                .border_color(rgb(colors.track))
                                .rounded_md()
                                .px(px(7.))
                                .py(px(2.))
                                .child("Ctrl + K"),
                        )
                    }),
            )
    }

    fn toolbar(&self, compact: bool, cx: &mut Context<Self>) -> Div {
        let colors = self.theme.palette();
        let t = self.tab();
        let address = self.edit == Edit::Address;
        let search = self.edit == Edit::Search;

        let filtering = search || !t.query.is_empty();
        let mut path = row()
            .id("path")
            .h(px(34.))
            .min_w_0()
            .flex_1()
            .bg(rgb(colors.canvas))
            .border_1()
            .rounded_lg()
            .border_color(rgb(if address || search {
                colors.accent
            } else {
                colors.track
            }))
            .px(px(9.))
            .overflow_hidden();
        if address {
            path = path.child(enter(
                self.address
                    .render("Path", colors.ink, colors.muted, colors.selection),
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
                self.button("edit-path", Action::Address, cx)
                    .size(px(24.))
                    .child(header_folder(colors.accent)),
            );
            for (i, p) in crumbs.into_iter().enumerate() {
                path = path
                    .when(i > 0, |s| {
                        s.child(div().text_color(rgb(colors.muted)).mx(px(3.)).child("/"))
                    })
                    .child(destination(
                        self.button(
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
                        .font_family("Consolas")
                        .text_size(px(15.))
                        .when(p == t.root, |s| s.font_weight(FontWeight::BOLD))
                        .child(div().truncate().child(label(p))),
                        p.to_owned(),
                        cx,
                    ));
            }
            path = path.child(
                self.button("address", Action::Address, cx)
                    .flex_1()
                    .h_full(),
            );
        }

        if filtering {
            path = path.child(divider(colors));
        }
        let filter = self
            .button("search", Action::Search, cx)
            .h_full()
            .gap(px(8.))
            .flex_shrink_0()
            .child(enter(
                icon(
                    "\u{e721}",
                    if filtering { colors.accent } else { colors.ink },
                    16.,
                ),
                "search-focus",
                self.motion && search,
            ))
            .when(filtering, |s| {
                s.w(px(if compact { 138. } else { 190. }))
                    .justify_start()
                    .child(if search {
                        self.filter_input.render(
                            "Filter this folder",
                            colors.ink,
                            colors.muted,
                            colors.selection,
                        )
                    } else {
                        div().truncate().child(t.query.clone())
                    })
            })
            .when(!filtering, |s| s.w(px(26.)));
        row()
            .px(px(16.))
            .h(px(TOOLBAR_HEIGHT))
            .flex_shrink_0()
            .gap(px(4.))
            .child(path.child(filter).when(filtering, |s| {
                s.child(
                    self.button("clear", Action::Reset, cx)
                        .size(px(22.))
                        .flex_shrink_0()
                        .child(icon("\u{e711}", colors.muted, 11.)),
                )
            }))
            .child(divider(colors))
            .child(self.tool("preview-pane", "\u{e8a1}", Action::Preview, true, cx))
            .child(self.tool(
                "view-mode",
                "\u{e8fd}",
                Action::Layout(self.next_layout()),
                true,
                cx,
            ))
    }

    fn next_layout(&self) -> Layout {
        match self.tab().view.layout {
            Layout::Details => Layout::Grid,
            Layout::Grid => Layout::List,
            Layout::List => Layout::Details,
        }
    }

    fn cell(
        &self,
        pane: usize,
        i: usize,
        entry: &irafiles::Entry,
        details: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = self.theme.palette();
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
                _ => ("\u{e7c3}", colors.muted),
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
            .when(
                entry.kind == Kind::Directory
                    && entry.attributes != 0
                    && entry.attributes & 0x441400 == 0,
                |cell| {
                    let path = entry.path.clone();
                    cell.on_hover(cx.listener(move |this, inside: &bool, _, cx| {
                        if !inside {
                            if this.prefetch.as_ref().is_some_and(|(p, _)| p == &path) {
                                this.prefetch = None;
                                this.speculative = None;
                            }
                            return;
                        }
                        this.speculative = None;
                        let root = path.clone();
                        let task = cx.spawn(async move |weak, cx| {
                            cx.background_executor()
                                .timer(std::time::Duration::from_millis(150))
                                .await;
                            let _ = weak.update(cx, |this, _| {
                                if !this.tab().busy() && this.engine.cached(&root).is_none() {
                                    this.speculative = this.engine.prefetch(root).ok();
                                }
                            });
                        });
                        this.prefetch = Some((path.clone(), task));
                    }))
                },
            )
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
                s.when(colors.theme != Theme::Black, |s| {
                    s.rounded_sm().bg(rgb(colors.selection))
                })
                .child(selection_mark(colors, self.select_motion.seq, animate))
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
                cx.listener(move |this, e: &MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    this.switch(pane, cx);
                    if !this.tab().marked.contains(&i) {
                        this.tabs[pane].select(i, false, false);
                    }
                    this.context_menu(MenuTarget::Selection, e.modifiers.shift, w, cx);
                }),
            )
            .on_drag(
                FilesDrag {
                    paths: Default::default(),
                    path: entry.path.clone(),
                },
                {
                    let entity = cx.entity();
                    move |drag: &FilesDrag, _, window, cx| {
                        let paths = entity.update(cx, |this, cx| {
                            this.switch(pane, cx);
                            let tab = &mut this.tabs[pane];
                            if !tab.marked.contains(&i) {
                                tab.select(i, false, false);
                            }
                            cx.notify();
                            if tab.marked.contains(&i) {
                                tab.paths()
                            } else {
                                vec![drag.path.clone()]
                            }
                        });
                        let badge = if paths.len() > 1 {
                            format!("{} items", paths.len())
                        } else {
                            label(&drag.path)
                        };
                        // A fast first move can cross the edge before GPUI installs the drag.
                        if outside_client(window.mouse_position(), window.viewport_size()) {
                            let entity = entity.clone();
                            window.defer(cx, move |w, cx| {
                                entity.update(cx, |this, cx| this.export_drag(paths, w, cx));
                            });
                        } else {
                            drag.paths.set(Some(paths));
                        }
                        cx.new(|_| Badge(badge))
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
            cell = cell.child(icon(glyph, colors.icon(tint), size).when(cut, |s| s.opacity(0.36)));
        }
        let inline_rename = pane == self.active && self.edit == Edit::InlineRename(i);
        cell = cell.child(if inline_rename {
            div()
                .when(!grid, |s| s.flex_1())
                .min_w_0()
                .px_1()
                .bg(rgb(colors.surface))
                .child(
                    self.input
                        .render("New name", colors.ink, colors.muted, colors.selection),
                )
        } else {
            div()
                .when(!grid, |s| s.flex_1())
                .when(selected, |s| s.font_weight(FontWeight::SEMIBOLD))
                .when(cut, |s| s.opacity(0.45))
                .truncate()
                .child(name)
        });
        if details {
            if t.view.show_modified {
                cell = cell.child(
                    div()
                        .w(px(t.view.widths[2] as f32))
                        .text_size(px(12.))
                        .truncate()
                        .text_color(rgb(colors.muted))
                        .child(browser::format_time(entry.modified)),
                );
            }
            if t.view.show_created {
                cell = cell.child(
                    div()
                        .w(px(t.view.widths[3] as f32))
                        .text_size(px(12.))
                        .truncate()
                        .text_color(rgb(colors.muted))
                        .child(browser::format_time(entry.created)),
                );
            }
            for col in order(t.view.reversed) {
                cell = cell.child(
                    div()
                        .w(px(t.view.widths[col] as f32))
                        .text_size(px(13.))
                        .when(col == 1, |s| s.text_right())
                        .truncate()
                        .text_color(rgb(colors.muted))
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
        let colors = self.theme.palette();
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
            .text_color(rgb(colors.muted));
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
                        colors.muted,
                        10.,
                    ))
                })
                .child(name)
        };

        if self.side.is_some() {
            header = header.child(
                self.button(("pane", pane), Action::Switch(pane), cx)
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .justify_start()
                    .when(pane == self.active, |s| {
                        s.font_weight(FontWeight::SEMIBOLD)
                            .child(underline(colors.accent))
                    })
                    .child(icon(FOLDER, GOLD, 14.))
                    .child(div().truncate().child(label(&t.root))),
            );
        } else {
            header = header.child(
                self.button("order-name", Action::Order(Sort::Name), cx)
                    .flex_1()
                    .justify_start()
                    .child(sort_label("Name", Sort::Name)),
            );
            if details {
                let col_resizer = |col_idx: usize, width: u16, cx: &mut Context<Self>| {
                    div()
                        .id(("resize-col", col_idx))
                        .w(px(4.))
                        .h(px(18.))
                        .cursor_col_resize()
                        .hover(|s| s.bg(rgb(colors.track)))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                this.resizing_col =
                                    Some((pane, col_idx, f32::from(e.position.x), width));
                            }),
                        )
                };
                if t.view.show_modified {
                    header = header
                        .child(
                            self.button("col-modified", Action::Order(Sort::Modified), cx)
                                .w(px(t.view.widths[2] as f32 - 4.))
                                .justify_start()
                                .child(sort_label("Date modified", Sort::Modified)),
                        )
                        .child(col_resizer(2, t.view.widths[2], cx));
                }
                if t.view.show_created {
                    header = header
                        .child(
                            self.button("col-created", Action::Order(Sort::Created), cx)
                                .w(px(t.view.widths[3] as f32 - 4.))
                                .justify_start()
                                .child(sort_label("Date created", Sort::Created)),
                        )
                        .child(col_resizer(3, t.view.widths[3], cx));
                }
                for i in order(t.view.reversed) {
                    header = header
                        .child(
                            self.button(
                                ("column", i),
                                Action::Order([Sort::Extension, Sort::Size][i]),
                                cx,
                            )
                            .w(px(t.view.widths[i] as f32 - 4.))
                            .when(i == 0, |s| s.justify_start())
                            .when(i == 1, |s| s.justify_end())
                            .child(sort_label(
                                ["Type", "Size"][i],
                                [Sort::Extension, Sort::Size][i],
                            )),
                        )
                        .child(col_resizer(i, t.view.widths[i], cx));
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
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, e: &MouseDownEvent, w, cx| {
                        this.switch(pane, cx);
                        this.context_menu(MenuTarget::Background, e.modifiers.shift, w, cx);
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
                    .text_color(rgb(colors.muted))
                    .child(icon(
                        if t.error.is_some() {
                            "\u{e7ba}"
                        } else {
                            FOLDER
                        },
                        colors.accent,
                        33.,
                    ))
                    .child(empty)
                    .when(t.error.is_some(), |s| {
                        s.child(
                            self.button("retry", Action::Refresh, cx)
                                .px(px(15.))
                                .py(px(6.))
                                .text_color(rgb(colors.accent))
                                .child("Try again"),
                        )
                    }),
            );
        } else if let Some(grouped) = t.display_rows() {
            let total = grouped.len();
            content = content.child(
                uniform_list(
                    ("rows-grouped", pane),
                    total,
                    cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                        let t = &this.tabs[pane];
                        range
                            .map(|idx| match &grouped[idx] {
                                browser::DisplayRow::Header(title, n) => row()
                                    .w_full()
                                    .h(px(30.))
                                    .px(px(12.))
                                    .gap_2()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(colors.muted))
                                    .child(format!("{title} ({n})"))
                                    .child(div().flex_1().h(px(1.)).bg(rgb(colors.track))),
                                browser::DisplayRow::Entry(i) => {
                                    if let Some(entry) = t.entry(*i) {
                                        row()
                                            .w_full()
                                            .child(this.cell(pane, *i, &entry, details, cx))
                                    } else {
                                        row().w_full()
                                    }
                                }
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
                                    let cell = this.cell(pane, i, &entry, details, cx);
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
        let selected_bytes: u64 = t
            .marked
            .iter()
            .filter_map(|&i| t.record(i).and_then(|e| e.bytes()))
            .sum();
        let selected_files = t
            .marked
            .iter()
            .filter_map(|&i| t.record(i))
            .filter(|e| e.kind() == Kind::File)
            .count();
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
                    if selected_files > 0 {
                        format!(
                            "{} selected · {}",
                            t.marked.len(),
                            bytes(Some(selected_bytes))
                        )
                    } else {
                        format!("{} selected", t.marked.len())
                    }
                } else if let Some(item) = t.selected.and_then(|i| t.entry(i)) {
                    if item.bytes.is_some() {
                        format!("{} · {}", label(&item.path), bytes(item.bytes))
                    } else {
                        label(&item.path)
                    }
                } else if !t.query.is_empty() {
                    "Filtered".into()
                } else {
                    String::new()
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
                            file_type(&entry),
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
                    .when(self.theme == Theme::Light, |s| s.bg(rgb(colors.surface)))
                    .h(px(35.))
                    .flex_shrink_0()
                    .gap(px(9.))
                    .text_size(px(12.))
                    .text_color(rgb(colors.muted))
                    .when(self.copied, |s| {
                        s.child(div().w(px(16.)).child(enter(
                            icon("\u{e73e}", colors.success, 13.),
                            "copied",
                            self.motion,
                        )))
                    })
                    .when(!self.copied && !status.is_empty(), |s| {
                        s.child(
                            div()
                                .size(px(7.))
                                .rounded_full()
                                .bg(rgb(if t.error.is_some() {
                                    colors.danger
                                } else if t.busy() {
                                    GOLD
                                } else if self.theme == Theme::Dark {
                                    LAVENDER
                                } else {
                                    colors.success
                                })),
                        )
                    })
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .child(status)
                            .when(self.copied, |s| s.text_color(rgb(colors.success))),
                    )
                    .child(format!(
                        "{count} {}",
                        if count == 1 { "item" } else { "items" }
                    ))
                    .child(
                        row()
                            .gap(px(2.))
                            .ml(px(6.))
                            .child(
                                self.button(
                                    ("view-details", pane),
                                    Action::Layout(Layout::Details),
                                    cx,
                                )
                                .size(px(22.))
                                .when(t.view.layout == Layout::Details, |s| {
                                    s.child(underline(colors.accent))
                                })
                                .child(icon(
                                    "\u{e8fd}",
                                    if t.view.layout == Layout::Details {
                                        colors.accent
                                    } else {
                                        colors.muted
                                    },
                                    12.,
                                )),
                            )
                            .child(
                                self.button(("view-grid", pane), Action::Layout(Layout::Grid), cx)
                                    .size(px(22.))
                                    .when(t.view.layout == Layout::Grid, |s| {
                                        s.child(underline(colors.accent))
                                    })
                                    .child(icon(
                                        "\u{f0e2}",
                                        if t.view.layout == Layout::Grid {
                                            colors.accent
                                        } else {
                                            colors.muted
                                        },
                                        12.,
                                    )),
                            ),
                    ),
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
                    let width = f32::from(window.viewport_size().width)
                        - if explorer.sidebar.visible {
                            explorer.sidebar.width
                        } else {
                            0.
                        };
                    let compact = width < 696.;
                    div()
                        .size_full()
                        .flex()
                        .flex_col()
                        .child(explorer.tabs(compact, cx))
                        .child(explorer.toolbar(compact, cx))
                }
            })
            .unwrap_or_else(|_| div())
    }
}

impl Render for Explorer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = self.theme.palette();
        let sb_width = if self.sidebar.visible {
            self.sidebar.width
        } else {
            0.
        };
        let viewport_w = f32::from(window.viewport_size().width) - sb_width;
        let pane_w = if self.side.is_some() {
            viewport_w * 0.5
        } else if self.preview.visible {
            viewport_w * 0.58
        } else {
            viewport_w
        };
        self.tabs[self.active].update_grid_columns(pane_w);
        if let Some(i) = self.side {
            self.tabs[i].update_grid_columns(pane_w);
        }
        let searching =
            self.edit == Edit::Indexed && self.search.poll(self.input.as_str(), &self.engine);
        let completing = self.poll_completion(cx);
        let dragging = self.drag_frame(window, cx);
        let (tree_loading, tree_done) = self.sidebar.poll(self.tab().view.hidden);
        if tree_done {
            self.notify_rail(cx);
        }
        for tab in &mut self.tabs {
            tab.listen(&self.engine, &self.wake);
            tab.wait_for_listing(&self.listing_ready);
            if !cx.has_active_drag() && self.marquee.is_none() {
                tab.apply_changes(&self.engine, &mut self.thumbnails);
            }
        }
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
            || tree_loading
            || self.tab().needs_frame()
            || self.side.is_some_and(|i| self.tabs[i].needs_frame())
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
            .on_drag_move(cx.listener(|this, e: &DragMoveEvent<FilesDrag>, w, cx| {
                if e.event.dragging()
                    && outside_client(e.event.position, w.viewport_size())
                    && let Some(paths) = e.drag(cx).paths.take()
                {
                    this.export_drag(paths, w, cx);
                    cx.stop_propagation();
                }
            }))
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                if let Some((start_x, start_w)) = this.resizing_sidebar {
                    if !e.dragging() {
                        this.resizing_sidebar = None;
                        return;
                    }
                    let delta = f32::from(e.position.x) - start_x;
                    this.sidebar.width =
                        (start_w + delta).clamp(sidebar::MIN_WIDTH, sidebar::MAX_WIDTH);
                    this.notify_rail(cx);
                    cx.notify();
                    return;
                }
                if let Some((pane, col, start_x, start_w)) = this.resizing_col {
                    if !e.dragging() {
                        this.resizing_col = None;
                        return;
                    }
                    let delta = f32::from(e.position.x) - start_x;
                    if let Some(w) = this.tabs[pane].view.widths.get_mut(col) {
                        *w = (start_w as f32 + delta).clamp(64., 280.) as u16;
                        cx.notify();
                    }
                    return;
                }
                this.rectangle(e, cx);
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.resizing_sidebar = None;
                    this.resizing_col = None;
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
                        .border_color(rgb(colors.accent)),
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
            .bg(rgb(colors.canvas))
            .font_family("Segoe UI")
            .text_size(px(14.))
            .text_color(rgb(colors.ink))
            .when(self.sidebar.visible, |s| {
                let width = self.sidebar.width;
                s.child(
                    div()
                        .relative()
                        .w(px(width))
                        .h_full()
                        .flex_shrink_0()
                        .child(
                            AnyView::from(self.rail.clone()).cached(
                                StyleRefinement::default()
                                    .w(px(width))
                                    .h_full()
                                    .flex_shrink_0(),
                            ),
                        )
                        .child(
                            div()
                                .id("resize-sidebar")
                                .absolute()
                                .top_0()
                                .bottom_0()
                                .right(px(-2.))
                                .w(px(5.))
                                .cursor_col_resize()
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                                        cx.stop_propagation();
                                        this.resizing_sidebar =
                                            Some((f32::from(e.position.x), this.sidebar.width));
                                    }),
                                ),
                        ),
                )
            })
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
                    .when(self.show_command_bar, |s| s.child(self.command_bar(cx)))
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
                                    .bg(rgb(colors.accent)),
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
                                        .bg(rgb(colors.surface))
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
                                                    colors.accent
                                                })),
                                        )
                                        .child(div().flex_1().truncate().child(job.label()))
                                        .child(
                                            self.button(
                                                ("pause", i),
                                                Action::Control(i, false),
                                                cx,
                                            )
                                            .text_color(rgb(colors.accent))
                                            .child(
                                                if job.progress.paused() {
                                                    "Resume"
                                                } else {
                                                    "Pause"
                                                },
                                            ),
                                        )
                                        .child(
                                            self.button(("stop", i), Action::Control(i, true), cx)
                                                .child("Cancel"),
                                        )
                                })),
                        )
                    }),
            )
    }
}

impl Explorer {
    fn command_bar(&self, cx: &mut Context<Self>) -> Div {
        let has_sel = !self.tab().marked.is_empty();
        let Palette {
            surface,
            ink,
            muted,
            ..
        } = self.theme.palette();
        let cmd_btn = |id: &'static str,
                       glyph: &'static str,
                       title: &'static str,
                       action: Action,
                       active: bool,
                       cx: &mut Context<Self>| {
            self.button(id, action, cx)
                .h(px(28.))
                .px(px(8.))
                .gap(px(5.))
                .text_size(px(12.))
                .text_color(rgb(if active { ink } else { muted }))
                .child(icon(glyph, if active { ink } else { muted }, 12.))
                .child(title)
        };
        row()
            .h(px(36.))
            .px(px(16.))
            .gap(px(4.))
            .flex_shrink_0()
            .bg(rgb(surface))
            .child(cmd_btn(
                "cb-new",
                "\u{e8f4}",
                "New folder",
                Action::Prompt(Edit::Create(true)),
                true,
                cx,
            ))
            .child(cmd_btn(
                "cb-cut",
                "\u{e8c6}",
                "Cut",
                Action::Shell(Command::Cut),
                has_sel,
                cx,
            ))
            .child(cmd_btn(
                "cb-copy",
                "\u{e8c8}",
                "Copy",
                Action::Shell(Command::Copy),
                has_sel,
                cx,
            ))
            .child(cmd_btn(
                "cb-paste",
                "\u{e77f}",
                "Paste",
                Action::Shell(Command::Paste),
                true,
                cx,
            ))
            .child(cmd_btn(
                "cb-rename",
                "\u{e8ac}",
                "Rename",
                Action::Prompt(Edit::Rename),
                has_sel,
                cx,
            ))
            .child(cmd_btn(
                "cb-del",
                "\u{e74d}",
                "Delete",
                Action::Prompt(Edit::Confirm(Command::Trash)),
                has_sel,
                cx,
            ))
            .child(div().flex_1())
            .child(cmd_btn(
                "cb-sort",
                "\u{e8cb}",
                "Sort",
                Action::Order(self.tab().view.sort),
                true,
                cx,
            ))
            .child(cmd_btn(
                "cb-view",
                "\u{e8fd}",
                "View",
                Action::Layout(self.next_layout()),
                true,
                cx,
            ))
    }

    fn preview_pane(&self, cx: &mut Context<Self>) -> Div {
        let colors = self.theme.palette();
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
                self.button("dismiss-preview", Action::Preview, cx)
                    .size(px(28.))
                    .child(icon("\u{e711}", colors.muted, 12.)),
            );
        let entry_meta = self
            .tab()
            .selected
            .and_then(|i| self.tab().entry(i))
            .filter(|e| Some(e.path.as_path()) == path)
            .map(|e| {
                let mut flags = Vec::new();
                if e.attributes & 1 != 0 {
                    flags.push("R");
                }
                if e.attributes & 2 != 0 {
                    flags.push("H");
                }
                if e.attributes & 4 != 0 {
                    flags.push("S");
                }
                if e.attributes & 32 != 0 {
                    flags.push("A");
                }
                let attr = if flags.is_empty() {
                    String::new()
                } else {
                    format!(" · {}", flags.join(""))
                };
                format!(
                    "{} · {} · Modified {}{}",
                    file_type(&e),
                    bytes(e.bytes),
                    browser::format_time(e.modified),
                    attr
                )
            });
        let panel = div()
            .flex()
            .flex_col()
            .w(relative(0.42))
            .flex_shrink_0()
            .min_h_0()
            .px_4()
            .pb_3()
            .gap_2()
            .bg(rgb(colors.surface))
            .overflow_hidden()
            .child(header)
            .when_some(entry_meta, |s, meta| {
                s.child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(colors.muted))
                        .truncate()
                        .child(meta),
                )
            });
        if path.is_none() {
            return panel.child(
                div()
                    .text_color(rgb(colors.muted))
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
                            // Syntax highlighting uses a fixed dark color scheme.
                            .bg(rgb(SURFACE))
                            .text_color(rgb(INK))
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
                                .text_color(rgb(colors.muted))
                                .child("Showing first 64 KiB"),
                        )
                    })
            }
            Some(Preview::Text(text)) => {
                panel.child(div().text_color(rgb(colors.muted)).child(text.clone()))
            }
            _ => panel.child(div().text_color(rgb(colors.muted)).child("Loading?")),
        }
    }

    fn body(&self, cx: &mut Context<Self>) -> Div {
        let colors = self.theme.palette();
        let panel = div().flex().flex_col().flex_1().min_h_0().min_w_0();
        if self.edit == Edit::ThisPc {
            return panel.child(
                div()
                    .id("this-pc-view")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_6()
                    .gap_5()
                    .child(
                        row()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(18.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("This PC"),
                            )
                            .child(
                                row()
                                    .gap_2()
                                    .child(
                                        self.button("thispc-recycle", Action::RecycleBin, cx)
                                            .px_3()
                                            .h(px(30.))
                                            .bg(rgb(colors.surface))
                                            .child("Recycle Bin"),
                                    )
                                    .child(
                                        self.button("thispc-close", Action::Cancel, cx)
                                            .px_3()
                                            .h(px(30.))
                                            .text_color(rgb(colors.muted))
                                            .child("Close   Esc"),
                                    ),
                            ),
                    )
                    .child(div().flex().flex_wrap().gap_3().children(
                        self.drives.iter().enumerate().map(|(i, drive)| {
                            let (free, total) = (drive.free.unwrap_or(0), drive.total.unwrap_or(0));
                            let used_ratio = if total > 0 {
                                ((total.saturating_sub(free)) as f32 / total as f32).clamp(0., 1.)
                            } else {
                                0.
                            };
                            let bar_color = if used_ratio > 0.9 {
                                colors.danger
                            } else {
                                colors.drive
                            };
                            self.button(("thispc-drive", i), Action::Visit(drive.path.clone()), cx)
                                .w(px(250.))
                                .h(px(74.))
                                .p_3()
                                .bg(rgb(colors.surface))
                                .justify_start()
                                .gap_3()
                                .child(icon(drive.glyph, colors.drive, 26.))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .flex_1()
                                        .min_w_0()
                                        .gap(px(5.))
                                        .child(
                                            div()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .truncate()
                                                .child(drive.title.clone()),
                                        )
                                        .child(
                                            div().w_full().h(px(5.)).bg(rgb(colors.track)).child(
                                                div()
                                                    .h_full()
                                                    .w(relative(used_ratio))
                                                    .bg(rgb(bar_color)),
                                            ),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.))
                                                .text_color(rgb(colors.muted))
                                                .child(if total > 0 {
                                                    format!(
                                                        "{} free of {}",
                                                        bytes(Some(free)),
                                                        bytes(Some(total))
                                                    )
                                                } else {
                                                    "Ready".into()
                                                }),
                                        ),
                                )
                        }),
                    )),
            );
        }
        if let Some(report) = &self.report {
            return panel
                .p_4()
                .gap_3()
                .child(
                    self.button("dismiss-report", Action::Cancel, cx)
                        .child("Close report    Esc"),
                )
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
                "Try ext:rs kind:file size:>1mb modified:today or *.png",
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
        let tint = if danger { colors.danger } else { colors.accent };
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
            .bg(rgb(colors.surface))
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
                                    .text_color(rgb(if danger { tint } else { colors.muted }))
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
                        .bg(rgb(colors.canvas))
                        .child(underline(colors.accent))
                        .child(
                            self.input
                                .render(hint, colors.ink, colors.muted, colors.selection),
                        ),
                )
            });
        let actions = row()
            .gap_3()
            .justify_end()
            .flex_shrink_0()
            .child(
                self.button("cancel", Action::Cancel, cx)
                    .px_3()
                    .h(px(32.))
                    .text_color(rgb(colors.muted))
                    .child("Cancel   Esc"),
            )
            .child(
                self.button("submit", Action::Submit, cx)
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
                            r.child(
                                self.button("prev-page", Action::Page(false), cx)
                                    .child("Previous"),
                            )
                        })
                        .when(self.search.more, |r| {
                            r.child(
                                self.button("next-page", Action::Page(true), cx)
                                    .child("Next"),
                            )
                        }),
                )
                .child(
                    list.flex_1()
                        .children(self.search.hits.iter().enumerate().map(|(i, path)| {
                            self.button(("hit", i), Action::Reveal(path.clone()), cx)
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
                        self.button(("choice", i), action, cx)
                            .w_full()
                            .h(px(34.))
                            .px_3()
                            .justify_between()
                            .when(i == 0, |s| {
                                s.font_weight(FontWeight::SEMIBOLD)
                                    .child(side_mark(colors.accent))
                            })
                            .child(name)
                            .when(!shortcut.is_empty(), |s| {
                                s.child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(rgb(colors.accent))
                                        .child(shortcut),
                                )
                            })
                    })),
            )
        } else {
            let rename = (self.edit == Edit::Rename)
                .then(|| super::files::naming(self.input.as_str(), self.targets.len() == 1));
            dialog.when(!self.targets.is_empty(), |s| {
                s.child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(colors.muted))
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
    use super::{Theme, activity_position};

    #[test]
    fn drag_exits_at_exclusive_client_edges() {
        use gpui::{point, px, size};
        let outside = |x, y| super::outside_client(point(px(x), px(y)), size(px(800.), px(600.)));
        assert!(!outside(0., 0.));
        assert!(!outside(799.5, 599.5));
        assert!(outside(-0.5, 20.));
        assert!(outside(20., -0.5));
        assert!(outside(800., 20.));
        assert!(outside(20., 600.));
    }

    #[test]
    fn graphite_is_default_and_all_themes_keep_text_readable() {
        fn luminance(rgb: u32) -> f64 {
            let channel = |shift: u32| {
                let v = ((rgb >> shift) & 255) as f64 / 255.;
                if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
        }
        assert!(Theme::default() == Theme::Dark);
        for theme in [Theme::Light, Theme::Black, Theme::Dark] {
            let colors = theme.palette();
            for bg in [colors.canvas, colors.surface, colors.selection] {
                for fg in [colors.ink, colors.accent] {
                    let a = luminance(fg) + 0.05;
                    let b = luminance(bg) + 0.05;
                    assert!(a.max(b) / a.min(b) >= 4.5, "{}", theme.name());
                }
            }
        }
    }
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
