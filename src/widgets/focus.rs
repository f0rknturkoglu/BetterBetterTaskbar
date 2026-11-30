#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusPhase {
    Work,
    Break,
}

#[derive(Debug, Clone)]
pub struct FocusTimerState {
    pub phase: FocusPhase,
    pub running: bool,
    pub remaining_sec: u32,
    pub total_sec: u32,
    pub session_index: i32,
    pub total_sessions: i32,
    pub work_minutes: i32,
    pub break_minutes: i32,
}

impl FocusTimerState {
    pub fn new(work_min: i32, break_min: i32, sessions: i32) -> Self {
        let sec = (work_min.max(1) * 60) as u32;
        Self {
            phase: FocusPhase::Work,
            running: false,
            remaining_sec: sec,
            total_sec: sec,
            session_index: 1,
            total_sessions: sessions.max(1),
            work_minutes: work_min.max(1),
            break_minutes: break_min.max(1),
        }
    }

    pub fn toggle(&mut self) {
        self.running = !self.running;
    }

    pub fn reset(&mut self) {
        self.running = false;
        self.phase = FocusPhase::Work;
        self.session_index = 1;
        self.total_sec = (self.work_minutes * 60) as u32;
        self.remaining_sec = self.total_sec;
    }

    pub fn skip_phase(&mut self) {
        match self.phase {
            FocusPhase::Work => {
                self.phase = FocusPhase::Break;
                self.total_sec = (self.break_minutes * 60) as u32;
                self.remaining_sec = self.total_sec;
            }
            FocusPhase::Break => {
                self.phase = FocusPhase::Work;
                self.session_index = (self.session_index % self.total_sessions) + 1;
                self.total_sec = (self.work_minutes * 60) as u32;
                self.remaining_sec = self.total_sec;
            }
        }
    }

    pub fn set_work_minutes(&mut self, work_min: i32, break_min: i32) {
        self.work_minutes = work_min.max(1);
        self.break_minutes = break_min.max(1);
        self.reset();
    }

    pub fn short_label(&self) -> String {
        if !self.running && self.remaining_sec == self.total_sec {
            format!("{}m", self.remaining_sec / 60)
        } else {
            self.formatted()
        }
    }

    pub fn session_label(&self) -> String {
        format!(
            "{} {}/{}",
            self.phase_label(),
            self.session_index,
            self.total_sessions
        )
    }

    pub fn tick_one_second(&mut self) {
        if !self.running {
            return;
        }
        if self.remaining_sec > 0 {
            self.remaining_sec -= 1;
        }
        if self.remaining_sec == 0 {
            match self.phase {
                FocusPhase::Work => {
                    self.phase = FocusPhase::Break;
                    self.total_sec = (self.break_minutes * 60) as u32;
                    self.remaining_sec = self.total_sec;
                }
                FocusPhase::Break => {
                    self.phase = FocusPhase::Work;
                    self.session_index = (self.session_index % self.total_sessions) + 1;
                    self.total_sec = (self.work_minutes * 60) as u32;
                    self.remaining_sec = self.total_sec;
                }
            }
        }
    }

    pub fn phase_label(&self) -> &'static str {
        match self.phase {
            FocusPhase::Work => "Focus",
            FocusPhase::Break => "Break",
        }
    }

    pub fn formatted(&self) -> String {
        format!(
            "{:02}:{:02}",
            self.remaining_sec / 60,
            self.remaining_sec % 60
        )
    }

    pub fn progress(&self) -> f32 {
        if self.total_sec == 0 {
            return 0.0;
        }
        1.0 - (self.remaining_sec as f32 / self.total_sec as f32)
    }
}

#[derive(Debug, Clone, Default)]
pub struct StopwatchState {
    pub running: bool,
    pub elapsed_sec: u32,
    pub laps: Vec<u32>,
}

impl StopwatchState {
    pub fn toggle(&mut self) {
        self.running = !self.running;
    }

    pub fn reset(&mut self) {
        self.running = false;
        self.elapsed_sec = 0;
        self.laps.clear();
    }

    pub fn lap(&mut self) {
        if self.elapsed_sec > 0 && self.laps.len() < 50 {
            self.laps.push(self.elapsed_sec);
        }
    }

    pub fn lap_split(&self, index: usize) -> u32 {
        let Some(&cur) = self.laps.get(index) else {
            return 0;
        };
        let prev = index
            .checked_sub(1)
            .and_then(|i| self.laps.get(i).copied())
            .unwrap_or(0);
        cur.saturating_sub(prev)
    }

