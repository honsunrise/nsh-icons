use super::components::{CATALOG_COLUMN_TARGET, CATALOG_GAP, CATALOG_ROW_HEIGHT};
use super::dock::Dock;
use super::gallery_width;
use crate::state::{docked_inspector_width, wide};
use nsh_core::{
    element::{AnimatedNode, layout_rtl},
    prelude::*,
};
use std::cell::Cell;

const STRIDE: f32 = CATALOG_ROW_HEIGHT + CATALOG_GAP;
const BOTTOM: f32 = 32.0;

pub(super) fn padding(width: f32) -> f32 {
    ((width - 1440.0) * 0.5).max(if wide() { 32.0 } else { 16.0 })
}

pub(super) fn inner(width: f32) -> f32 {
    (width - 2.0 * padding(width)).max(0.0)
}

pub(super) fn columns(inner: f32) -> usize {
    (((inner + CATALOG_GAP) / (CATALOG_COLUMN_TARGET + CATALOG_GAP)).round() as usize).max(2)
}

#[derive(Clone, Copy, PartialEq)]
struct Layout {
    wide: usize,
    narrow: usize,
    moving: bool,
    columns: usize,
}

impl Layout {
    fn at(open_layout: bool, moving: bool) -> Self {
        let max = docked_inspector_width();
        let full = gallery_width();
        let wide = columns(inner(full));
        let narrow = columns(inner(full - max));
        // Keep the larger virtual window mounted until every tile has reached its new row.
        Self {
            wide,
            narrow,
            moving,
            columns: if !moving && open_layout { narrow } else { wide },
        }
    }
}

struct Anchor {
    columns: usize,
    index: usize,
}

impl Anchor {
    fn shift(&mut self, layout: Layout, y: f32, height: f32, count: usize) -> (f32, f32) {
        let row = (y / STRIDE).floor() as usize;
        // nsh keeps its last anchor as long as it still belongs to the top row.
        let index = if self.index < count && self.index / self.columns == row {
            self.index
        } else {
            row * self.columns
        };
        if self.columns != layout.columns {
            self.index = index;
            self.columns = layout.columns;
        }
        let offset = |n: usize| {
            let end = count.div_ceil(n) as f32 * STRIDE - CATALOG_GAP + BOTTOM - height;
            (y + ((index / n) as f32 - row as f32) * STRIDE).clamp(0.0, end.max(0.0))
        };
        let wide_scroll = offset(layout.wide);
        let narrow_scroll = offset(layout.narrow);
        (narrow_scroll - wide_scroll, wide_scroll)
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Frame {
    layout: Layout,
    row_shift: f32,
    vis_min_y: f32,
    vis_max_y: f32,
    offset: f32,
    start_pitch: f32,
    target_pitch: f32,
}

#[derive(Clone, Copy)]
pub(super) struct Placement {
    pub position: Position,
    pub x: AnimatedNode,
    pub y: AnimatedNode,
}

impl Frame {
    fn delta(self, index: usize) -> (f32, f32) {
        let Layout { wide, narrow, .. } = self.layout;
        let start_y = (index / wide) as f32 * STRIDE;
        let end_y = (index / narrow) as f32 * STRIDE - self.row_shift;
        if (start_y + CATALOG_ROW_HEIGHT < self.vis_min_y || start_y > self.vis_max_y)
            && (end_y + CATALOG_ROW_HEIGHT < self.vis_min_y || end_y > self.vis_max_y)
        {
            return (0.0, 0.0);
        }
        let from = (index % wide) as f32;
        let to = (index % narrow) as f32;
        let dy = end_y - start_y;
        let extra = self.target_pitch - self.start_pitch;
        let dx = self.offset + to * self.target_pitch - from * self.start_pitch + 0.5 * extra;
        (dx, dy)
    }
}

pub(super) fn flow<R: IntoElement>(
    count: impl Fn() -> usize + Copy + 'static,
    dock: Dock,
    scroll_y: Signal<f32>,
    on_columns_expand: impl Fn() + 'static,
    render: impl Fn(Placement) -> R + 'static,
) -> nsh_core::element::List {
    let layout = computed(move || Layout::at(dock.open_layout.get(), dock.moving.get()));
    let height = stored(0.0_f32);
    let anchor = stored(Anchor {
        columns: layout.get_untracked().columns,
        index: 0,
    });
    let anchor_state = computed(move || {
        let next = layout.get();
        anchor.with(|a| {
            // Follow scroll input before regrouping, not the list's own offset correction on close.
            let y = if next.moving && a.columns == next.wide {
                scroll_y.get()
            } else {
                scroll_y.get_untracked()
            };
            a.shift(next, y, height.with(|v| *v), count())
        })
    });
    let frame = computed(move || {
        let layout = layout.get();
        let (row_shift, wide_scroll) = anchor_state.get();
        if !layout.moving {
            return None;
        }
        let full = gallery_width();
        let max = docked_inspector_width();
        let view_h = height.with(|v| *v).max(760.0);
        Some(Frame {
            layout,
            row_shift,
            vis_min_y: wide_scroll - STRIDE,
            vis_max_y: wide_scroll + view_h + STRIDE,
            offset: padding(full - max) - padding(full) + if layout_rtl() { max } else { 0.0 },
            start_pitch: (inner(full) + CATALOG_GAP) / layout.wide as f32,
            target_pitch: (inner(full - max) + CATALOG_GAP) / layout.narrow as f32,
        })
    });
    // Keep virtual slots stationary while cells travel between the two layouts.
    let list_width = computed(move || {
        if !layout.get().moving && dock.open_layout.get() {
            gallery_width() - docked_inspector_width()
        } else {
            gallery_width()
        }
    });
    let last = Cell::new(layout.get_untracked().columns);
    effect(move || {
        let next = layout.get().columns;
        if next > last.replace(next) {
            on_columns_expand();
        }
    });
    let progress = dock.progress;
    list(count, move |position| {
        let x = animated_value(0.0);
        let y = animated_value(0.0);
        let prev = Cell::new((0.0_f32, 0.0_f32));
        effect(move || {
            let next = frame
                .get()
                .map_or((0.0, 0.0), |f| f.delta(position.index()));
            if next != prev.replace(next) {
                x.set(next.0);
                y.set(next.1);
            }
        });
        render(Placement {
            position,
            x: progress.mul(&x),
            y: progress.mul(&y),
        })
    })
    .columns(move || layout.get().columns as u32)
    .estimated_item_size(px(CATALOG_ROW_HEIGHT))
    .row_gap(px(CATALOG_GAP))
    .column_gap(px(CATALOG_GAP))
    .content_padding_x(move || px(padding(list_width.get())))
    .content_padding_bottom(px(BOTTOM))
    .w(move || px(list_width.get()))
    .self_start()
    .flex_1()
    .min_h(px(0.0))
    .on_layout(move |bounds: &Bounds<Points>| {
        height.replace(bounds.size.height.0);
    })
}
