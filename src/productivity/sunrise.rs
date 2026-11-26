use chrono::{Datelike, Local};
use std::f64::consts::PI;

/// Computes approximate local `(sunrise_hours, sunset_hours)` using NOAA solar equations (zero network calls).
pub fn compute_sunrise_sunset(
    lat_deg: f64,
    lon_deg: f64,
    day_of_year: u32,
    tz_offset_hours: f64,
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
    let zenith_rad = 90.833f64.to_radians();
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

pub fn today_sunrise_sunset(lat_deg: f64, lon_deg: f64) -> Option<(f64, f64)> {
    let now = Local::now();
    let tz_hours = now.offset().local_minus_utc() as f64 / 3600.0;
    compute_sunrise_sunset(lat_deg, lon_deg, now.ordinal(), tz_hours)
}

pub fn format_hours_hhmm(hours: f64) -> String {
    let total_mins = (hours.clamp(0.0, 23.99) * 60.0).round() as u32;
    format!("{:02}:{:02}", (total_mins / 60) % 24, total_mins % 60)
}
