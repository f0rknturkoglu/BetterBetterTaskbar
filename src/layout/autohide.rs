use crate::config::{AutoHideMode, DockEdge};
use crate::layout::RectF;

/// Returns true when pointer `(px, py)` in physical screen pixels touches the edge
/// trigger strip (`trigger_px` thick) of `mon_bounds`.
pub fn pointer_hits_trigger_zone(
    edge: DockEdge,
    mon: RectF,
    px: f32,
    py: f32,
    trigger_px: f32,
) -> bool {
    let t = trigger_px.max(2.0);
    match edge {
        DockEdge::Bottom => {
            px >= mon.x && px <= mon.right() && py >= mon.bottom() - t && py <= mon.bottom()
        }
        DockEdge::Top => px >= mon.x && px <= mon.right() && py >= mon.y && py <= mon.y + t,
        DockEdge::Left => py >= mon.y && py <= mon.bottom() && px >= mon.x && px <= mon.x + t,
        DockEdge::Right => {
            py >= mon.y && py <= mon.bottom() && px >= mon.right() - t && px <= mon.right()
        }
    }
}

/// Returns true when two rectangles intersect with non-zero area.
pub fn rects_overlap(a: RectF, b: RectF) -> bool {
    a.x < b.right() && a.right() > b.x && a.y < b.bottom() && a.bottom() > b.y
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoHideState {
    Visible,
    Hidden,
}

#[derive(Debug, Clone)]
pub struct AutoHideController {
    pub state: AutoHideState,
    pub pointer_in_trigger_zone: bool,
    pub pointer_over_dock: bool,
    pub flyout_open: bool,
    pub win_key_revealed: bool,
    pub active_window_overlaps: bool,
    pub fullscreen_active: bool,
    pub force_hide: bool,
}

impl Default for AutoHideController {
    fn default() -> Self {
        Self {
            state: AutoHideState::Visible,
            pointer_in_trigger_zone: false,
            pointer_over_dock: false,
            flyout_open: false,
            win_key_revealed: false,
            active_window_overlaps: false,
            fullscreen_active: false,
            force_hide: false,
        }
    }
}

impl AutoHideController {
    pub fn evaluate(&mut self, mode: AutoHideMode) -> AutoHideState {
        let should_show = if self.fullscreen_active || self.force_hide {
            self.pointer_in_trigger_zone || self.pointer_over_dock || self.win_key_revealed
        } else {
            match mode {
                AutoHideMode::Disabled => true,
                AutoHideMode::Always => {
                    self.pointer_in_trigger_zone
                        || self.pointer_over_dock
                        || self.flyout_open
                        || self.win_key_revealed
                }
                AutoHideMode::Smart => {
                    !self.active_window_overlaps
                        || self.pointer_in_trigger_zone
                        || self.pointer_over_dock
                        || self.flyout_open
                        || self.win_key_revealed
                }
            }
        };

        self.state = if should_show {
            AutoHideState::Visible
        } else {
            AutoHideState::Hidden
        };
        self.state
    }
}