    pub fn tick_one_second(&mut self) {
        if self.running {
            self.elapsed_sec = self.elapsed_sec.saturating_add(1);
        }
    }

    pub fn format_duration(secs: u32) -> String {
        let h = secs / 3600;
        let m = (secs % 3600) / 60;
        let s = secs % 60;
        if h > 0 {
            format!("{h:02}:{m:02}:{s:02}")
        } else {
            format!("{m:02}:{s:02}")
        }
    }

    pub fn formatted(&self) -> String {
        Self::format_duration(self.elapsed_sec)
    }

    pub fn short_label(&self) -> String {
        if self.elapsed_sec >= 3600 {
            format!(
                "{}h{:02}",
                self.elapsed_sec / 3600,
                (self.elapsed_sec % 3600) / 60
            )
        } else {
            self.formatted()
        }
    }
}

#[derive(Debug, Clone)]
pub struct CountdownState {
    pub running: bool,
    pub total_sec: u32,
    pub remaining_sec: u32,
}

impl Default for CountdownState {
    fn default() -> Self {
        Self {
            running: false,
            total_sec: 300,
            remaining_sec: 300,
        }
    }
}

impl CountdownState {
    pub fn toggle(&mut self) {
        if !self.running && self.remaining_sec == 0 {
            self.remaining_sec = self.total_sec.max(60);
        }
        self.running = !self.running;
    }

    pub fn reset(&mut self) {
        self.running = false;
        self.remaining_sec = self.total_sec.max(60);
    }

    pub fn set_minutes(&mut self, mins: u32) {
        self.running = false;
        self.total_sec = mins.max(1) * 60;
        self.remaining_sec = self.total_sec;
    }

    pub fn set_seconds(&mut self, secs: u32) {
        self.running = false;
        self.total_sec = secs.clamp(10, 86_399);
        self.remaining_sec = self.total_sec;
    }

    pub fn adjust_seconds(&mut self, delta: i32) {
        let min_sec = if self.running { 10 } else { 60 };
        let next = (self.remaining_sec as i64 + delta as i64).clamp(min_sec, 86_399) as u32;
        if !self.running && self.remaining_sec == self.total_sec {
            self.total_sec = next;
            self.remaining_sec = next;
        } else {
            self.remaining_sec = next;
            if self.remaining_sec > self.total_sec {
                self.total_sec = self.remaining_sec;
            }
        }
    }

    pub fn is_finished(&self) -> bool {
        !self.running && self.remaining_sec == 0
    }

    pub fn tick_one_second(&mut self) {
        if self.running && self.remaining_sec > 0 {
            self.remaining_sec -= 1;
            if self.remaining_sec == 0 {
                self.running = false;
            }
        }
    }

    pub fn formatted(&self) -> String {
        if self.remaining_sec >= 3600 {
            let h = self.remaining_sec / 3600;
            let m = (self.remaining_sec % 3600) / 60;
            let s = self.remaining_sec % 60;
            format!("{h}:{m:02}:{s:02}")
        } else {
            format!(
                "{:02}:{:02}",
                self.remaining_sec / 60,
                self.remaining_sec % 60
            )
        }
    }

    pub fn total_label(&self) -> String {
        let h = self.total_sec / 3600;
        let m = (self.total_sec % 3600) / 60;
        let s = self.total_sec % 60;
        if h > 0 && m > 0 {
            format!("{h}h {m}m")
        } else if h > 0 {
            format!("{h}h")
        } else if m > 0 && s > 0 {
            format!("{m}m {s}s")
        } else if m > 0 {
            format!("{m}m")
        } else {
            format!("{s}s")
        }
    }

    pub fn short_label(&self) -> String {
        if self.is_finished() {
            "00:00".into()
        } else if !self.running
            && self.remaining_sec == self.total_sec
            && self.total_sec.is_multiple_of(60)
        {
            self.total_label()
        } else if self.remaining_sec >= 3600 {
            format!(
                "{}h{:02}",
                self.remaining_sec / 3600,
                (self.remaining_sec % 3600) / 60
            )
        } else {
            self.formatted()
        }
    }

    pub fn progress(&self) -> f32 {
        if self.total_sec == 0 {
            return 0.0;
        }
        1.0 - (self.remaining_sec as f32 / self.total_sec as f32)
    }

    pub fn remaining_fraction(&self) -> f32 {
        if self.total_sec == 0 {
            return 0.0;
        }
        (self.remaining_sec as f32 / self.total_sec as f32).clamp(0.0, 1.0)
    }
}
