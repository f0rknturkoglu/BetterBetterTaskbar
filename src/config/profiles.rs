use crate::config::settings::{AppSettings, DockProfile};

pub fn snapshot_profile(
    name: &str,
    settings: &AppSettings,
    hidden_apps: Vec<String>,
) -> DockProfile {
    DockProfile {
        name: name.to_string(),
        hidden_apps,
        widgets: settings.widgets.clone(),
        installed_widgets: settings.installed_widgets.clone(),
        widget_order: settings.widget_order.clone(),
        dock_item_order: settings.dock_item_order.clone(),
        dock_width_mode: Some(settings.dock_width_mode),
        dock_width_pixels: Some(settings.dock_width_pixels),
        dock_width_percent: Some(settings.dock_width_percent),
        theme: Some(settings.theme),
        theme_pack: settings.theme_pack.clone(),
        theme_application_icons: Some(settings.theme_application_icons),
        launcher_hotkey: Some(settings.launcher_hotkey),
        dock_hotkey: Some(settings.dock_hotkey),
        auto_hide: Some(settings.auto_hide),
        custom_launcher_hotkey: settings.custom_launcher_hotkey.clone(),
        custom_dock_hotkey: settings.custom_dock_hotkey.clone(),
    }
}

pub fn save_current_as_profile(settings: &mut AppSettings, name: &str, hidden_apps: Vec<String>) {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return;
    }
    let profile = snapshot_profile(trimmed, settings, hidden_apps);
    if let Some(existing) = settings
        .profiles
        .iter_mut()
        .find(|p| p.name.eq_ignore_ascii_case(trimmed))
    {
        *existing = profile;
    } else {
        settings.profiles.push(profile);
    }
    settings.active_profile = Some(trimmed.to_string());
}

pub fn apply_profile(settings: &mut AppSettings, name: &str) -> bool {
    let Some(profile) = settings
        .profiles
        .iter()
        .find(|p| p.name.eq_ignore_ascii_case(name))
        .cloned()
    else {
        return false;
    };

    settings.widgets = profile.widgets;
    if !profile.installed_widgets.is_empty() {
        settings.installed_widgets = profile.installed_widgets;
    }
    settings.widget_order = profile.widget_order;
    settings.dock_item_order = profile.dock_item_order;
    if let Some(m) = profile.dock_width_mode {
        settings.dock_width_mode = m;
    }
    if let Some(px) = profile.dock_width_pixels {
        settings.dock_width_pixels = px;
    }
    if let Some(pct) = profile.dock_width_percent {
        settings.dock_width_percent = pct;
    }
    if let Some(t) = profile.theme {
        settings.theme = t;
    }
    settings.theme_pack = profile.theme_pack;
    if let Some(ti) = profile.theme_application_icons {
        settings.theme_application_icons = ti;
    }
    if let Some(lh) = profile.launcher_hotkey {
        settings.launcher_hotkey = lh;
    }
    if let Some(dh) = profile.dock_hotkey {
        settings.dock_hotkey = dh;
    }
    if let Some(ah) = profile.auto_hide {
        settings.auto_hide = ah;
    }
    settings.custom_launcher_hotkey = profile.custom_launcher_hotkey;
    settings.custom_dock_hotkey = profile.custom_dock_hotkey;
    settings.active_profile = Some(profile.name);
    settings.validate();
    true
}

pub fn delete_profile(settings: &mut AppSettings, name: &str) -> bool {
    let before = settings.profiles.len();
    settings
        .profiles
        .retain(|p| !p.name.eq_ignore_ascii_case(name));
    if settings
        .active_profile
        .as_deref()
        .is_some_and(|a| a.eq_ignore_ascii_case(name))
    {
        settings.active_profile = None;
    }
    settings.profiles.len() != before
}
