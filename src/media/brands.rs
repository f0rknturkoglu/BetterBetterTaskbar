//! Works out *where* media is playing so the flyout can show a brand badge instead of
//! a plain app name. Desktop players are recognised by their AUMID; for browsers the
//! site is read from the browser window titles ("… - YouTube", "… / X", …), preferring
//! the window that mentions the playing track.

use crate::render::primitives::BrandMark;

/// Brand of a desktop player from its SMTC app id, if it is one we know.
fn from_app_id(aumid: &str) -> Option<BrandMark> {
    let a = aumid.to_ascii_lowercase();
    let pairs: &[(&str, BrandMark)] = &[
        ("spotify", BrandMark::Spotify),
        ("applemusic", BrandMark::AppleMusic),
        ("itunes", BrandMark::AppleMusic),
        ("youtube-music", BrandMark::YouTubeMusic),
        ("youtubemusic", BrandMark::YouTubeMusic),
        ("deezer", BrandMark::Deezer),
        ("tidal", BrandMark::Tidal),
        ("amazonmusic", BrandMark::AmazonMusic),
        ("netflix", BrandMark::Netflix),
        ("twitch", BrandMark::Twitch),
        ("soundcloud", BrandMark::SoundCloud),
        ("vlc", BrandMark::Vlc),
        ("limusic", BrandMark::Limusic),
    ];
    pairs.iter().find(|(k, _)| a.contains(k)).map(|(_, b)| *b)
}

fn is_browser(aumid: &str) -> bool {
    let a = aumid.to_ascii_lowercase();
    [
        "chrome",
        "msedge",
        "edge",
        "firefox",
        "brave",
        "opera",
        "vivaldi",
        "arc",
        "ardia",
        "zen",
        "browser",
        // Firefox registers SMTC under a hashed AUMID.
        "308046b0af4a39cb",
    ]
    .iter()
    .any(|k| a.contains(k))
}

/// Site behind a browser tab title.
fn from_title(title: &str) -> Option<BrandMark> {
    let t = title.to_lowercase();
    let pairs: &[(&str, BrandMark)] = &[
        ("youtube music", BrandMark::YouTubeMusic),
        ("- youtube", BrandMark::YouTube),
        ("youtube", BrandMark::YouTube),
        (" / x", BrandMark::X),
        ("on x:", BrandMark::X),
        ("twitter", BrandMark::X),
        ("facebook", BrandMark::Facebook),
        ("instagram", BrandMark::Instagram),
        ("soundcloud", BrandMark::SoundCloud),
        ("twitch", BrandMark::Twitch),
        ("netflix", BrandMark::Netflix),
        ("spotify", BrandMark::Spotify),
        ("apple music", BrandMark::AppleMusic),
        ("deezer", BrandMark::Deezer),
        ("tidal", BrandMark::Tidal),
        ("amazon music", BrandMark::AmazonMusic),
    ];
    pairs.iter().find(|(k, _)| t.contains(k)).map(|(_, b)| *b)
}

/// Titles of visible top-level browser windows (Chromium and Firefox families).
fn browser_window_titles() -> Vec<String> {
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetWindowTextW, IsWindowVisible,
    };
    unsafe extern "system" fn collect(hwnd: HWND, lp: LPARAM) -> BOOL {
        let out = &mut *(lp.0 as *mut Vec<String>);
        if !IsWindowVisible(hwnd).as_bool() {
            return BOOL(1);
        }
        let mut cls = [0u16; 64];
        let n = GetClassNameW(hwnd, &mut cls) as usize;
        let cls = String::from_utf16_lossy(&cls[..n.min(cls.len())]);
        if cls != "Chrome_WidgetWin_1" && cls != "MozillaWindowClass" {
            return BOOL(1);
        }
        let mut buf = [0u16; 512];
        let n = GetWindowTextW(hwnd, &mut buf) as usize;
        if n > 0 {
            out.push(String::from_utf16_lossy(&buf[..n.min(buf.len())]));
        }
        BOOL(1)
    }
    let mut titles: Vec<String> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut titles as *mut _ as isize));
    }
    titles
}

/// Best guess at the brand behind a media session (`None` = show the app name).
pub fn detect(aumid: &str, track_title: &str) -> Option<BrandMark> {
    if let Some(b) = from_app_id(aumid) {
        return Some(b);
    }
    if !is_browser(aumid) {
        return None;
    }
    // Only a window whose title names the playing track counts: browsers title their
    // window after the *active* tab, and an unrelated tab ("…Apple Music's song
    // suggestions · GitHub") must not produce a wrong badge. Media in a background tab
    // therefore shows the browser name instead (reading tab titles would need UI
    // Automation, which switches Chromium's accessibility tree on and slows it down).
    let needle: String = track_title.to_lowercase().chars().take(24).collect();
    let needle = needle.trim();
    if needle.chars().count() < 3 {
        return None;
    }
    browser_window_titles()
        .iter()
        .filter(|t| t.to_lowercase().contains(needle))
        .find_map(|t| from_title(t))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_players_and_sites() {
        assert_eq!(from_app_id("Spotify.exe"), Some(BrandMark::Spotify));
        assert_eq!(
            from_app_id("AppleInc.AppleMusicWin_nzyj5cx40ttqa!App"),
            Some(BrandMark::AppleMusic)
        );
        assert_eq!(
            from_title("Lo-fi beats - YouTube - Google Chrome"),
            Some(BrandMark::YouTube)
        );
        assert_eq!(
            from_title("Song - YouTube Music"),
            Some(BrandMark::YouTubeMusic)
        );
        assert_eq!(from_title("Someone on X: \"hi\" / X"), Some(BrandMark::X));
        assert_eq!(from_title("Untitled - Notepad"), None);
        assert_eq!(from_app_id("limusic-app.exe"), Some(BrandMark::Limusic));
        assert!(is_browser("MSEdge"));
        assert!(is_browser("Ardia.Browser"));
        assert!(!is_browser("Spotify.exe"));
    }
}
