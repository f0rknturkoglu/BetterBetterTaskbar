use crate::config::MagnificationSpeed;
use std::f64::consts::PI;

pub const SPRING_STIFFNESS: f64 = 340.0;
pub const SPRING_DAMPING: f64 = 26.0;
pub const SLOT_EXPANSION_FACTOR: f64 = 0.85;
pub const MAX_LIFT_DIPS: f64 = 5.0;
pub const PREVIEW_GAP: f64 = 12.0;

pub struct FisheyeLayout;

impl FisheyeLayout {
    /// Raised-cosine falloff: 1.0 at distance 0, smoothly tapering to 0.0 at >= radius.
    pub fn compute_falloff(distance: f64, radius: f64) -> f64 {
        if !distance.is_finite() || !radius.is_finite() || radius <= 0.0 {
            return 0.0;
        }
        let d = distance.abs();
        if d >= radius {
            return 0.0;
        }
        0.5 * (1.0 + (PI * d / radius).cos())
    }

    pub fn compute_target_scale(distance: f64, radius: f64, max_scale: f64) -> f64 {
        if !max_scale.is_finite() || max_scale <= 1.0 {
            return 1.0;
        }
        let falloff = Self::compute_falloff(distance, radius);
        1.0 + (max_scale - 1.0) * falloff
    }

    /// Closed-form damped spring step: exact for any dt, frame-rate independent.
    pub fn step_spring(
        current: f64,
        target: f64,
        velocity: f64,
        dt_seconds: f64,
        max_scale: f64,
    ) -> (f64, f64, bool) {
        Self::step_spring_with_speed(
            current,
            target,
            velocity,
            dt_seconds,
            max_scale,
            MagnificationSpeed::Normal,
        )
    }

    pub fn step_spring_with_speed(
        current: f64,
        target: f64,
        velocity: f64,
        dt_seconds: f64,
        max_scale: f64,
        speed: MagnificationSpeed,
    ) -> (f64, f64, bool) {
        let dt = if dt_seconds.is_finite() {
            dt_seconds.clamp(0.001, 0.05)
        } else {
            0.016
        };
        let (stiffness, damping) = match speed {
            MagnificationSpeed::Slow => (190.0, 22.0),
            MagnificationSpeed::Normal => (SPRING_STIFFNESS, SPRING_DAMPING),
            MagnificationSpeed::Fast => (580.0, 34.0),
        };
        let omega = stiffness.sqrt();
        let eta = damping / 2.0;
        let omega_d = (omega * omega - eta * eta).max(1.0).sqrt();
        let decay = (-eta * dt).exp();
        let cos = (omega_d * dt).cos();
        let sin = (omega_d * dt).sin();
        let offset = current - target;
        let temp = (velocity + eta * offset) / omega_d;
        let mut next = target + decay * (offset * cos + temp * sin);
        let next_velocity = decay * (velocity * cos - (omega_d * offset + eta * temp) * sin);
        next = next.clamp(1.0, max_scale.max(1.0) + 0.02);

        if (target - next).abs() < 0.004 && next_velocity.abs() < 0.02 {
            return (target, 0.0, true);
        }
        (next, next_velocity, false)
    }

    /// Distributes desired slot width/height expansions while strictly respecting `available_expansion`.
    pub fn compute_slot_extras(
        scales: &[f64],
        base_sizes: &[f64],
        available_expansion: f64,
        extras_out: &mut [f64],
    ) -> f64 {
        let count = scales.len().min(base_sizes.len()).min(extras_out.len());
        let mut total_desired = 0.0;
        for i in 0..count {
            let desired =
                (scales[i] - 1.0).max(0.0) * base_sizes[i].max(0.0) * SLOT_EXPANSION_FACTOR;
            extras_out[i] = desired;
            total_desired += desired;
        }

        if total_desired <= 0.001 || !available_expansion.is_finite() || available_expansion <= 0.0
        {
            extras_out[..count].fill(0.0);
            return 0.0;
        }

        if total_desired <= available_expansion {
            return total_desired;
        }

        let ratio = available_expansion / total_desired;
        let mut total_actual = 0.0;
        for extra in extras_out.iter_mut().take(count) {
            *extra *= ratio;
            total_actual += *extra;
        }
        total_actual
    }

    /// Computes subtle upward/outward lift (DIP) clamped to available headroom so magnified icons never clip.
    pub fn compute_safe_lift(
        scale: f64,
        max_scale: f64,
        icon_size: f64,
        available_headroom: f64,
    ) -> f64 {
        if scale <= 1.001 || max_scale <= 1.0 {
            return 0.0;
        }
        let progress = ((scale - 1.0) / (max_scale - 1.0)).clamp(0.0, 1.0);
        let desired_lift = MAX_LIFT_DIPS * progress;
        let growth_outward = icon_size.max(0.0) * (scale - 1.0);
        let remaining_headroom = (available_headroom - growth_outward - 1.0).max(0.0);
        desired_lift.min(remaining_headroom)
    }

    /// Extra vertical/side gap (DIP) added above PREVIEW_GAP when magnification is enabled.
    pub fn compute_preview_clearance(icon_size: f64, effective_max_scale: f64) -> f64 {
        if !icon_size.is_finite()
            || icon_size <= 0.0
            || !effective_max_scale.is_finite()
            || effective_max_scale <= 1.0
        {
            return 0.0;
        }
        let peak_growth = icon_size * (effective_max_scale - 1.0) + MAX_LIFT_DIPS;
        let desired_gap = peak_growth + 10.0;
        (desired_gap - PREVIEW_GAP).ceil().max(0.0)
    }

    pub fn should_resume_after_scroll(
        has_magnification_pointer: bool,
        rendering: bool,
        has_last_pointer_point: bool,
    ) -> bool {
        has_last_pointer_point && !has_magnification_pointer && !rendering
    }
}
