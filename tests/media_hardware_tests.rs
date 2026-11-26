use bettertaskbar::config::{
    AiUsageRing, AntigravityGroupsFlags, AppFilterMode, AppSettings, TemperatureUnit,
};
use bettertaskbar::hardware::ai_usage::{AiProviderId, AiUsageService};
use bettertaskbar::hardware::stats::{format_net_speed, sample_keyboard_layout};
use bettertaskbar::hardware::weather::{wmo_label, WeatherService};
use bettertaskbar::hardware::wireless_battery::{
    clean_device_name, infer_device_kind, WirelessDeviceKind,
};
use bettertaskbar::media::smtc::{filter_session_id, friendly_player_name};
use bettertaskbar::media::visualizer::compute_fft_bars;
use rustfft::FftPlanner;
use std::f32::consts::PI;

#[test]
fn app_filtering_whitelist_and_blacklist() {
    let mut s = AppSettings {
        app_filtering_enabled: true,
        app_filtering_mode: AppFilterMode::Whitelist,
        allowed_apps: vec!["spotify".into()],
        ..Default::default()
    };
    assert!(filter_session_id("Spotify.exe", &s));
    assert!(!filter_session_id("chrome.exe", &s));

    s.app_filtering_mode = AppFilterMode::Blacklist;
    s.blocked_apps = vec!["chrome".into()];
    assert!(filter_session_id("Spotify.exe", &s));
    assert!(!filter_session_id("msedge_chrome.exe", &s));
}

#[test]
fn friendly_player_and_weather_formatting() {
    assert_eq!(
        friendly_player_name("SpotifyAB.SpotifyMusic!App"),
        "Spotify"
    );
    assert_eq!(friendly_player_name("chrome.exe"), "Chrome");

    assert_eq!(
        WeatherService::format_temp(21.4, TemperatureUnit::Celsius),
        "21°C"
    );
    assert_eq!(
        WeatherService::format_temp(0.0, TemperatureUnit::Fahrenheit),
        "32°F"
    );
    assert_eq!(wmo_label(0), "Clear");
    assert_eq!(wmo_label(95), "Thunderstorm");
}

#[test]
fn fft_visualizer_detects_sine_peak_and_mirrors() {
    let n = 1024usize;
    let mut planner = FftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(n);
    let hann: Vec<f32> = (0..n)
        .map(|i| 0.5 * (1.0 - (2.0 * PI * i as f32 / (n as f32 - 1.0)).cos()))
        .collect();
    let ring: Vec<f32> = (0..n)
        .map(|i| 0.7 * (2.0 * PI * 32.0 * i as f32 / n as f32).sin())
        .collect();

    let bars = compute_fft_bars(&ring, 0, &hann, fft.as_ref(), 10, 2, 2, true);
    assert_eq!(bars.len(), 10);
    // Centered symmetry: bar 0 == bar 9, bar 4 == bar 5
    assert!((bars[0] - bars[9]).abs() < 0.001);
    assert!((bars[4] - bars[5]).abs() < 0.001);
    assert!(bars.iter().any(|&v| v > 0.2));
}

#[test]
fn wireless_kind_net_speed_and_ai_usage() {
    assert_eq!(
        infer_device_kind("Logitech G Pro X Superlight Mouse"),
        WirelessDeviceKind::Mouse
    );
    assert_eq!(
        infer_device_kind("Sony WH-1000XM5 Headphones"),
        WirelessDeviceKind::Headset
    );
    assert_eq!(
        infer_device_kind("Xbox Wireless Controller"),
        WirelessDeviceKind::Controller
    );
    assert_eq!(
        infer_device_kind("soundcore Q30 Hands-Free AG"),
        WirelessDeviceKind::Headset
    );
    assert_eq!(
        clean_device_name("soundcore Q30 Hands-Free AG"),
        "soundcore Q30"
    );
    assert_eq!(clean_device_name("WH-1000XM5 Stereo"), "WH-1000XM5");
    assert_eq!(clean_device_name("Hands-Free AG"), "Hands-Free AG");
    assert_eq!(
        infer_device_kind("Galaxy Buds2 Pro"),
        WirelessDeviceKind::Earbuds
    );
    assert_eq!(infer_device_kind("JBL Flip 6"), WirelessDeviceKind::Speaker);
    assert_eq!(
        infer_device_kind("Xbox Wireless Controller"),
        WirelessDeviceKind::Controller
    );

    assert_eq!(format_net_speed(512), "512 B/s");
    assert_eq!(format_net_speed(2048), "2 KB/s");
    assert_eq!(format_net_speed(5 * 1024 * 1024), "5.0 MB/s");
    assert!(!sample_keyboard_layout().is_empty());

    let q = AiUsageService::query_provider(
        AiProviderId::Antigravity,
        AntigravityGroupsFlags::default(),
    );
    assert_eq!(q.provider.widget_id(), "AiUsageAntigravity");
    let pct = q.ring_percent(AiUsageRing::Highest);
    assert!((0.0..=100.0).contains(&pct));
    assert!(!q.detail_lines.is_empty());
}
