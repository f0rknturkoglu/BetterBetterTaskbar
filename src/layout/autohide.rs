use crate::config::AutoHideMode;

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
        }
    }
}

impl AutoHideController {
    pub fn evaluate(&mut self, mode: AutoHideMode) -> AutoHideState {
        let should_show = if self.fullscreen_active {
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
