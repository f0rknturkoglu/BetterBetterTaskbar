use crate::config::{AppTheme, DockEdge, DockSize};

#[derive(Debug, Clone, PartialEq)]
pub enum SmartCommand {
    SetVolume(f32),
    ToggleMute,
    SetBrightness(u32),
    SetDockEdge(DockEdge),
    SetDockSize(DockSize),
    AdjustDockScale(f64),
    SetTheme(AppTheme),
    StartCountdownMinutes(u32),
    TogglePomodoro,
    AddTodo(String),
    AddNote(String),
    EvaluateMath { expr: String, result: f64 },
    OpenSettings,
    OpenTaskManager,
    LockPc,
    OpenRecycleBin,
    OpenOnScreenKeyboard,
    WebSearch(String),
    RunCommand(String),
    ToggleNightLight,
    ToggleAlwaysOnTop,
    SnapWindow { left: bool },
    TakeScreenshot,
    PickScreenColor,
    OpenPowerToys,
    PowerToysFancyZones,
    PowerToysTextExtractor,
    PowerToysScreenRuler,
}

impl SmartCommand {
    pub fn display_label(&self) -> String {
        match self {
            Self::SetVolume(v) => format!("Action: Set Volume to {}%", (v * 100.0).round() as i32),
            Self::ToggleMute => "Action: Toggle Audio Mute".into(),
            Self::SetBrightness(b) => format!("Action: Set Brightness to {b}%"),
            Self::SetDockEdge(e) => format!("Action: Move Dock to {e:?} Edge"),
            Self::SetDockSize(s) => format!("Action: Set Dock Size to {s:?}"),
            Self::AdjustDockScale(d) => {
                if *d > 0.0 {
                    "Action: Make Dock Bigger".into()
                } else {
                    "Action: Make Dock Smaller".into()
                }
            }
            Self::SetTheme(t) => format!("Action: Switch Theme to {t:?}"),
            Self::StartCountdownMinutes(m) => format!("Action: Start {m} min Timer"),
            Self::TogglePomodoro => "Action: Start/Toggle Pomodoro".into(),
            Self::AddTodo(t) => format!("Action: Add To-Do \"{t}\""),
            Self::AddNote(n) => format!("Action: Save Note \"{n}\""),
            Self::EvaluateMath { result, .. } => {
                if (result - result.round()).abs() < 1e-9 {
                    format!("= {}", result.round() as i64)
                } else {
                    format!("= {result:.4}")
                }
            }
            Self::OpenSettings => "Action: Open BBTaskbar Settings".into(),
            Self::OpenTaskManager => "Action: Open Task Manager".into(),
            Self::LockPc => "Action: Lock PC".into(),
            Self::OpenRecycleBin => "Action: Open Recycle Bin".into(),
            Self::OpenOnScreenKeyboard => "Action: Toggle On-Screen Keyboard".into(),
            Self::WebSearch(q) => format!("Action: Search Web for \"{q}\""),
            Self::RunCommand(c) => format!("Action: Run \"{c}\""),
            Self::ToggleNightLight => "Action: Toggle Night Light".into(),
            Self::ToggleAlwaysOnTop => "Action: Toggle Always on Top".into(),
            Self::SnapWindow { left: true } => "Action: Snap Active Window Left".into(),
            Self::SnapWindow { left: false } => "Action: Snap Active Window Right".into(),
            Self::TakeScreenshot => "Action: Take Screenshot (Win+Shift+S)".into(),
            Self::PickScreenColor => "Action: Sample Screen Color (#HEX)".into(),
            Self::OpenPowerToys => "Action: Open Microsoft PowerToys".into(),
            Self::PowerToysFancyZones => "Action: PowerToys FancyZones Editor".into(),
            Self::PowerToysTextExtractor => "Action: PowerToys Text Extractor (OCR)".into(),
            Self::PowerToysScreenRuler => "Action: PowerToys Screen Ruler".into(),
        }
    }
}

