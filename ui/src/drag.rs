use super::*;
use std::time::Instant;

const OPEN_DELAY: Duration = Duration::from_millis(750);

pub struct Hover {
    pub pane: usize,
    pub path: PathBuf,
    pub bounds: Bounds<Pixels>,
    pub since: Instant,
}

impl Hover {
    pub fn progress(&self) -> f32 {
        (self.since.elapsed().as_secs_f32() / OPEN_DELAY.as_secs_f32()).min(1.)
    }
}

impl Explorer {
    pub fn hover_folder(
        &mut self,
        pane: usize,
        path: &std::path::Path,
        bounds: Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if self
            .hover
            .as_ref()
            .is_none_or(|h| h.path != path || h.pane != pane)
        {
            self.hover = Some(Hover {
                pane,
                path: path.into(),
                bounds,
                since: Instant::now(),
            });
            cx.notify();
        }
    }

    /// Only hover deadlines and actual edge scrolling need another stationary frame.
    pub fn drag_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !cx.has_active_drag() && !self.incoming.active.get() {
            self.hover = None;
            return false;
        }
        let pos = window.mouse_position();
        if let Some(h) = &self.hover {
            if !h.bounds.contains(&pos) {
                self.hover = None;
            } else if h.since.elapsed() >= OPEN_DELAY {
                let h = self.hover.take().unwrap();
                self.switch(h.pane, cx);
                self.action(Action::Visit(h.path), window, cx);
            }
        }
        let mut scrolling = false;
        for pane in [Some(self.active), self.side].into_iter().flatten() {
            let state = self.tabs[pane].scroll.0.borrow();
            let scroll = &state.base_handle;
            let bounds = scroll.bounds();
            if bounds.contains(&pos) {
                let dy = if pos.y < bounds.top() + px(32.) {
                    10.
                } else if pos.y > bounds.bottom() - px(32.) {
                    -10.
                } else {
                    0.
                };
                if dy != 0. {
                    let offset = scroll.offset();
                    let next = (offset.y + px(dy)).clamp(-scroll.max_offset().height, px(0.));
                    if next != offset.y {
                        scroll.set_offset(point(offset.x, next));
                        scrolling = true;
                    }
                }
            }
        }
        scrolling || self.hover.is_some()
    }

    pub fn start_rectangle(&mut self, pane: usize, pos: Point<Pixels>, cx: &mut Context<Self>) {
        let state = self.tabs[pane].scroll.0.borrow();
        let bounds = state.base_handle.bounds();
        let content_bottom = state
            .last_item_size
            .map(|size| {
                let rows = self.tabs[pane]
                    .len()
                    .div_ceil(self.tabs[pane].columns().max(1));
                bounds.top() + size.item.height * (rows as f32) + state.base_handle.offset().y
            })
            .unwrap_or(bounds.bottom());
        drop(state);
        // Begin in either empty gutter or empty space below the last item.
        if pos.y >= bounds.top()
            && pos.y < bounds.bottom()
            && (pos.x < bounds.left() || pos.x > bounds.right() || pos.y > content_bottom)
        {
            self.switch(pane, cx);
            self.marquee = Some((pane, pos, pos));
            self.tabs[pane].clear_selection();
            cx.notify();
        }
    }

    pub fn rectangle(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some((pane, start, _)) = self.marquee else {
            return;
        };
        if !event.dragging() {
            self.marquee = None;
            cx.notify();
            return;
        }
        let end = event.position;
        self.marquee = Some((pane, start, end));
        let tab = &mut self.tabs[pane];
        let (bounds, offset, height) = {
            let state = tab.scroll.0.borrow();
            let Some(size) = state.last_item_size else {
                return;
            };
            (
                state.base_handle.bounds(),
                state.base_handle.offset().y,
                size.item.height,
            )
        };
        let rect = Bounds::from_corners(
            point(start.x.min(end.x), start.y.min(end.y)),
            point(start.x.max(end.x), start.y.max(end.y)),
        );
        let cols = tab.columns();
        let width = bounds.size.width / cols as f32;
        let first = ((rect.top() - bounds.top() - offset) / height) as usize;
        let last = ((rect.bottom() - bounds.top() - offset) / height) as usize;
        tab.clear_selection();
        for i in first * cols..((last + 1) * cols).min(tab.len()) {
            let x = bounds.left() + width * ((i % cols) as f32);
            if x + width >= rect.left() && x <= rect.right() {
                tab.select(i, true, false);
            }
        }
        cx.notify();
    }
}
