use crate::config::{DockEdge, DockLayout};
use crate::platform::jumplist::{get_jump_list_entries, JumpListCategory};
use crate::platform::shell::{
    empty_recycle_bin, open_folder, open_recycle_bin, open_task_manager, open_windows_search,
};
use crate::platform::windows::{
    close_window, launch_app, launch_app_with_args, open_file_location, terminate_process_by_pid,
};
use std::path::Path;
use windows::core::HSTRING;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, PostMessageW, TrackPopupMenu,
    MF_SEPARATOR, MF_STRING, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTALIGN,
    TPM_TOPALIGN,
};

use super::*;

/// Context-menu items that map to `DockAction::SettingCommand` start at this id.
const CMD_BASE: usize = 1000;

unsafe fn cmd_item(
    menu: windows::Win32::UI::WindowsAndMessaging::HMENU,
    cmds: &mut Vec<String>,
    label: &str,
    cmd: &str,
    checked: bool,
) {
    use windows::Win32::UI::WindowsAndMessaging::MF_CHECKED;
    cmds.push(cmd.to_string());
    let flags = if checked {
        MF_STRING | MF_CHECKED
    } else {
        MF_STRING
    };
    let _ = AppendMenuW(
        menu,
        flags,
        CMD_BASE + cmds.len() - 1,
        &HSTRING::from(label),
    );
}

unsafe fn submenu(
    parent: windows::Win32::UI::WindowsAndMessaging::HMENU,
    label: &str,
) -> Option<windows::Win32::UI::WindowsAndMessaging::HMENU> {
    use windows::Win32::UI::WindowsAndMessaging::MF_POPUP;
    let sub = CreatePopupMenu().ok()?;
    let _ = AppendMenuW(
        parent,
        MF_STRING | MF_POPUP,
        sub.0 as usize,
        &HSTRING::from(label),
    );
    Some(sub)
}

/// Dock-wide options: placement, size, behaviour, appearance and widgets.
unsafe fn append_dock_items(
    menu: windows::Win32::UI::WindowsAndMessaging::HMENU,
    st: &DockState,
    cmds: &mut Vec<String>,
) {
    use crate::config::{AppTheme, AutoHideMode, DockSize, DockWidthMode};
    let s = &st.settings;
    let night = crate::hardware::quick_settings::is_night_light_enabled();
    cmd_item(
        menu,
        cmds,
        st.loc.get_or("NightLight", "Night light"),
        "night_light:toggle",
        night,
    );
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
    if let Some(m) = submenu(menu, st.loc.get_or("Position", "Position")) {
        for (label, e) in [
            (st.loc.get_or("EdgeBottom", "Bottom"), DockEdge::Bottom),
            (st.loc.get_or("EdgeTop", "Top"), DockEdge::Top),
            (st.loc.get_or("EdgeLeft", "Left"), DockEdge::Left),
            (st.loc.get_or("EdgeRight", "Right"), DockEdge::Right),
        ] {
            cmd_item(m, cmds, label, &format!("edge:{e:?}"), s.edge == e);
        }
    }
    if let Some(m) = submenu(menu, st.loc.get_or("Layout", "Layout")) {
        for (label, l) in [
            (
                st.loc.get_or("LayoutFloating", "Floating"),
                DockLayout::Floating,
            ),
            (
                st.loc.get_or("LayoutSplit", "Split (apps | widgets)"),
                DockLayout::Split,
            ),
            (
                st.loc.get_or("LayoutFull", "Full width"),
                DockLayout::FullWidth,
            ),
        ] {
            cmd_item(m, cmds, label, &format!("layout:{l:?}"), s.layout == l);
        }
    }
    if let Some(m) = submenu(menu, st.loc.get_or("Size", "Size")) {
        for (label, z) in [
            (st.loc.get_or("SizeSmall", "Small"), DockSize::Compact),
            (st.loc.get_or("SizeMedium", "Medium"), DockSize::Medium),
            (st.loc.get_or("SizeLarge", "Large"), DockSize::Large),
        ] {
            cmd_item(m, cmds, label, &format!("size:{z:?}"), s.size == z);
        }
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
        cmd_item(
            m,
            cmds,
            st.loc.get_or("WidthAuto", "Fit content (auto width)"),
            "width:Auto",
            s.dock_width_mode == DockWidthMode::Auto,
        );
        cmd_item(
            m,
            cmds,
            st.loc.get_or("WidthFill", "Fill screen width"),
            "width:Fill",
            s.dock_width_mode == DockWidthMode::Fill,
        );
    }
    if let Some(m) = submenu(menu, st.loc.get_or("AutoHide", "Auto-hide")) {
        for (label, a) in [
            (st.loc.get_or("HideNever", "Never"), AutoHideMode::Disabled),
            (
                st.loc.get_or("HideSmart", "When a window overlaps"),
                AutoHideMode::Smart,
            ),
            (st.loc.get_or("HideAlways", "Always"), AutoHideMode::Always),
        ] {
            cmd_item(m, cmds, label, &format!("autohide:{a:?}"), s.auto_hide == a);
        }
    }
    if let Some(m) = submenu(menu, st.loc.get_or("Appearance", "Appearance")) {
        for (label, t) in [
            (
                st.loc.get_or("ThemeSystem", "Follow Windows theme"),
                AppTheme::System,
            ),
            (st.loc.get_or("ThemeLight", "Light"), AppTheme::Light),
            (st.loc.get_or("ThemeDark", "Dark"), AppTheme::Dark),
        ] {
            cmd_item(m, cmds, label, &format!("theme:{t:?}"), s.theme == t);
        }
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
        for (label, bg) in [
            (
                st.loc.get_or("SurfaceGlass", "Glass"),
                crate::config::SurfaceBackground::Glass,
            ),
            (
                st.loc.get_or("SurfaceSolid", "Solid"),
                crate::config::SurfaceBackground::Solid,
            ),
            (
                st.loc.get_or("SurfaceClear", "Transparent (Clear)"),
                crate::config::SurfaceBackground::None,
            ),
            (
                st.loc.get_or("SurfaceLiquidGlass", "Liquid Glass (GPU)"),
                crate::config::SurfaceBackground::LiquidGlass,
            ),
        ] {
            cmd_item(
                m,
                cmds,
                label,
                &format!("dock_bg:{bg:?}"),
                s.dock_surface.background == bg,
            );
        }
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
        cmd_item(
            m,
            cmds,
            st.loc.get_or("MagnifyIcons", "Magnify icons on hover"),
            "toggle:magnification",
            s.magnification_enabled,
        );
        cmd_item(
            m,
            cmds,
            st.loc.get_or("HighlightIcons", "Highlight behind icons"),
            "toggle:icon_highlight",
            s.icon_highlight,
        );
        cmd_item(
            m,
            cmds,
            st.loc.get_or("ShowBin", "Show recycle bin"),
            "toggle:recycle_bin",
            s.show_recycle_bin,
        );
        cmd_item(
            m,
            cmds,
            st.loc.get_or("ShowSearch", "Show search button"),
            "toggle:search_button",
            s.show_search_button,
        );
        cmd_item(
            m,
            cmds,
            st.loc.get_or("ShowTaskView", "Show task view button"),
            "toggle:task_view_button",
            s.show_task_view_button,
        );
        cmd_item(
            m,
            cmds,
            st.loc.get_or("ShowQuickSettings", "Show Quick Settings"),
            "toggle:quick_settings_button",
            s.show_quick_settings_button,
        );
    }
    if let Some(m) = submenu(menu, st.loc.get_or("Widgets", "Widgets")) {
        let mut cats: Vec<&str> = Vec::new();
        for d in crate::widgets::WIDGET_CATALOG {
            let c = d.category.label();
            if !cats.contains(&c) {
                cats.push(c);
            }
        }
        for c in cats {
            if let Some(cm) = submenu(m, st.loc.get_or(c, c)) {
                for d in crate::widgets::WIDGET_CATALOG
                    .iter()
                    .filter(|d| d.category.label() == c)
                {
                    let on = s.widgets.iter().any(|w| w == d.id);
                    cmd_item(
                        cm,
                        cmds,
                        st.loc.get(d.label_key),
                        &format!("{}:{}", widget_toggle_cmd(st), d.id),
                        on,
                    );
                }
            }
        }
    }
}

