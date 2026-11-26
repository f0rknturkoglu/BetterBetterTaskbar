use crate::config::TemperatureUnit;
use crate::platform::http::https_get;
use serde_json::Value;

#[derive(Debug, Clone)]
pub struct WeatherForecastDay {
    pub date: String,
    pub temp_min_c: f32,
    pub temp_max_c: f32,
    pub weather_code: i32,
    /// Highest chance of precipitation that day (%).
    pub precip_chance: Option<i32>,
}

#[derive(Debug, Clone)]
pub struct WeatherSnapshot {
    pub city: String,
    pub temp_c: f32,
    pub apparent_c: f32,
    pub humidity: i32,
    pub wind_kph: f32,
    pub weather_code: i32,
    pub condition_label: String,
    pub forecast: Vec<WeatherForecastDay>,
    /// Chance of precipitation for the current hour (%).
    pub precip_chance_now: Option<i32>,
}

pub struct WeatherService;

impl WeatherService {
    pub fn format_temp(temp_c: f32, unit: TemperatureUnit) -> String {
        match unit {
            TemperatureUnit::Celsius => format!("{}°C", temp_c.round() as i32),
            TemperatureUnit::Fahrenheit => {
                let f = temp_c * 9.0 / 5.0 + 32.0;
                format!("{}°F", f.round() as i32)
            }
        }
    }

    pub fn format_temp_short(temp_c: f32, unit: TemperatureUnit) -> String {
        match unit {
            TemperatureUnit::Celsius => format!("{}°", temp_c.round() as i32),
            TemperatureUnit::Fahrenheit => {
                let f = temp_c * 9.0 / 5.0 + 32.0;
                format!("{}°", f.round() as i32)
            }
        }
    }

    pub fn fetch_weather(city: &str) -> Option<WeatherSnapshot> {
        let query = if city.trim().is_empty() {
            "Istanbul"
        } else {
            city.trim()
        };
        let encoded = url_encode(query);
        let geo_path = format!("/v1/search?name={encoded}&count=1&language=en&format=json");
        let geo_raw = https_get("geocoding-api.open-meteo.com", &geo_path, None).ok()?;
        let geo_json: Value = serde_json::from_str(&geo_raw).ok()?;
        let first = geo_json.get("results")?.as_array()?.first()?;
        let lat = first.get("latitude")?.as_f64()?;
        let lon = first.get("longitude")?.as_f64()?;
        let resolved_name = first
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or(query)
            .to_string();

        let wx_path = format!(
            "/v1/forecast?latitude={lat:.4}&longitude={lon:.4}&current=temperature_2m,apparent_temperature,relative_humidity_2m,wind_speed_10m,weather_code&hourly=precipitation_probability&forecast_hours=1&daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max&forecast_days=5&timezone=auto"
        );
        let wx_raw = https_get("api.open-meteo.com", &wx_path, None).ok()?;
        let wx_json: Value = serde_json::from_str(&wx_raw).ok()?;
        let cur = wx_json.get("current")?;
        let temp_c = cur.get("temperature_2m")?.as_f64()? as f32;
        let apparent_c = cur
            .get("apparent_temperature")
            .and_then(|v| v.as_f64())
            .unwrap_or(temp_c as f64) as f32;
        let humidity = cur
            .get("relative_humidity_2m")
            .and_then(|v| v.as_i64())
            .unwrap_or(0) as i32;
        let wind_kph = cur
            .get("wind_speed_10m")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0) as f32;
        let code = cur
            .get("weather_code")
            .and_then(|v| v.as_i64())
            .unwrap_or(0) as i32;

        let mut forecast = Vec::new();
        if let Some(daily) = wx_json.get("daily") {
            let dates = daily.get("time").and_then(|v| v.as_array());
            let mins = daily.get("temperature_2m_min").and_then(|v| v.as_array());
            let maxs = daily.get("temperature_2m_max").and_then(|v| v.as_array());
            let codes = daily.get("weather_code").and_then(|v| v.as_array());
            let rain = daily
                .get("precipitation_probability_max")
                .and_then(|v| v.as_array());
            if let (Some(d), Some(mn), Some(mx), Some(cd)) = (dates, mins, maxs, codes) {
                for (i, date_val) in d.iter().enumerate().take(5) {
                    forecast.push(WeatherForecastDay {
                        date: date_val.as_str().unwrap_or("").to_string(),
                        temp_min_c: mn.get(i).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
                        temp_max_c: mx.get(i).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
                        weather_code: cd.get(i).and_then(|v| v.as_i64()).unwrap_or(0) as i32,
                        precip_chance: rain
                            .and_then(|r| r.get(i))
                            .and_then(|v| v.as_i64())
                            .map(|v| v as i32),
                    });
                }
            }
        }

        let precip_chance_now = wx_json
            .get("hourly")
            .and_then(|h| h.get("precipitation_probability"))
            .and_then(|v| v.as_array())
            .and_then(|a| a.first())
            .and_then(|v| v.as_i64())
            .map(|v| v as i32);

        Some(WeatherSnapshot {
            precip_chance_now,
            city: resolved_name,
            temp_c,
            apparent_c,
            humidity,
            wind_kph,
            weather_code: code,
            condition_label: wmo_label(code).to_string(),
            forecast,
        })
    }
}

pub fn wmo_label(code: i32) -> &'static str {
    match code {
        0 => "Clear",
        1..=3 => "Partly Cloudy",
        45 | 48 => "Fog",
        51..=57 => "Drizzle",
        61..=67 => "Rain",
        71..=77 => "Snow",
        80..=82 => "Showers",
        95..=99 => "Thunderstorm",
        _ => "Cloudy",
    }
}

fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' {
            out.push(b as char);
        } else if b == b' ' {
            out.push_str("%20");
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}
