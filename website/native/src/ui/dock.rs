use super::gallery_width;
use crate::state::{docked_inspector, docked_inspector_width, wide};
use nsh_core::{
    animation::{Curve, EaseMode},
    element::{AnimatedNode, AnimatedValue, layout_rtl},
    prelude::*,
};
use std::cell::RefCell;

#[derive(Clone, Copy)]
pub(super) struct Dock {
    pub mounted: Signal<bool>,
    pub moving: Signal<bool>,
    pub open_layout: Signal<bool>,
    pub progress: AnimatedValue,
    pub translation: AnimatedNode,
    pub header_left_x: AnimatedNode,
    pub header_center_x: AnimatedNode,
    pub header_right_x: AnimatedNode,
    header_active: AnimatedValue,
}

impl Dock {
    pub fn new(inspect: Signal<bool>) -> Self {
        let open = inspect.get_untracked() && docked_inspector();
        let progress = animated_value(if open { 1.0 } else { 0.0 });
        let header_active = animated_value(0.0);
        let travel = animated_value(0.0);
        let dx_left = animated_value(0.0);
        let dx_center = animated_value(0.0);
        let dx_right = animated_value(0.0);
        effect(move || {
            let max = docked_inspector_width();
            let full = gallery_width();
            let pad = if wide() { 32.0 } else { 16.0 };
            let left_wide = ((full - 1440.0) * 0.5).max(pad);
            let left_narrow = ((full - max - 1440.0) * 0.5).max(pad);
            let left_ltr = left_narrow - left_wide;
            let right_ltr = -max - left_ltr;
            let center_ltr = -0.5 * max;
            let sign = if layout_rtl() { -1.0 } else { 1.0 };
            travel.set(if layout_rtl() { -max } else { max });
            dx_left.set(sign * left_ltr);
            dx_center.set(sign * center_ltr);
            dx_right.set(sign * right_ltr);
        });
        let header_p = progress.mul(&header_active);
        let dock = Self {
            mounted: signal(open),
            moving: signal(false),
            open_layout: signal(open),
            progress,
            translation: travel.sub(&travel.mul(&progress)),
            header_left_x: header_p.mul(&dx_left),
            header_center_x: header_p.mul(&dx_center),
            header_right_x: header_p.mul(&dx_right),
            header_active,
        };
        let owner = Owner::current();
        let task = RefCell::new(None::<Spawned<()>>);
        effect(move || {
            let enabled = docked_inspector();
            let open = inspect.get() && enabled;
            let target = if open { 1.0 } else { 0.0 };
            if let Some(previous) = task.borrow_mut().take() {
                previous.cancel();
            }
            if reduce_motion()
                || !enabled
                || (!dock.moving.get_untracked() && open == dock.mounted.get_untracked())
            {
                progress.set(target);
                dock.settle(open);
                return;
            }
            let was_moving = dock.moving.get_untracked();
            progress.stop();
            batch(|| {
                if open && !dock.mounted.get_untracked() {
                    dock.mounted.set(true);
                }
                if dock.open_layout.get_untracked() {
                    dock.open_layout.set(false);
                }
                dock.header_active.set(1.0);
                dock.moving.set(true);
            });
            let handle = owner.run(|| spawn(dock.run(owner, open, target, was_moving)));
            *task.borrow_mut() = Some(handle);
        });
        dock
    }

    fn settle(self, open: bool) {
        batch(|| {
            self.open_layout.set(open);
            self.header_active.set(0.0);
            self.mounted.set(open);
            self.moving.set(false);
        });
    }

    async fn run(self, owner: Owner, open: bool, target: f32, was_moving: bool) {
        // On Web, yield one frame on cold start so offscreen inspector preview and grid offsets
        // finish painting before the animation clock starts; mid-flight reversals begin immediately.
        #[cfg(target_arch = "wasm32")]
        if !was_moving {
            next_frame().await;
            if !owner.is_live() {
                return;
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        let _ = was_moving;
        let duration = if open { 220.0 } else { 180.0 };
        let finished = self
            .progress
            .timing(target, duration, Easing::Curve(Curve::Quad, EaseMode::Out))
            .await;
        if finished && owner.is_live() {
            // On Web, let the final visual frame commit before switching layout columns.
            #[cfg(target_arch = "wasm32")]
            next_frame().await;
            if owner.is_live() {
                self.settle(open);
            }
        }
    }
}