/// The top bar keeps its own widget list: its menus must add to and remove from
/// that list, not the bottom dock's.
fn widget_toggle_cmd(st: &DockState) -> &'static str {
    if st.role == BarRole::TopStatusBar {
        "tb_widget_toggle"
    } else {
        "widget_toggle"
    }
}

unsafe fn append_dock_submenu(
    menu: windows::Win32::UI::WindowsAndMessaging::HMENU,
    st: &DockState,
    cmds: &mut Vec<String>,
) {
    if let Some(m) = submenu(menu, st.loc.get_or("Dock", "Dock")) {
        append_dock_items(m, st, cmds);
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
        cmd_item(
            m,
            cmds,
            st.loc.get_or("AllSettings", "All settings…"),
            "settings:General",
            false,
        );
    }
}

pub(super) unsafe fn handle_right_click(hwnd: HWND, st: &mut DockState, px: f32, py: f32) {
    let vertical = st.geometry.is_vertical;
    let slot = st
        .slots
        .iter()
        .find(|s| s.rect.contains(px, py))
        .cloned()
        .or_else(|| {
            // The few pixels between icons belong to the nearest icon, not to the dock.
            let dist = |a: f32, lo: f32, hi: f32| {
                if a < lo {
                    lo - a
                } else if a > hi {
                    a - hi
                } else {
                    0.0
                }
            };
            st.slots
                .iter()
                .filter(|s| {
                    matches!(
                        s.kind,
                        SlotKind::App { .. }
                            | SlotKind::Stack { .. }
                            | SlotKind::Widget { .. }
                            | SlotKind::TrayPin { .. }
                    )
                })
                .filter(|s| {
                    if vertical {
                        px >= s.rect.x && px <= s.rect.right()
                    } else {
                        py >= s.rect.y - 6.0 && py <= s.rect.bottom() + 6.0
                    }
                })
                .map(|s| {
                    let d = if vertical {
                        dist(py, s.rect.y, s.rect.bottom())
                    } else {
                        dist(px, s.rect.x, s.rect.right())
                    };
                    (d, s)
                })
                .filter(|(d, _)| *d <= 10.0)
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, s)| s.clone())
        });
    let Ok(menu) = CreatePopupMenu() else {
        return;
    };

    enum MenuCmd {
        OpenSettings = 1,
        Search = 2,
        TaskMgr = 3,
        ImportPins = 4,
        Quit = 5,
        LaunchApp = 10,
        PinApp = 11,
        UnpinApp = 12,
        CloseApp = 13,
        OpenLocation = 14,
        EndTask = 15,
        AlwaysOnTop = 16,
        SnapLeft = 17,
        SnapRight = 18,
        MoveNextMon = 19,
        ToggleAppMute = 25,
        OpenStack = 20,
        RemoveStack = 21,
        OpenBin = 30,
        EmptyBin = 31,
        TrayOpen = 40,
        TrayMenu = 41,
        TrayUnpin = 42,
        TrayKill = 43,
        JumpBase = 100,
    }

    let mut jump_targets: Vec<(String, String)> = Vec::new();
    let mut cmds: Vec<String> = Vec::new();
    match slot.as_ref().map(|s| &s.kind) {
        Some(SlotKind::App {
            exe_path,
            is_pinned,
            running,
            audio_pid,
            audio_muted,
            ..
        }) => {
            // Header with the app's name so this reads as the app's menu.
            let name = Path::new(exe_path)
                .file_stem()
                .and_then(|s| s.to_str())
                .map(|s| {
                    let mut c = s.chars();
                    c.next()
                        .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
                        .unwrap_or_default()
                })
                .unwrap_or_default();
            if !name.is_empty() {
                let _ = AppendMenuW(
                    menu,
                    MF_STRING | windows::Win32::UI::WindowsAndMessaging::MF_DISABLED,
                    0,
                    &HSTRING::from(name.as_str()),
                );
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            }
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                MenuCmd::LaunchApp as usize,
                &HSTRING::from(st.loc.get_or("LaunchNew", "Launch New Instance")),
            );
            if *is_pinned {
                let _ = AppendMenuW(
                    menu,
                    MF_STRING,
                    MenuCmd::UnpinApp as usize,
                    &HSTRING::from(st.loc.get_or("UnpinFromDock", "Unpin from Dock")),
                );
            } else {
                let _ = AppendMenuW(
                    menu,
                    MF_STRING,
                    MenuCmd::PinApp as usize,
                    &HSTRING::from(st.loc.get_or("PinToDock", "Pin to Dock")),
                );
            }
            let exe_name = Path::new(exe_path)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("");
            let jumps = get_jump_list_entries(exe_name, 8);
            if !jumps.is_empty() {
                for (cat, hdr_key, hdr_fb) in [
                    (JumpListCategory::Pinned, "JumpPinned", "Pinned"),
                    (JumpListCategory::Recent, "JumpRecent", "Recent"),
                    (JumpListCategory::Task, "JumpTasks", "Tasks"),
                ] {
                    let items: Vec<_> = jumps.iter().filter(|j| j.category == cat).collect();
                    if items.is_empty() {
                        continue;
                    }
                    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
                    let _ = AppendMenuW(
                        menu,
                        MF_STRING | windows::Win32::UI::WindowsAndMessaging::MF_DISABLED,
                        0,
                        &HSTRING::from(st.loc.get_or(hdr_key, hdr_fb)),
                    );
                    for j in items {
                        let idx = jump_targets.len();
                        jump_targets.push((j.target_path.clone(), j.arguments.clone()));
                        let _ = AppendMenuW(
                            menu,
                            MF_STRING,
                            MenuCmd::JumpBase as usize + idx,
                            &HSTRING::from(j.title.as_str()),
                        );
                    }
                }
            }
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                MenuCmd::OpenLocation as usize,
                &HSTRING::from(st.loc.get_or("OpenLocation", "Open File Location")),
            );
            if let Some(grp) = running {
                use windows::Win32::UI::WindowsAndMessaging::MF_CHECKED;
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
                let top_flags = if grp.has_topmost {
                    MF_STRING | MF_CHECKED
                } else {
                    MF_STRING
                };
                let _ = AppendMenuW(
                    menu,
                    top_flags,
                    MenuCmd::AlwaysOnTop as usize,
                    &HSTRING::from(st.loc.get_or("AlwaysOnTop", "Always on Top")),
                );
                let _ = AppendMenuW(
                    menu,
                    MF_STRING,
                    MenuCmd::SnapLeft as usize,
                    &HSTRING::from(st.loc.get_or("SnapLeft", "Snap Window Left")),
                );
                let _ = AppendMenuW(
                    menu,
                    MF_STRING,
                    MenuCmd::SnapRight as usize,
                    &HSTRING::from(st.loc.get_or("SnapRight", "Snap Window Right")),
                );
                let _ = AppendMenuW(
                    menu,
                    MF_STRING,
                    MenuCmd::MoveNextMon as usize,
                    &HSTRING::from(st.loc.get_or("MoveNextMonitor", "Move to Next Monitor")),
                );
                if audio_pid.is_some() {
                    let mute_label = if *audio_muted {
                        st.loc.get_or("UnmuteApp", "Unmute App")
                    } else {
                        st.loc.get_or("MuteApp", "Mute App")
                    };
                    let _ = AppendMenuW(
                        menu,
                        MF_STRING,
                        MenuCmd::ToggleAppMute as usize,
                        &HSTRING::from(mute_label),
                    );
                }
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
                let _ = AppendMenuW(
                    menu,
                    MF_STRING,
                    MenuCmd::CloseApp as usize,
                    &HSTRING::from(st.loc.get_or("CloseWindows", "Close Window(s)")),
                );
                let _ = AppendMenuW(
                    menu,
                    MF_STRING,
                    MenuCmd::EndTask as usize,
                    &HSTRING::from(st.loc.get_or("EndTask", "End Task (Force)")),
                );
            }
        }
        Some(SlotKind::Stack { .. }) => {
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                MenuCmd::OpenStack as usize,
                &HSTRING::from(st.loc.get_or("OpenFolder", "Open Folder")),
            );
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                MenuCmd::RemoveStack as usize,
                &HSTRING::from(st.loc.get_or("RemoveStack", "Remove Stack")),
            );
        }
        Some(SlotKind::RecycleBin { .. }) => {
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                MenuCmd::OpenBin as usize,
                &HSTRING::from(st.loc.get_or("OpenBin", "Open Recycle Bin")),
            );
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                MenuCmd::EmptyBin as usize,
                &HSTRING::from(st.loc.get_or("EmptyBin", "Empty Recycle Bin")),
            );
        }
        Some(SlotKind::TrayPin { item }) => {
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                MenuCmd::TrayOpen as usize,
                &HSTRING::from(format!("Open {}", item.title).as_str()),
            );
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                MenuCmd::TrayUnpin as usize,
                &HSTRING::from("Unpin from Dock"),
            );
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                MenuCmd::TrayMenu as usize,
                &HSTRING::from("Show Tray Context Menu"),
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                MenuCmd::TrayKill as usize,
                &HSTRING::from("End Process"),
            );
        }
        Some(SlotKind::QuickSettingsCluster { .. }) => {
            cmd_item(
                menu,
                &mut cmds,
                "Wi-Fi & Network",
                "open:ms-settings:network-wifi",
                false,
            );
            cmd_item(
                menu,
                &mut cmds,
                "Bluetooth & devices",
                "open:ms-settings:bluetooth",
                false,
            );
            cmd_item(
                menu,
                &mut cmds,
                "Sound settings",
                "open:ms-settings:sound",
                false,
            );
            cmd_item(
                menu,
                &mut cmds,
                "Display settings",
                "open:ms-settings:display",
                false,
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            cmd_item(
                menu,
                &mut cmds,
                "Show Quick Settings",
                "toggle:quick_settings_button",
                st.settings.show_quick_settings_button,
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            append_dock_submenu(menu, st, &mut cmds);
        }
        Some(SlotKind::Widget { id, visual, .. }) => {
            let wid = slot
                .as_ref()
                .and_then(|s| s.key.strip_prefix("widget:"))
                .unwrap_or(id)
                .to_string();
            if id == "Media" {
                cmd_item(menu, &mut cmds, "Open player", "media:activate", false);
                cmd_item(menu, &mut cmds, "Media controls…", "media:flyout", false);
                cmd_item(
                    menu,
                    &mut cmds,
                    "Switch media session (Next)",
                    "media:next_session",
                    false,
                );
                cmd_item(
                    menu,
                    &mut cmds,
                    "Prefer playing media automatically",
                    "media:toggle_prefer_playing",
                    st.settings.prefer_playing_media_session,
                );
                if !st.settings.pinned_session_id.is_empty() {
                    cmd_item(
                        menu,
                        &mut cmds,
                        st.loc.get_or("MediaUnpinSession", "Unpin Media Player"),
                        "media:unpin_session",
                        false,
                    );
                }
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            } else if id == "Audio" {
                let (muted, mic_muted) = match visual {
                    WidgetVisual::Audio {
                        muted, mic_muted, ..
                    } => (*muted, *mic_muted),
                    _ => (false, false),
                };
                cmd_item(menu, &mut cmds, "Mute / Unmute", "audio:toggle_mute", muted);
                cmd_item(
                    menu,
                    &mut cmds,
                    "Mute / Unmute microphone",
                    "mic:toggle",
                    mic_muted,
                );
                cmd_item(
                    menu,
                    &mut cmds,
                    "Volume mixer & Bluetooth…",
                    "audio:flyout",
                    false,
                );
                if let Some(vm) = submenu(menu, "Volume Presets") {
                    for pct in [25, 50, 75, 100] {
                        cmd_item(
                            vm,
                            &mut cmds,
                            &format!("{pct}%"),
                            &format!("volume_set:{pct}"),
                            false,
                        );
                    }
                }
                cmd_item(
                    menu,
                    &mut cmds,
                    "Bluetooth & devices",
                    "open:ms-settings:bluetooth",
                    false,
                );
                cmd_item(
                    menu,
                    &mut cmds,
                    "Sound settings",
                    "open:ms-settings:sound",
                    false,
                );
                cmd_item(
                    menu,
                    &mut cmds,
                    "App volume & devices",
                    "open:ms-settings:apps-volume",
                    false,
                );
                cmd_item(
                    menu,
                    &mut cmds,
                    "Classic volume mixer",
                    "run:sndvol.exe",
                    false,
                );
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            } else if id == "Microphone" {
                let muted = matches!(visual, WidgetVisual::Microphone { muted: true, .. });
                cmd_item(
                    menu,
                    &mut cmds,
                    "Mute / Unmute microphone",
                    "mic:toggle",
                    muted,
                );
                cmd_item(
                    menu,
                    &mut cmds,
                    "Sound input settings",
                    "open:ms-settings:sound",
                    false,
                );
                cmd_item(
                    menu,
                    &mut cmds,
                    "Microphone privacy",
                    "open:ms-settings:privacy-microphone",
                    false,
                );
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            } else if id == "QuickSettings" {
                let night = matches!(
                    visual,
                    WidgetVisual::QuickSettings {
                        night_light_on: true,
                        ..
                    }
                );
                let aud_muted = matches!(
                    visual,
                    WidgetVisual::QuickSettings {
                        master_muted: true,
                        ..
                    }
                );
                cmd_item(menu, &mut cmds, "Night Light", "night_light:toggle", night);
                cmd_item(
                    menu,
                    &mut cmds,
                    "Do Not Disturb",
                    "qs_dnd",
                    st.settings.focus_mode_enabled,
                );
                cmd_item(
                    menu,
                    &mut cmds,
                    "Mute / Unmute audio",
                    "audio:toggle_mute",
                    aud_muted,
                );
                cmd_item(
                    menu,
                    &mut cmds,
                    "Wi-Fi settings",
                    "open:ms-settings:network-wifi",
                    false,
                );
                cmd_item(
                    menu,
                    &mut cmds,
                    "Bluetooth settings",
                    "open:ms-settings:bluetooth",
                    false,
                );
                cmd_item(
                    menu,
                    &mut cmds,
                    "Sound settings",
                    "open:ms-settings:sound",
                    false,
                );
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            } else if id == "NightLight" {
                let enabled = matches!(visual, WidgetVisual::NightLight { enabled: true, .. });
                cmd_item(
                    menu,
                    &mut cmds,
                    "Toggle Night Light",
                    "night_light:toggle",
                    enabled,
                );
                cmd_item(
                    menu,
                    &mut cmds,
                    "Night Light settings…",
                    "open:ms-settings:nightlight",
                    false,
                );
                cmd_item(
                    menu,
                    &mut cmds,
                    "Display settings",
                    "open:ms-settings:display",
                    false,
                );
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            } else if id == "DoNotDisturb" {
                cmd_item(
                    menu,
                    &mut cmds,
                    "Do Not Disturb",
                    "qs_dnd",
                    st.settings.focus_mode_enabled,
                );
                cmd_item(
                    menu,
                    &mut cmds,
                    "Focus assist settings…",
                    "open:ms-settings:quiethours",
                    false,
                );
                cmd_item(
                    menu,
                    &mut cmds,
                    "Notification settings",
                    "open:ms-settings:notifications",
                    false,
                );
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            } else if id == "KeyboardLayout" {
                for l in crate::hardware::stats::list_keyboard_layouts() {
                    cmd_item(
                        menu,
                        &mut cmds,
                        &format!("{} — {}", l.code, l.name),
                        &format!("kbd:set:{}", l.hkl),
                        l.active,
                    );
                }
                cmd_item(menu, &mut cmds, "Next layout", "kbd:next", false);
                cmd_item(
                    menu,
                    &mut cmds,
                    "Language & keyboard settings",
                    "open:ms-settings:regionlanguage",
                    false,
                );
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            } else if id == "Focus" {
                cmd_item(menu, &mut cmds, "Start / Pause", "focus:toggle", false);
                cmd_item(menu, &mut cmds, "Skip to next phase", "focus:skip", false);
                cmd_item(menu, &mut cmds, "Reset session", "focus:reset", false);
                if let Some(pm) = submenu(menu, "Focus Presets") {
                    for (lbl, cmd) in [
                        ("15 / 3 min (Quick sprint)", "focus:preset:15:3"),
                        ("25 / 5 min (Classic)", "focus:preset:25:5"),
                        ("45 / 10 min (Deep work)", "focus:preset:45:10"),
                        ("50 / 10 min (Extended)", "focus:preset:50:10"),
                    ] {
                        cmd_item(pm, &mut cmds, lbl, cmd, false);
                    }
                }
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            } else if id == "ScreenTime" {
                cmd_item(
                    menu,
                    &mut cmds,
                    "Reset today's screen time",
                    "st:reset",
                    false,
                );
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            } else if id == "Todos" {
                cmd_item(
                    menu,
                    &mut cmds,
                    "Clear completed tasks",
                    "todo_clear_done",
                    false,
                );
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            } else if id == "Notes" {
                cmd_item(
                    menu,
                    &mut cmds,
                    "Copy latest note",
                    "note_copy_latest",
                    false,
                );
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            } else if id == "Calendar" {
                cmd_item(
                    menu,
                    &mut cmds,
                    "Refresh calendar feeds",
                    "cal:refresh",
                    false,
                );
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            } else if id == "RecentFiles" {
                cmd_item(
                    menu,
                    &mut cmds,
                    "Open Recent Files folder",
                    "rf:folder",
                    false,
                );
                cmd_item(
                    menu,
                    &mut cmds,
                    "Open File Explorer",
                    "run:explorer.exe",
                    false,
                );
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            } else if id == "ActiveWindow" {
                cmd_item(menu, &mut cmds, "Maximize / Restore", "aw:maximize", false);
                cmd_item(menu, &mut cmds, "Snap Left", "aw:snap_left", false);
                cmd_item(menu, &mut cmds, "Snap Right", "aw:snap_right", false);
                cmd_item(
                    menu,
                    &mut cmds,
                    "Move to Next Monitor",
                    "aw:next_mon",
                    false,
                );
                cmd_item(menu, &mut cmds, "Toggle Always on Top", "aw:topmost", false);
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            } else if id == "ClipboardQuick" {
                cmd_item(
                    menu,
                    &mut cmds,
                    "Open Clipboard History (Win+V)",
                    "clip:history",
                    false,
                );
                cmd_item(menu, &mut cmds, "Clear clipboard", "clip:clear", false);
                cmd_item(
                    menu,
                    &mut cmds,
                    "Clipboard settings",
                    "open:ms-settings:clipboard",
                    false,
                );
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            } else if id == "Screenshot" {
                cmd_item(
                    menu,
                    &mut cmds,
                    "Capture region (Win+Shift+S)",
                    "snip:region",
                    false,
                );
                cmd_item(menu, &mut cmds, "Open Snipping Tool", "snip:app", false);
                cmd_item(
                    menu,
                    &mut cmds,
                    "Open Screenshots folder",
                    "snip:folder",
                    false,
                );
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            } else if id == "PowerToys" {
                cmd_item(menu, &mut cmds, "FancyZones", "pt:fancyzones", false);
                cmd_item(menu, &mut cmds, "Color Picker", "pt:colorpicker", false);
                cmd_item(menu, &mut cmds, "Text Extractor (OCR)", "pt:ocr", false);
                cmd_item(menu, &mut cmds, "Screen Ruler", "pt:ruler", false);
                cmd_item(menu, &mut cmds, "Always on Top", "pt:alwaysontop", false);
                cmd_item(
                    menu,
                    &mut cmds,
                    "Always Awake",
                    "pt:awake",
                    crate::platform::powertoys::is_always_awake_enabled(),
                );
                cmd_item(menu, &mut cmds, "Workspaces", "pt:workspaces", false);
                cmd_item(menu, &mut cmds, "Open PowerToys", "pt:settings", false);
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            } else if id == "Crypto" {
                cmd_item(menu, &mut cmds, "Refresh prices", "mkt:refresh", false);
                cmd_item(
                    menu,
                    &mut cmds,
                    "Open Binance Markets",
                    "open:https://www.binance.com/en/markets",
                    false,
                );
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            } else if id == "Currency" {
                cmd_item(menu, &mut cmds, "Swap currencies (⇄)", "fx:swap", false);
                cmd_item(
                    menu,
                    &mut cmds,
                    "Refresh exchange rate",
                    "mkt:refresh",
                    false,
                );
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            } else if id == "GitHubActivity" {
                cmd_item(
                    menu,
                    &mut cmds,
                    "Refresh GitHub activity",
                    "mkt:refresh",
                    false,
                );
                cmd_item(menu, &mut cmds, "Open GitHub profile", "gh:profile", false);
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            } else if id == "ColorPicker" {
                cmd_item(
                    menu,
                    &mut cmds,
                    "Pick color now (2s cursor sample)",
                    "cp:sample_2s",
                    false,
                );
                cmd_item(
                    menu,
                    &mut cmds,
                    "Open PowerToys Color Picker",
                    "pt:colorpicker",
                    false,
                );
                cmd_item(
                    menu,
                    &mut cmds,
                    "Recent picked colors…",
                    "cp:open_popover",
                    false,
                );
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            } else if id == "CustomScript" {
                cmd_item(menu, &mut cmds, "Run script now", "cs:run", false);
                cmd_item(menu, &mut cmds, "Copy output", "cs:copy_output", false);
                cmd_item(
                    menu,
                    &mut cmds,
                    "Copy AI widget prompt",
                    "cs:copy_prompt",
                    false,
                );
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            } else if id == "Stopwatch" {
                cmd_item(menu, &mut cmds, "Start / Pause", "sw:toggle", false);
                cmd_item(menu, &mut cmds, "Record lap", "sw:lap", false);
                cmd_item(menu, &mut cmds, "Reset", "sw:reset", false);
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            } else if id == "Countdown" {
                cmd_item(menu, &mut cmds, "Start / Pause", "cd:toggle", false);
                cmd_item(menu, &mut cmds, "Reset", "cd:reset", false);
                if let Some(pm) = submenu(menu, "Presets") {
                    for (lbl, secs) in [
                        ("1 min", 60),
                        ("3 min", 180),
                        ("5 min", 300),
                        ("10 min", 600),
                        ("15 min", 900),
                        ("25 min", 1500),
                        ("30 min", 1800),
                        ("1 hour", 3600),
                    ] {
                        cmd_item(pm, &mut cmds, lbl, &format!("cd:set:{secs}"), false);
                    }
                }
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            } else if id == "TopCpu" || id == "TopRam" || id == "SystemStats" {
                cmd_item(menu, &mut cmds, "Open Task Manager", "sys:taskmgr", false);
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            } else if id == "Brightness" {
                if let Some(pm) = submenu(menu, "Brightness Presets") {
                    for pct in [25, 50, 75, 100] {
                        cmd_item(
                            pm,
                            &mut cmds,
                            &format!("{pct}%"),
                            &format!("brightness_set:{pct}"),
                            false,
                        );
                    }
                }
                cmd_item(
                    menu,
                    &mut cmds,
                    "Display settings",
                    "open:ms-settings:display",
                    false,
                );
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            } else if id == "NetSpeed" {
                cmd_item(
                    menu,
                    &mut cmds,
                    "Network & Internet settings",
                    "open:ms-settings:network-status",
                    false,
                );
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            } else if id == "Battery" {
                cmd_item(
                    menu,
                    &mut cmds,
                    "Power & battery settings",
                    "open:ms-settings:powersleep",
                    false,
                );
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            } else if id == "UsbEject" {
                cmd_item(menu, &mut cmds, "Refresh drives", "usb:refresh", false);
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            } else if id == "OnScreenKeyboard" {
                cmd_item(
                    menu,
                    &mut cmds,
                    "Toggle On-Screen Keyboard",
                    "osk:toggle",
                    crate::platform::shell::is_on_screen_keyboard_open(),
                );
                cmd_item(menu, &mut cmds, "Open Touch Keyboard", "osk:tabtip", false);
                cmd_item(
                    menu,
                    &mut cmds,
                    "Keyboard accessibility",
                    "open:ms-settings:easeofaccess-keyboard",
                    false,
                );
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            } else if id == "Notifications" {
                cmd_item(
                    menu,
                    &mut cmds,
                    "Open Notification Center",
                    "notif:open",
                    false,
                );
                cmd_item(
                    menu,
                    &mut cmds,
                    "Do Not Disturb",
                    "qs_dnd",
                    st.settings.focus_mode_enabled,
                );
                cmd_item(
                    menu,
                    &mut cmds,
                    "Notification settings",
                    "open:ms-settings:notifications",
                    false,
                );
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            } else if id == "VirtualDesktops" {
                cmd_item(menu, &mut cmds, "Previous desktop", "vd:prev", false);
                cmd_item(menu, &mut cmds, "Next desktop", "vd:next", false);
                cmd_item(menu, &mut cmds, "New desktop", "vd:new", false);
                cmd_item(menu, &mut cmds, "Task View", "vd:taskview", false);
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            } else if id == "PowerMenu" {
                cmd_item(menu, &mut cmds, "Lock PC", "pwr:lock", false);
                cmd_item(menu, &mut cmds, "Sleep", "pwr:sleep", false);
                cmd_item(menu, &mut cmds, "Task Manager", "sys:taskmgr", false);
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            } else if id == "AiLimits" || id.starts_with("AiUsage") {
                cmd_item(menu, &mut cmds, "Refresh quotas now", "ai:refresh", false);
                if let Some(rm) = submenu(menu, "Ring mode") {
                    use crate::config::AiUsageRing;
                    let cur = st.settings.ai_usage_ring;
                    cmd_item(
                        rm,
                        &mut cmds,
                        "Highest (5h / 7d)",
                        "ai:ring:Highest",
                        cur == AiUsageRing::Highest,
                    );
                    cmd_item(
                        rm,
                        &mut cmds,
                        "Session (5h)",
                        "ai:ring:Session",
                        cur == AiUsageRing::Session,
                    );
                    cmd_item(
                        rm,
                        &mut cmds,
                        "Weekly (7d)",
                        "ai:ring:Weekly",
                        cur == AiUsageRing::Weekly,
                    );
                }
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            }
            let small = st
                .settings
                .widget_sizes
                .get(&wid)
                .is_some_and(|v| v == "small");
            if let Some(m) = submenu(menu, "Size") {
                cmd_item(
                    m,
                    &mut cmds,
                    "Small (icon only)",
                    &format!("widget_size:{wid}:small"),
                    small,
                );
                cmd_item(
                    m,
                    &mut cmds,
                    "Medium",
                    &format!("widget_size:{wid}:medium"),
                    !small,
                );
            }
            cmd_item(
                menu,
                &mut cmds,
                "Widget settings…",
                "settings:Widgets",
                false,
            );
            cmd_item(
                menu,
                &mut cmds,
                "Remove widget",
                &format!("{}:{wid}", widget_toggle_cmd(st)),
                false,
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            append_dock_submenu(menu, st, &mut cmds);
        }
        _ => {
            append_dock_items(menu, st, &mut cmds);
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                MenuCmd::OpenSettings as usize,
                &HSTRING::from(st.loc.get_or("OpenSettings", "BBTaskbar Settings")),
            );
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                MenuCmd::Search as usize,
                &HSTRING::from(st.loc.get_or("WindowsSearch", "Windows Search")),
            );
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                MenuCmd::TaskMgr as usize,
                &HSTRING::from(st.loc.get_or("TaskManager", "Task Manager")),
            );
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                MenuCmd::ImportPins as usize,
                &HSTRING::from(st.loc.get_or("ImportPins", "Import Windows Taskbar Pins")),
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                MenuCmd::Quit as usize,
                &HSTRING::from(
                    st.loc
                        .get_or("RestoreNativeTaskbar", "Restore Native Taskbar & Quit"),
                ),
            );
        }
    }

    if matches!(
        slot.as_ref().map(|s| &s.kind),
        Some(SlotKind::Stack { .. })
            | Some(SlotKind::RecycleBin { .. })
            | Some(SlotKind::TrayPin { .. })
    ) {
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        append_dock_submenu(menu, st, &mut cmds);
    }

    // Anchor the menu to the dock's outer edge instead of the cursor: opened at the
    // cursor it started inside the bar, and the topmost dock covered its lower part.
    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);
    let bar = st.geometry.bar_rect.scaled(st.scale);
    let gap = (6.0 * st.scale).round() as i32;
    let (mx, my, vflags) = match st.settings.edge {
        DockEdge::Bottom => (pt.x, bar.y as i32 - gap, TPM_BOTTOMALIGN),
        DockEdge::Top => (pt.x, bar.bottom() as i32 + gap, TPM_TOPALIGN),
        DockEdge::Left => (bar.right() as i32 + gap, pt.y, TPM_TOPALIGN),
        DockEdge::Right => (bar.x as i32 - gap, pt.y, TPM_TOPALIGN),
    };
    let hflags = if st.settings.edge == DockEdge::Right {
        TPM_RIGHTALIGN
    } else {
        TPM_LEFTALIGN
    };
    // A popup menu only dismisses on outside clicks when its owner is foreground.
    crate::ui::window_base::force_foreground(hwnd);
    let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | hflags | vflags, mx, my, 0, hwnd, None);
    let _ = DestroyMenu(menu);

    let id = cmd.0 as usize;
    if id == 0 {
        return;
    }
    let _ = PostMessageW(hwnd, 0, WPARAM(0), LPARAM(0)); // WM_NULL
    if id >= CMD_BASE {
        if let Some(c) = cmds.get(id - CMD_BASE) {
            let _ = st.action_tx.send(DockAction::SettingCommand(c.clone()));
        }
        return;
    }
    if id >= MenuCmd::JumpBase as usize {
        if let Some((target, args)) = jump_targets.get(id - MenuCmd::JumpBase as usize) {
            launch_app_with_args(target, args);
        }
        return;
    }
    match id {
        x if x == MenuCmd::OpenSettings as usize => {
            let _ = st.action_tx.send(DockAction::OpenSettings);
        }
        x if x == MenuCmd::Search as usize => open_windows_search(),
        x if x == MenuCmd::TaskMgr as usize => open_task_manager(),
        x if x == MenuCmd::ImportPins as usize => {
            let _ = st.action_tx.send(DockAction::ImportWindowsPins);
        }
        x if x == MenuCmd::Quit as usize => {
            let _ = st.action_tx.send(DockAction::RestoreAndQuit);
        }
        x if x == MenuCmd::LaunchApp as usize => {
            if let Some(SlotKind::App { exe_path, .. }) = slot.as_ref().map(|s| &s.kind) {
                launch_app(exe_path);
            }
        }
        x if x == MenuCmd::PinApp as usize => {
            if let Some(SlotKind::App { exe_path, .. }) = slot.as_ref().map(|s| &s.kind) {
                let _ = st.action_tx.send(DockAction::PinApp(exe_path.clone()));
            }
        }
        x if x == MenuCmd::UnpinApp as usize => {
            if let Some(SlotKind::App { exe_path, .. }) = slot.as_ref().map(|s| &s.kind) {
                let _ = st.action_tx.send(DockAction::UnpinApp(exe_path.clone()));
            }
        }
        x if x == MenuCmd::CloseApp as usize => {
            if let Some(SlotKind::App {
                running: Some(grp), ..
            }) = slot.as_ref().map(|s| &s.kind)
            {
                for w in &grp.windows {
                    close_window(w.hwnd_raw);
                }
            }
        }
        x if x == MenuCmd::OpenLocation as usize => {
            if let Some(SlotKind::App { exe_path, .. }) = slot.as_ref().map(|s| &s.kind) {
                open_file_location(exe_path);
            }
        }
        x if x == MenuCmd::EndTask as usize => {
            if let Some(SlotKind::App {
                running: Some(grp), ..
            }) = slot.as_ref().map(|s| &s.kind)
            {
                for w in &grp.windows {
                    let _ = terminate_process_by_pid(w.pid);
                }
            }
        }
        x if x == MenuCmd::AlwaysOnTop as usize => {
            if let Some(SlotKind::App {
                running: Some(grp), ..
            }) = slot.as_ref().map(|s| &s.kind)
            {
                if let Some(w) = grp.windows.first() {
                    let _ = st
                        .action_tx
                        .send(DockAction::ToggleWindowTopmost(w.hwnd_raw));
                }
            }
        }
        x if x == MenuCmd::SnapLeft as usize => {
            if let Some(SlotKind::App {
                running: Some(grp), ..
            }) = slot.as_ref().map(|s| &s.kind)
            {
                if let Some(w) = grp.windows.first() {
                    let _ = st.action_tx.send(DockAction::SnapWindowHalf {
                        hwnd_raw: w.hwnd_raw,
                        left: true,
                    });
                }
            }
        }
        x if x == MenuCmd::SnapRight as usize => {
            if let Some(SlotKind::App {
                running: Some(grp), ..
            }) = slot.as_ref().map(|s| &s.kind)
            {
                if let Some(w) = grp.windows.first() {
                    let _ = st.action_tx.send(DockAction::SnapWindowHalf {
                        hwnd_raw: w.hwnd_raw,
                        left: false,
                    });
                }
            }
        }
        x if x == MenuCmd::MoveNextMon as usize => {
            if let Some(SlotKind::App {
                running: Some(grp), ..
            }) = slot.as_ref().map(|s| &s.kind)
            {
                if let Some(w) = grp.windows.first() {
                    let _ = st
                        .action_tx
                        .send(DockAction::MoveWindowNextMonitor(w.hwnd_raw));
                }
            }
        }
        x if x == MenuCmd::ToggleAppMute as usize => {
            if let Some(SlotKind::App {
                audio_pid: Some(pid),
                ..
            }) = slot.as_ref().map(|s| &s.kind)
            {
                let _ = st.action_tx.send(DockAction::ToggleAppMute(*pid));
            }
        }
        x if x == MenuCmd::OpenStack as usize => {
            if let Some(SlotKind::Stack { folder, .. }) = slot.as_ref().map(|s| &s.kind) {
                open_folder(folder);
            }
        }
        x if x == MenuCmd::RemoveStack as usize => {
            if let Some(SlotKind::Stack { folder, .. }) = slot.as_ref().map(|s| &s.kind) {
                let _ = st
                    .action_tx
                    .send(DockAction::RemoveStackFolder(folder.clone()));
            }
        }
        x if x == MenuCmd::OpenBin as usize => open_recycle_bin(),
        x if x == MenuCmd::EmptyBin as usize => {
            let _ = empty_recycle_bin();
        }
        x if x == MenuCmd::TrayOpen as usize => {
            if let Some(SlotKind::TrayPin { item }) = slot.as_ref().map(|s| &s.kind) {
                crate::platform::tray::activate_tray_app(item.pid, &item.exe_path);
            }
        }
        x if x == MenuCmd::TrayMenu as usize => {
            if let Some(SlotKind::TrayPin { item }) = slot.as_ref().map(|s| &s.kind) {
                crate::platform::tray::open_tray_app_context_menu(item.hwnd_raw);
            }
        }
        x if x == MenuCmd::TrayUnpin as usize => {
            if let Some(SlotKind::TrayPin { item }) = slot.as_ref().map(|s| &s.kind) {
                let _ = st
                    .action_tx
                    .send(DockAction::ToggleTrayPin(item.id.clone()));
            }
        }
        x if x == MenuCmd::TrayKill as usize => {
            if let Some(SlotKind::TrayPin { item }) = slot.as_ref().map(|s| &s.kind) {
                let _ = terminate_process_by_pid(item.pid);
            }
        }
        _ => {}
    }
}

