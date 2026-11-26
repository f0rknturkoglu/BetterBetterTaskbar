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
}

impl StopwatchState {
    pub fn toggle(&mut self) {
        self.running = !self.running;
    }

    pub fn reset(&mut self) {
        self.running = false;
        self.elapsed_sec = 0;
    }

    pub fn tick_one_second(&mut self) {
        if self.running {
            self.elapsed_sec = self.elapsed_sec.saturating_add(1);
        }
    }

    pub fn formatted(&self) -> String {
        let h = self.elapsed_sec / 3600;
        let m = (self.elapsed_sec % 3600) / 60;
        let s = self.elapsed_sec % 60;
        if h > 0 {
            format!("{h:02}:{m:02}:{s:02}")
        } else {
            format!("{m:02}:{s:02}")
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

    pub fn set_minutes(&mut self, mins: u32) {
        self.running = false;
        self.total_sec = mins.max(1) * 60;
        self.remaining_sec = self.total_sec;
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
