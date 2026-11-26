use crate::config::EasingStyle;
use crate::layout::FisheyeLayout;

pub fn ease(style: EasingStyle, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    match style {
        EasingStyle::Linear => t,
        EasingStyle::QuadraticOut => 1.0 - (1.0 - t) * (1.0 - t),
        EasingStyle::CubicOut => 1.0 - (1.0 - t).powi(3),
        EasingStyle::BackOut => {
            let c1 = 1.70158;
            let c3 = c1 + 1.0;
            1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
        }
    }
}

pub fn flyout_anim_duration_ms(speed: i32) -> u32 {
    match speed.clamp(1, 5) {
        1 => 360,
        2 => 240,
        3 => 170,
        4 => 120,
        _ => 80,
    }
}

#[derive(Debug, Clone)]
pub struct SpringScalar {
    pub value: f64,
    pub target: f64,
    pub velocity: f64,
    pub max_val: f64,
    pub active: bool,
}

impl SpringScalar {
    pub fn new(initial: f64, max_val: f64) -> Self {
        Self {
            value: initial,
            target: initial,
            velocity: 0.0,
            max_val,
            active: false,
        }
    }

    pub fn set_target(&mut self, target: f64) {
        if (self.target - target).abs() > 0.001 {
            self.target = target;
            self.active = true;
        }
    }

    pub fn step(&mut self, dt: f64) -> bool {
        self.step_with_speed(dt, crate::config::MagnificationSpeed::Normal)
    }

    pub fn step_with_speed(&mut self, dt: f64, speed: crate::config::MagnificationSpeed) -> bool {
        if !self.active {
            return false;
        }
        let (nv, nvel, settled) = FisheyeLayout::step_spring_with_speed(
            self.value,
            self.target,
            self.velocity,
            dt,
            self.max_val,
            speed,
        );
        self.value = nv;
        self.velocity = nvel;
        self.active = !settled;
        true
    }
}

#[derive(Debug, Clone)]
pub struct TweenScalar {
    pub from: f32,
    pub to: f32,
    pub current: f32,
    pub elapsed_ms: f32,
    pub duration_ms: f32,
    pub style: EasingStyle,
    pub active: bool,
}

impl TweenScalar {
    pub fn new(initial: f32) -> Self {
        Self {
            from: initial,
            to: initial,
            current: initial,
            elapsed_ms: 0.0,
            duration_ms: 200.0,
            style: EasingStyle::CubicOut,
            active: false,
        }
    }

    pub fn start(&mut self, to: f32, duration_ms: u32, style: EasingStyle) {
        if (self.to - to).abs() < 0.001 && !self.active {
            self.current = to;
            return;
        }
        self.from = self.current;
        self.to = to;
        self.elapsed_ms = 0.0;
        self.duration_ms = duration_ms.max(1) as f32;
        self.style = style;
        self.active = true;
    }

    pub fn step(&mut self, dt_ms: f32) -> bool {
        if !self.active {
            return false;
        }
        self.elapsed_ms += dt_ms;
        let t = (self.elapsed_ms / self.duration_ms).clamp(0.0, 1.0);
        let e = ease(self.style, t);
        self.current = self.from + (self.to - self.from) * e;
        if t >= 1.0 {
            self.current = self.to;
            self.active = false;
        }
        true
    }
}