pub(super) enum TopBarDropdown {
    System,
    App,
    Menu(TopBarMenuKind),
}

/// Opens a macOS/MyDockFinder-style dropdown menu flush beneath a top status bar item.
pub(super) unsafe fn show_top_bar_dropdown(
    hwnd: HWND,
    st: &mut DockState,
    slot_rect: RectF,
    which: TopBarDropdown,
) {
    use crate::platform::windows::{is_window_maximized, is_window_topmost};
    use windows::Win32::UI::WindowsAndMessaging::MF_GRAYED;

    let Ok(menu) = CreatePopupMenu() else {
        return;
    };
    let mut cmds: Vec<String> = Vec::new();
    let app = st.active_app.clone();
    let active_valid = app.as_ref().is_some_and(|a| {
        let is_shell = a.app_name.eq_ignore_ascii_case("explorer.exe")
            || a.app_name.eq_ignore_ascii_case("explorer");
        a.hwnd_raw != 0 && !is_shell
    });

    match which {
        TopBarDropdown::System => {
            cmd_item(
                menu,
                &mut cmds,
                st.loc.get_or("TopMenu_AboutPc", "About This PC"),
                "sys:about",
                false,
            );
            cmd_item(
                menu,
                &mut cmds,
                st.loc.get_or("TopMenu_SystemSettings", "System Settings…"),
                "sys:settings",
                false,
            );
            cmd_item(
                menu,
                &mut cmds,
                st.loc
                    .get_or("TopMenu_BtSettings", "BetterTaskbar Settings…"),
                "sys:bt_settings",
                false,
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            cmd_item(
                menu,
                &mut cmds,
                st.loc.get_or("TaskManager", "Task Manager"),
                "sys:taskmgr",
                false,
            );
            if let Some(ref a) = app {
                let is_shell = a.app_name.eq_ignore_ascii_case("explorer.exe")
                    || a.app_name.eq_ignore_ascii_case("explorer");
                if !is_shell && a.pid != 0 {
                    let friendly = top_bar_app_title(&a.app_name);
                    let fq = format!(
                        "{} {friendly}…",
                        st.loc.get_or("TopMenu_ForceQuitPrefix", "Force Quit")
                    );
                    cmd_item(menu, &mut cmds, &fq, "sys:force_quit", false);
                } else {
                    let _ = AppendMenuW(
                        menu,
                        MF_STRING | MF_GRAYED,
                        0,
                        &HSTRING::from(st.loc.get_or("TopMenu_ForceQuit", "Force Quit App…")),
                    );
                }
            } else {
                let _ = AppendMenuW(
                    menu,
                    MF_STRING | MF_GRAYED,
                    0,
                    &HSTRING::from(st.loc.get_or("TopMenu_ForceQuit", "Force Quit App…")),
                );
            }
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            cmd_item(
                menu,
                &mut cmds,
                st.loc.get_or("Sleep", "Sleep"),
                "sys:sleep",
                false,
            );
            cmd_item(
                menu,
                &mut cmds,
                st.loc.get_or("Restart", "Restart"),
                "sys:restart",
                false,
            );
            cmd_item(
                menu,
                &mut cmds,
                st.loc.get_or("Shutdown", "Shut Down"),
                "sys:shutdown",
                false,
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            cmd_item(
                menu,
                &mut cmds,
                st.loc.get_or("LockScreen", "Lock Screen"),
                "sys:lock",
                false,
            );
        }
        TopBarDropdown::App => {
            if let Some(ref a) = app {
                if active_valid {
                    let friendly = top_bar_app_title(&a.app_name);
                    let header = if a.title.trim().is_empty() {
                        friendly.clone()
                    } else {
                        let clean = crate::widgets::window_title_without_app(&a.title);
                        let short: String = clean.chars().take(40).collect();
                        if clean.chars().count() > 40 {
                            format!("{friendly} — {short}…")
                        } else {
                            format!("{friendly} — {short}")
                        }
                    };
                    let _ = AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, &HSTRING::from(header));
                    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
                    if !a.exe_path.is_empty() {
                        cmd_item(
                            menu,
                            &mut cmds,
                            st.loc.get_or("NewWindow", "New Window"),
                            "aw:new_window",
                            false,
                        );
                        cmd_item(
                            menu,
                            &mut cmds,
                            st.loc.get_or("OpenLocation", "Open File Location"),
                            "aw:open_location",
                            false,
                        );
                        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
                    }
                    cmd_item(
                        menu,
                        &mut cmds,
                        st.loc.get_or("TopMenu_Minimize", "Minimize"),
                        "aw:minimize",
                        false,
                    );
                    let max_lbl = if is_window_maximized(a.hwnd_raw) {
                        st.loc.get_or("TopMenu_Restore", "Restore")
                    } else {
                        st.loc.get_or("TopMenu_Maximize", "Maximize")
                    };
                    cmd_item(menu, &mut cmds, max_lbl, "aw:maximize", false);
                    cmd_item(
                        menu,
                        &mut cmds,
                        st.loc.get_or("AlwaysOnTop", "Always on Top"),
                        "aw:topmost",
                        is_window_topmost(a.hwnd_raw),
                    );
                    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
                    cmd_item(
                        menu,
                        &mut cmds,
                        st.loc.get_or("TopMenu_CloseWindow", "Close Window"),
                        "aw:close",
                        false,
                    );
                    if a.pid != 0 {
                        let fq = format!(
                            "{} {friendly}",
                            st.loc.get_or("TopMenu_ForceQuitPrefix", "Force Quit")
                        );
                        cmd_item(menu, &mut cmds, &fq, "aw:force_quit", false);
                    }
                } else {
                    append_desktop_app_menu(menu, st, &mut cmds);
                }
            } else {
                append_desktop_app_menu(menu, st, &mut cmds);
            }
        }
        TopBarDropdown::Menu(TopBarMenuKind::Window) => {
            if let Some(ref a) = app.filter(|_| active_valid) {
                cmd_item(
                    menu,
                    &mut cmds,
                    st.loc.get_or("TopMenu_Minimize", "Minimize"),
                    "aw:minimize",
                    false,
                );
                let max_lbl = if is_window_maximized(a.hwnd_raw) {
                    st.loc.get_or("TopMenu_Restore", "Restore")
                } else {
                    st.loc.get_or("TopMenu_Maximize", "Maximize")
                };
                cmd_item(menu, &mut cmds, max_lbl, "aw:maximize", false);
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
                cmd_item(
                    menu,
                    &mut cmds,
                    st.loc.get_or("SnapLeft", "Snap Window Left"),
                    "aw:snap_left",
                    false,
                );
                cmd_item(
                    menu,
                    &mut cmds,
                    st.loc.get_or("SnapRight", "Snap Window Right"),
                    "aw:snap_right",
                    false,
                );
                cmd_item(
                    menu,
                    &mut cmds,
                    st.loc.get_or("TopMenu_CenterWindow", "Center Window"),
                    "aw:center",
                    false,
                );
                cmd_item(
                    menu,
                    &mut cmds,
                    st.loc.get_or("MoveNextMonitor", "Move to Next Monitor"),
                    "aw:next_mon",
                    false,
                );
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
                cmd_item(
                    menu,
                    &mut cmds,
                    st.loc.get_or("AlwaysOnTop", "Always on Top"),
                    "aw:topmost",
                    is_window_topmost(a.hwnd_raw),
                );
                cmd_item(
                    menu,
                    &mut cmds,
                    st.loc.get_or("TopMenu_CloseWindow", "Close Window"),
                    "aw:close",
                    false,
                );
            } else {
                let _ = AppendMenuW(
                    menu,
                    MF_STRING | MF_GRAYED,
                    0,
                    &HSTRING::from(st.loc.get_or("TopMenu_NoActiveWindow", "No Active Window")),
                );
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
                cmd_item(
                    menu,
                    &mut cmds,
                    st.loc.get_or("TopMenu_TaskView", "Task View"),
                    "view:task_view",
                    false,
                );
            }
        }
        TopBarDropdown::Menu(TopBarMenuKind::View) => {
            cmd_item(
                menu,
                &mut cmds,
                st.loc.get_or("TopMenu_TaskView", "Task View"),
                "view:task_view",
                false,
            );
            cmd_item(
                menu,
                &mut cmds,
                st.loc.get_or("ShowDesktop", "Show Desktop"),
                "view:show_desktop",
                false,
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            cmd_item(
                menu,
                &mut cmds,
                st.loc.get_or("TopMenu_PrevDesktop", "Previous Desktop"),
                "view:vd_prev",
                false,
            );
            cmd_item(
                menu,
                &mut cmds,
                st.loc.get_or("TopMenu_NextDesktop", "Next Desktop"),
                "view:vd_next",
                false,
            );
            cmd_item(
                menu,
                &mut cmds,
                st.loc.get_or("TopMenu_NewDesktop", "New Desktop"),
                "view:vd_new",
                false,
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            cmd_item(
                menu,
                &mut cmds,
                st.loc.get_or("DoNotDisturb", "Do Not Disturb"),
                "view:dnd",
                st.settings.focus_mode_enabled,
            );
            cmd_item(
                menu,
                &mut cmds,
                st.loc.get_or("NightLight", "Night light"),
                "view:night_light",
                crate::hardware::quick_settings::is_night_light_enabled(),
            );
            cmd_item(
                menu,
                &mut cmds,
                st.loc.get_or("TopMenu_AlwaysAwake", "Always Awake"),
                "view:always_awake",
                st.settings.powertoys_always_awake,
            );
        }
    }

    let bar = st.geometry.bar_rect.scaled(st.scale);
    let mx = ((st.geometry.window_rect.x + slot_rect.x) * st.scale).round() as i32;
    let my = (bar.bottom() + 2.0 * st.scale).round() as i32;
    crate::ui::window_base::force_foreground(hwnd);
    let cmd = TrackPopupMenu(
        menu,
        TPM_RETURNCMD | TPM_LEFTALIGN | TPM_TOPALIGN,
        mx,
        my,
        0,
        hwnd,
        None,
    );
    let _ = DestroyMenu(menu);

    let id = cmd.0 as usize;
    let _ = PostMessageW(hwnd, 0, WPARAM(0), LPARAM(0));
    if id >= CMD_BASE {
        if let Some(c) = cmds.get(id - CMD_BASE) {
            let _ = st.action_tx.send(DockAction::SettingCommand(c.clone()));
        }
    }
}

unsafe fn append_desktop_app_menu(
    menu: windows::Win32::UI::WindowsAndMessaging::HMENU,
    st: &DockState,
    cmds: &mut Vec<String>,
) {
    use windows::Win32::UI::WindowsAndMessaging::MF_GRAYED;
    let _ = AppendMenuW(
        menu,
        MF_STRING | MF_GRAYED,
        0,
        &HSTRING::from(st.loc.get_or("TopMenu_Desktop", "Desktop")),
    );
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
    cmd_item(
        menu,
        cmds,
        st.loc.get_or("ShowDesktop", "Show Desktop"),
        "view:show_desktop",
        false,
    );
    cmd_item(
        menu,
        cmds,
        st.loc.get_or("TopMenu_TaskView", "Task View"),
        "view:task_view",
        false,
    );
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
    cmd_item(
        menu,
        cmds,
        st.loc
            .get_or("TopMenu_BtSettings", "BetterTaskbar Settings…"),
        "sys:bt_settings",
        false,
    );
}