/// Parses English & Turkish natural commands and math expressions (`= ...`).
pub fn parse_smart_command(input: &str) -> Option<SmartCommand> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }

    // Math evaluator (`= 12 * 4` or pure expression like `128 * 42`)
    let math_candidate = trimmed.strip_prefix('=').map(str::trim).unwrap_or(trimmed);
    if trimmed.starts_with('=')
        || (math_candidate
            .chars()
            .any(|c| matches!(c, '+' | '-' | '*' | '/'))
            && math_candidate.chars().all(|c| {
                c.is_ascii_digit() || matches!(c, '+' | '-' | '*' | '/' | '(' | ')' | '.' | ' ')
            }))
    {
        if let Some(val) = eval_math(math_candidate) {
            return Some(SmartCommand::EvaluateMath {
                expr: math_candidate.to_string(),
                result: val,
            });
        }
    }

    let low = trimmed.to_ascii_lowercase();

    if let Some(rest) = low
        .strip_prefix("volume ")
        .or_else(|| low.strip_prefix("vol "))
        .or_else(|| low.strip_prefix("ses "))
    {
        if let Ok(pct) = rest.trim().trim_end_matches('%').parse::<f32>() {
            return Some(SmartCommand::SetVolume((pct / 100.0).clamp(0.0, 1.0)));
        }
    }
    if matches!(low.as_str(), "mute" | "unmute" | "sessiz") {
        return Some(SmartCommand::ToggleMute);
    }

    if let Some(rest) = low
        .strip_prefix("brightness ")
        .or_else(|| low.strip_prefix("parlaklik "))
        .or_else(|| low.strip_prefix("parlaklık "))
    {
        if let Ok(pct) = rest.trim().trim_end_matches('%').parse::<u32>() {
            return Some(SmartCommand::SetBrightness(pct.min(100)));
        }
    }

    if low.contains("dock") {
        if low.contains("top")
            || low.contains("yukari")
            || low.contains("yukarı")
            || low.contains("üst")
        {
            return Some(SmartCommand::SetDockEdge(DockEdge::Top));
        }
        if low.contains("bottom")
            || low.contains("asagi")
            || low.contains("aşağı")
            || low.contains("alt")
        {
            return Some(SmartCommand::SetDockEdge(DockEdge::Bottom));
        }
        if low.contains("left") || low.contains("sol") {
            return Some(SmartCommand::SetDockEdge(DockEdge::Left));
        }
        if low.contains("right") || low.contains("sag") || low.contains("sağ") {
            return Some(SmartCommand::SetDockEdge(DockEdge::Right));
        }
        if low.contains("bigger")
            || low.contains("larger")
            || low.contains("buyut")
            || low.contains("büyüt")
        {
            return Some(SmartCommand::AdjustDockScale(0.15));
        }
        if low.contains("smaller") || low.contains("kucult") || low.contains("küçült") {
            return Some(SmartCommand::AdjustDockScale(-0.15));
        }
        if low.contains("compact") || low.contains("small") {
            return Some(SmartCommand::SetDockSize(DockSize::Compact));
        }
        if low.contains("large") {
            return Some(SmartCommand::SetDockSize(DockSize::Large));
        }
    }

    if matches!(
        low.as_str(),
        "dark" | "dark mode" | "theme dark" | "karanlik" | "karanlık" | "tema koyu"
    ) {
        return Some(SmartCommand::SetTheme(AppTheme::Dark));
    }
    if matches!(
        low.as_str(),
        "light"
            | "light mode"
            | "theme light"
            | "aydinlik"
            | "aydınlık"
            | "tema acik"
            | "tema açık"
    ) {
        return Some(SmartCommand::SetTheme(AppTheme::Light));
    }

    if let Some(rest) = low
        .strip_prefix("timer ")
        .or_else(|| low.strip_prefix("sayac "))
        .or_else(|| low.strip_prefix("sayaç "))
    {
        let num_str = rest
            .trim()
            .trim_end_matches('m')
            .trim_end_matches("min")
            .trim();
        if let Ok(mins) = num_str.parse::<u32>() {
            if mins > 0 {
                return Some(SmartCommand::StartCountdownMinutes(mins));
            }
        }
    }
    if matches!(
        low.as_str(),
        "night" | "night light" | "nightlight" | "gece" | "gece ışığı" | "gece isigi" | "gece modu"
    ) {
        return Some(SmartCommand::ToggleNightLight);
    }
    if matches!(low.as_str(), "pomodoro" | "focus" | "odak") {
        return Some(SmartCommand::TogglePomodoro);
    }

    if let Some(rest) = trimmed
        .strip_prefix("todo ")
        .or_else(|| trimmed.strip_prefix("TODO "))
        .or_else(|| trimmed.strip_prefix("yapılacak "))
    {
        return Some(SmartCommand::AddTodo(rest.trim().to_string()));
    }
    if let Some(rest) = trimmed
        .strip_prefix("note ")
        .or_else(|| trimmed.strip_prefix("not "))
    {
        return Some(SmartCommand::AddNote(rest.trim().to_string()));
    }
    if let Some(rest) = trimmed
        .strip_prefix("web:")
        .or_else(|| trimmed.strip_prefix("web "))
        .or_else(|| trimmed.strip_prefix("? "))
    {
        let q = rest.trim();
        if !q.is_empty() {
            return Some(SmartCommand::WebSearch(q.to_string()));
        }
    }
    if let Some(rest) = trimmed
        .strip_prefix("run:")
        .or_else(|| trimmed.strip_prefix("run "))
        .or_else(|| trimmed.strip_prefix("> "))
    {
        let c = rest.trim();
        if !c.is_empty() {
            return Some(SmartCommand::RunCommand(c.to_string()));
        }
    }

    match low.as_str() {
        "settings" | "ayarlar" => Some(SmartCommand::OpenSettings),
        "task manager" | "taskmgr" | "görev yöneticisi" => Some(SmartCommand::OpenTaskManager),
        "lock" | "kilitle" => Some(SmartCommand::LockPc),
        "recycle bin" | "trash" | "çöp" => Some(SmartCommand::OpenRecycleBin),
        "osk" | "keyboard" | "ekran klavyesi" => Some(SmartCommand::OpenOnScreenKeyboard),
        "pin" | "top" | "always on top" | "üstte" => Some(SmartCommand::ToggleAlwaysOnTop),
        "snap left" | "left" | "sola yasla" => Some(SmartCommand::SnapWindow { left: true }),
        "snap right" | "right" | "sağa yasla" | "saga yasla" => {
            Some(SmartCommand::SnapWindow { left: false })
        }
        "screenshot" | "snip" | "ss" | "ekran görüntüsü" | "ekran goruntusu" => {
            Some(SmartCommand::TakeScreenshot)
        }
        "color" | "eyedropper" | "picker" | "renk" | "hex" => Some(SmartCommand::PickScreenColor),
        "powertoys" | "pt" => Some(SmartCommand::OpenPowerToys),
        "fancyzones" | "zones" => Some(SmartCommand::PowerToysFancyZones),
        "ocr" | "text extractor" | "metin oku" => Some(SmartCommand::PowerToysTextExtractor),
        "ruler" | "screen ruler" | "cetvel" => Some(SmartCommand::PowerToysScreenRuler),
        _ => None,
    }
}

