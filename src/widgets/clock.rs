use crate::config::{AppSettings, ClockDateFormat, ClockDateStyle};
use chrono::{DateTime, Local};

pub fn format_clock_parts(settings: &AppSettings, now: DateTime<Local>) -> (String, String) {
    let time_fmt = match (settings.clock_24_hour, settings.clock_show_seconds) {
        (true, true) => "%H:%M:%S",
        (true, false) => "%H:%M",
        // No leading zero in 12-hour mode ("9:41 AM", not "09:41 AM").
        (false, true) => "%-I:%M:%S %p",
        (false, false) => "%-I:%M %p",
    };
    let time = now.format(time_fmt).to_string();

    let date = match settings.date_style {
        ClockDateStyle::Hidden => String::new(),
        ClockDateStyle::DayAndShortDate => now.format("%a, %d %b").to_string(),
        ClockDateStyle::ShortDateOnly => now.format("%d %b").to_string(),
        ClockDateStyle::NumericDate => match settings.date_format {
            ClockDateFormat::System | ClockDateFormat::DdMmYyyy => {
                now.format("%d/%m/%Y").to_string()
            }
            ClockDateFormat::DdMmYy => now.format("%d/%m/%y").to_string(),
            ClockDateFormat::MmDdYyyy => now.format("%m/%d/%Y").to_string(),
            ClockDateFormat::YyyyMmDd => now.format("%Y-%m-%d").to_string(),
            ClockDateFormat::DdMmYyyyDots => now.format("%d.%m.%Y").to_string(),
        },
    };
    (time, date)
}
