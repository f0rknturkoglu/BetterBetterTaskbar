use chrono::{Datelike, Local, Timelike};
use std::f64::consts::PI;

fn compute_solar_event(
    lat_deg: f64,
    lon_deg: f64,
    day_of_year: u32,
    tz_offset_hours: f64,
    zenith_deg: f64,
) -> Option<(f64, f64)> {
    let gamma = (2.0 * PI / 365.0) * (day_of_year as f64 - 1.0);
    let eqtime = 229.18
        * (0.000075 + 0.001868 * gamma.cos()
            - 0.032077 * gamma.sin()
            - 0.014615 * (2.0 * gamma).cos()
            - 0.040849 * (2.0 * gamma).sin());
    let decl = 0.006918 - 0.399912 * gamma.cos() + 0.070257 * gamma.sin()
        - 0.006758 * (2.0 * gamma).cos()
        + 0.000907 * (2.0 * gamma).sin()
        - 0.002697 * (3.0 * gamma).cos()
        + 0.00148 * (3.0 * gamma).sin();

    let lat_rad = lat_deg.to_radians();
    let zenith_rad = zenith_deg.to_radians();
    let cos_ha = (zenith_rad.cos() / (lat_rad.cos() * decl.cos())) - lat_rad.tan() * decl.tan();
    if !(-1.0..=1.0).contains(&cos_ha) {
        return None;
    }
    let ha_deg = cos_ha.acos().to_degrees();
    let sunrise_min = 720.0 - 4.0 * (lon_deg + ha_deg) - eqtime + tz_offset_hours * 60.0;
    let sunset_min = 720.0 - 4.0 * (lon_deg - ha_deg) - eqtime + tz_offset_hours * 60.0;
    Some((
        (sunrise_min / 60.0).rem_euclid(24.0),
        (sunset_min / 60.0).rem_euclid(24.0),
    ))
}

/// Computes approximate local `(sunrise_hours, sunset_hours)` using NOAA solar equations (zero network calls).
pub fn compute_sunrise_sunset(
    lat_deg: f64,
    lon_deg: f64,
    day_of_year: u32,
    tz_offset_hours: f64,
) -> Option<(f64, f64)> {
    compute_solar_event(lat_deg, lon_deg, day_of_year, tz_offset_hours, 90.833)
}

pub fn today_sunrise_sunset(lat_deg: f64, lon_deg: f64) -> Option<(f64, f64)> {
    let now = Local::now();
    let tz_hours = now.offset().local_minus_utc() as f64 / 3600.0;
    compute_sunrise_sunset(lat_deg, lon_deg, now.ordinal(), tz_hours)
}

pub fn format_hours_hhmm(hours: f64) -> String {
    let total_mins = (hours.rem_euclid(24.0).clamp(0.0, 23.99) * 60.0).round() as u32;
    format!("{:02}:{:02}", (total_mins / 60) % 24, total_mins % 60)
}

/// Formats a duration in minutes cleanly (`"2h 14m"` or `"42m"`).
pub fn format_duration_hm(total_minutes: u32) -> String {
    let h = total_minutes / 60;
    let m = total_minutes % 60;
    if h > 0 {
        format!("{h}h {m:02}m")
    } else {
        format!("{m}m")
    }
}

/// The sun never sets (midnight sun) or never rises (polar night) today.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolarDay {
    MidnightSun,
    PolarNight,
}