/// Safe recursive-descent arithmetic parser supporting `+`, `-`, `*`, `/`, parentheses.
pub fn eval_math(expr: &str) -> Option<f64> {
    let tokens: Vec<char> = expr.chars().filter(|c| !c.is_whitespace()).collect();
    if tokens.is_empty() {
        return None;
    }
    let mut pos = 0usize;
    let val = parse_expr(&tokens, &mut pos)?;
    if pos == tokens.len() && val.is_finite() {
        Some(val)
    } else {
        None
    }
}

fn parse_expr(t: &[char], pos: &mut usize) -> Option<f64> {
    let mut lhs = parse_term(t, pos)?;
    while *pos < t.len() && (t[*pos] == '+' || t[*pos] == '-') {
        let op = t[*pos];
        *pos += 1;
        let rhs = parse_term(t, pos)?;
        lhs = if op == '+' { lhs + rhs } else { lhs - rhs };
    }
    Some(lhs)
}

fn parse_term(t: &[char], pos: &mut usize) -> Option<f64> {
    let mut lhs = parse_factor(t, pos)?;
    while *pos < t.len() && (t[*pos] == '*' || t[*pos] == '/') {
        let op = t[*pos];
        *pos += 1;
        let rhs = parse_factor(t, pos)?;
        if op == '*' {
            lhs *= rhs;
        } else {
            if rhs.abs() < 1e-12 {
                return None;
            }
            lhs /= rhs;
        }
    }
    Some(lhs)
}

fn parse_factor(t: &[char], pos: &mut usize) -> Option<f64> {
    if *pos >= t.len() {
        return None;
    }
    if t[*pos] == '-' {
        *pos += 1;
        return Some(-parse_factor(t, pos)?);
    }
    if t[*pos] == '(' {
        *pos += 1;
        let v = parse_expr(t, pos)?;
        if *pos < t.len() && t[*pos] == ')' {
            *pos += 1;
            return Some(v);
        }
        return None;
    }
    let start = *pos;
    while *pos < t.len() && (t[*pos].is_ascii_digit() || t[*pos] == '.') {
        *pos += 1;
    }
    if *pos == start {
        return None;
    }
    let s: String = t[start..*pos].iter().collect();
    s.parse::<f64>().ok()
}
