use crate::config::AutomationSettings;
use crate::productivity::CalendarEvent;
use crate::widgets::focus::FocusPhase;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AutomationTrigger {
    PauseMedia,
    SetFocusMode(bool),
}

#[derive(Debug, Clone, Default)]
pub struct AutomationEngine {
    last_meeting_key: String,
    pomodoro_forced_focus: bool,
    pre_pomodoro_focus_mode: bool,
}

impl AutomationEngine {
    pub fn evaluate(
        &mut self,
        cfg: &AutomationSettings,
        current_focus_mode: bool,
        pomodoro_running: bool,
        pomodoro_phase: FocusPhase,
        next_event: Option<&CalendarEvent>,
        now_epoch: i64,
    ) -> Vec<AutomationTrigger> {
        let mut triggers = Vec::new();

        // 1. Pause media automatically when a calendar meeting starts (once per event)
        if cfg.pause_media_on_meeting {
            if let Some(ev) = next_event {
                if now_epoch >= ev.start_epoch && now_epoch <= ev.start_epoch + 90 {
                    let key = format!("{}@{}", ev.title, ev.start_epoch);
                    if key != self.last_meeting_key {
                        self.last_meeting_key = key;
                        triggers.push(AutomationTrigger::PauseMedia);
                    }
                }
            }
        }

        // 2. Enable Focus Mode automatically during Pomodoro work intervals, restore after
        if cfg.focus_mode_on_pomodoro {
            let work_active = pomodoro_running && pomodoro_phase == FocusPhase::Work;
            if work_active && !self.pomodoro_forced_focus {
                self.pre_pomodoro_focus_mode = current_focus_mode;
                self.pomodoro_forced_focus = true;
                if !current_focus_mode {
                    triggers.push(AutomationTrigger::SetFocusMode(true));
                }
            } else if !work_active && self.pomodoro_forced_focus {
                self.pomodoro_forced_focus = false;
                if current_focus_mode != self.pre_pomodoro_focus_mode {
                    triggers.push(AutomationTrigger::SetFocusMode(
                        self.pre_pomodoro_focus_mode,
                    ));
                }
            }
        }

        triggers
    }

    pub fn poll_multiplier(cfg: &AutomationSettings, energy_saver_active: bool) -> u64 {
        if cfg.save_battery_on_energy_saver && energy_saver_active {
            3
        } else {
            1
        }
    }
}