/// Whether the sun stays above / below the horizon all day at this latitude.
pub fn polar_state(lat_deg: f64, day_of_year: u32) -> Option<PolarDay> {
    let gamma = (2.0 * PI / 365.0) * (day_of_year as f64 - 1.0);
    let decl = 0.006918 - 0.399912 * gamma.cos() + 0.070257 * gamma.sin()
        - 0.006758 * (2.0 * gamma).cos()
        + 0.000907 * (2.0 * gamma).sin()
        - 0.002697 * (3.0 * gamma).cos()
        + 0.00148 * (3.0 * gamma).sin();
    let lat_rad = lat_deg.to_radians();
    let cos_ha =
        (90.833f64.to_radians().cos() / (lat_rad.cos() * decl.cos())) - lat_rad.tan() * decl.tan();
    if cos_ha > 1.0 {
        Some(PolarDay::PolarNight)
    } else if cos_ha < -1.0 {
        Some(PolarDay::MidnightSun)
    } else {
        None
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SolarSnapshot {
    pub sunrise_hours: f64,
    pub sunset_hours: f64,
    pub solar_noon_hours: f64,
    pub daylight_hours: f64,
    pub civil_dawn_hours: Option<f64>,
    pub civil_dusk_hours: Option<f64>,
    pub now_hours: f64,
    pub is_daytime: bool,
    pub arc_progress: f32,
    pub next_is_sunset: bool,
    pub minutes_until_next: u32,
    /// Set when there is no sunrise or no sunset today; the times above are then
    /// placeholders and must not be shown.
    pub polar: Option<PolarDay>,
}

/// Computes full solar metrics (sunrise/sunset, solar noon, civil twilight, day/night arc progress).
pub fn compute_solar_snapshot(
    lat_deg: f64,
    lon_deg: f64,
    day_of_year: u32,
    tz_offset_hours: f64,
    now_hours: f64,
) -> SolarSnapshot {
    let (sr, ss) = compute_sunrise_sunset(lat_deg, lon_deg, day_of_year, tz_offset_hours)
        .unwrap_or((6.5, 18.5));
    let (dawn, dusk) = compute_solar_event(lat_deg, lon_deg, day_of_year, tz_offset_hours, 96.0)
        .map(|(a, b)| (Some(a), Some(b)))
        .unwrap_or((None, None));

    let polar = polar_state(lat_deg, day_of_year);
    let daylight_hours = match polar {
        Some(PolarDay::MidnightSun) => 24.0,
        Some(PolarDay::PolarNight) => 0.0,
        None if ss >= sr => ss - sr,
        None => 24.0 - sr + ss,
    };
    let solar_noon_hours = (sr + daylight_hours * 0.5).rem_euclid(24.0);
    let now_h = now_hours.rem_euclid(24.0);

    let is_daytime = match polar {
        Some(p) => p == PolarDay::MidnightSun,
        None if ss >= sr => now_h >= sr && now_h < ss,
        None => now_h >= sr || now_h < ss,
    };

    let (arc_progress, next_is_sunset, hours_until_next) = if is_daytime {
        let elapsed = (now_h - sr).rem_euclid(24.0);
        let prog = if daylight_hours > 0.01 {
            (elapsed / daylight_hours).clamp(0.0, 1.0) as f32
        } else {
            0.5
        };
        let rem = (ss - now_h).rem_euclid(24.0);
        (prog, true, rem)
    } else {
        let night_len = (24.0 - daylight_hours).max(0.01);
        let elapsed = (now_h - ss).rem_euclid(24.0);
        let prog = (elapsed / night_len).clamp(0.0, 1.0) as f32;
        let rem = (sr - now_h).rem_euclid(24.0);
        (prog, false, rem)
    };

    let arc_progress = if polar.is_some() { 0.5 } else { arc_progress };
    SolarSnapshot {
        sunrise_hours: sr,
        sunset_hours: ss,
        solar_noon_hours,
        daylight_hours,
        civil_dawn_hours: dawn,
        civil_dusk_hours: dusk,
        now_hours: now_h,
        is_daytime,
        arc_progress,
        next_is_sunset,
        minutes_until_next: if polar.is_some() {
            0
        } else {
            (hours_until_next * 60.0).round() as u32
        },
        polar,
    }
}

pub fn today_solar_snapshot(lat_deg: f64, lon_deg: f64) -> SolarSnapshot {
    let now = Local::now();
    let tz_hours = now.offset().local_minus_utc() as f64 / 3600.0;
    let now_hours = now.hour() as f64 + now.minute() as f64 / 60.0 + now.second() as f64 / 3600.0;
    compute_solar_snapshot(lat_deg, lon_deg, now.ordinal(), tz_hours, now_hours)
}
