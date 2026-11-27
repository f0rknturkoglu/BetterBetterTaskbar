use crate::config::{AppFilterMode, AppSettings};
use crate::theme::icon_pack::extract_dominant_color;
use crate::theme::ColorRgba;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, RwLock};
use std::thread;
use std::time::Duration;
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession, GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Media::MediaPlaybackAutoRepeatMode;
use windows::Storage::Streams::{DataReader, IRandomAccessStreamReference};
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MediaPlaybackState {
    #[default]
    Closed,
    Opened,
    Changing,
    Stopped,
    Playing,
    Paused,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MediaRepeatMode {
    #[default]
    None,
    Track,
    List,
}

#[derive(Debug, Clone, Default)]
pub struct MediaSessionInfo {
    pub id: String,
    pub player_name: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub status: MediaPlaybackState,
    pub is_shuffle: bool,
    pub repeat_mode: MediaRepeatMode,
    pub can_play_pause: bool,
    pub can_next: bool,
    pub can_prev: bool,
    pub can_seek: bool,
    pub position_sec: f64,
    pub duration_sec: f64,
    pub thumbnail_rgba: Option<(u32, u32, Vec<u8>)>,
    pub dominant_accent: Option<ColorRgba>,
}

#[derive(Debug, Clone, Default)]
pub struct MediaSnapshot {
    pub sessions: Vec<MediaSessionInfo>,
    pub active_index: usize,
    pub pinned_session_id: Option<String>,
    pub next_up_track: Option<MediaSessionInfo>,
}

impl MediaSnapshot {
    pub fn active(&self) -> Option<&MediaSessionInfo> {
        self.sessions.get(self.active_index)
    }
}

#[derive(Debug, Clone)]
pub enum MediaCommand {
    PlayPause,
    Next,
    Previous,
    ToggleShuffle,
    CycleRepeat,
    SeekSeconds(f64),
    SelectSession(String),
    CycleSession(bool),
    ClearPinnedSession,
    SetPreferPlaying(bool),
    PauseOthers(String),
    Refresh,
}

pub struct SmtcManager {
    snapshot: Arc<RwLock<MediaSnapshot>>,
    cmd_tx: Sender<MediaCommand>,
}

impl SmtcManager {
    pub fn start(on_update: Arc<dyn Fn() + Send + Sync>) -> Self {
        let snapshot = Arc::new(RwLock::new(MediaSnapshot::default()));
        let (cmd_tx, cmd_rx) = mpsc::channel::<MediaCommand>();
        let snap_clone = Arc::clone(&snapshot);

        thread::Builder::new()
            .name("bt-smtc".into())
            .spawn(move || unsafe {
                let _ = RoInitialize(RO_INIT_MULTITHREADED);
                let manager = match GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                    .and_then(|op| op.get())
                {
                    Ok(m) => m,
                    Err(e) => {
                        crate::log::warn(format!("SMTC unavailable: {e}"));
                        return;
                    }
                };

                let (evt_tx, evt_rx) = mpsc::channel::<()>();
                let evt_tx_1 = evt_tx.clone();
                let _ = manager.SessionsChanged(&TypedEventHandler::new(move |_, _| {
                    let _ = evt_tx_1.send(());
                    Ok(())
                }));
                let evt_tx_2 = evt_tx.clone();
                let _ = manager.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
                    let _ = evt_tx_2.send(());
                    Ok(())
                }));

                let mut last_track_key = String::new();
                let mut pinned_id = String::new();
                let mut prefer_playing = true;

                // Initial read
                refresh_sessions(
                    &manager,
                    &snap_clone,
                    &mut last_track_key,
                    &pinned_id,
                    prefer_playing,
                    &on_update,
                );

                loop {
                    // Drain commands first
                    while let Ok(cmd) = cmd_rx.try_recv() {
                        match cmd {
                            MediaCommand::SelectSession(id) => {
                                pinned_id = id;
                                refresh_sessions(
                                    &manager,
                                    &snap_clone,
                                    &mut last_track_key,
                                    &pinned_id,
                                    prefer_playing,
                                    &on_update,
                                );
                            }
                            MediaCommand::CycleSession(forward) => {
                                if let Ok(guard) = snap_clone.read() {
                                    let len = guard.sessions.len();
                                    if len > 1 {
                                        let next = if forward {
                                            (guard.active_index + 1) % len
                                        } else {
                                            (guard.active_index + len - 1) % len
                                        };
                                        pinned_id = guard.sessions[next].id.clone();
                                    }
                                }
                                refresh_sessions(
                                    &manager,
                                    &snap_clone,
                                    &mut last_track_key,
                                    &pinned_id,
                                    prefer_playing,
                                    &on_update,
                                );
                            }
                            MediaCommand::ClearPinnedSession => {
                                pinned_id.clear();
                                refresh_sessions(
                                    &manager,
                                    &snap_clone,
                                    &mut last_track_key,
                                    &pinned_id,
                                    prefer_playing,
                                    &on_update,
                                );
                            }
                            MediaCommand::SetPreferPlaying(val) => {
                                prefer_playing = val;
                                refresh_sessions(
                                    &manager,
                                    &snap_clone,
                                    &mut last_track_key,
                                    &pinned_id,
                                    prefer_playing,
                                    &on_update,
                                );
                            }
                            MediaCommand::PauseOthers(keep_id) => {
                                if let Ok(list) = manager.GetSessions() {
                                    let count = list.Size().unwrap_or(0);
                                    for i in 0..count {
                                        if let Ok(sess) = list.GetAt(i) {
                                            let id = sess
                                                .SourceAppUserModelId()
                                                .map(|s| s.to_string_lossy())
                                                .unwrap_or_default();
                                            if !id.eq_ignore_ascii_case(&keep_id) {
                                                let _ = sess.TryPauseAsync();
                                            }
                                        }
                                    }
                                }
                            }
                            other => {
                                dispatch_command(&manager, &pinned_id, other);
                                refresh_sessions(
                                    &manager,
                                    &snap_clone,
                                    &mut last_track_key,
                                    &pinned_id,
                                    prefer_playing,
                                    &on_update,
                                );
                            }
                        }
                    }

                    // Sleep efficiently with zero busy-wait; wake on SMTC events or 500ms timeline check only when playing
                    let is_playing = snap_clone
                        .read()
                        .ok()
                        .and_then(|s| s.active().map(|a| a.status == MediaPlaybackState::Playing))
                        .unwrap_or(false);
                    let wait_ms = if is_playing { 500 } else { 2000 };
                    let _ = evt_rx.recv_timeout(Duration::from_millis(wait_ms));
                    while evt_rx.try_recv().is_ok() {}
                    refresh_sessions(
                        &manager,
                        &snap_clone,
                        &mut last_track_key,
                        &pinned_id,
                        prefer_playing,
                        &on_update,
                    );
                }
            })
            .ok();

        Self { snapshot, cmd_tx }
    }

    pub fn snapshot(&self) -> MediaSnapshot {
        self.snapshot.read().map(|s| s.clone()).unwrap_or_default()
    }

    pub fn send(&self, cmd: MediaCommand) {
        let _ = self.cmd_tx.send(cmd);
    }
}

pub fn filter_session_id(app_id: &str, settings: &AppSettings) -> bool {
    if !settings.app_filtering_enabled {
        return true;
    }
    let lower = app_id.to_ascii_lowercase();
    match settings.app_filtering_mode {
        AppFilterMode::Whitelist => settings
            .allowed_apps
            .iter()
            .any(|a| lower.contains(&a.to_ascii_lowercase())),
        AppFilterMode::Blacklist => !settings
            .blocked_apps
            .iter()
            .any(|a| lower.contains(&a.to_ascii_lowercase())),
    }
}

/// Chooses the preferred active media session index:
/// 1) Exact or player-prefix match for `pinned_id` if non-empty
/// 2) When `prefer_playing` is true, first session currently `Playing` (keeps Spotify over paused YouTube tabs)
/// 3) Windows current session ID fallback, else 0.
pub fn select_preferred_session_index(
    sessions: &[MediaSessionInfo],
    pinned_id: &str,
    current_id: &str,
    prefer_playing: bool,
) -> usize {
    if sessions.is_empty() {
        return 0;
    }
    let pin = pinned_id.trim();
    if !pin.is_empty() {
        if let Some(idx) = sessions.iter().position(|s| s.id.eq_ignore_ascii_case(pin)) {
            return idx;
        }
        let pin_low = pin.to_ascii_lowercase();
        if let Some(idx) = sessions.iter().position(|s| {
            s.id.to_ascii_lowercase().starts_with(&pin_low)
                || s.player_name.eq_ignore_ascii_case(pin)
        }) {
            return idx;
        }
    }
    if prefer_playing {
        if let Some(idx) = sessions
            .iter()
            .position(|s| s.status == MediaPlaybackState::Playing)
        {
            return idx;
        }
    }
    if !current_id.is_empty() {
        if let Some(idx) = sessions.iter().position(|s| s.id == current_id) {
            return idx;
        }
    }
    0
}

unsafe fn refresh_sessions(
    manager: &GlobalSystemMediaTransportControlsSessionManager,
    snap_arc: &Arc<RwLock<MediaSnapshot>>,
    last_track_key: &mut String,
    pinned_id: &str,
    prefer_playing: bool,
    on_update: &Arc<dyn Fn() + Send + Sync>,
) {
    let Ok(list) = manager.GetSessions() else {
        return;
    };
    let current_id = manager
        .GetCurrentSession()
        .ok()
        .and_then(|s| s.SourceAppUserModelId().ok())
        .map(|s| s.to_string_lossy())
        .unwrap_or_default();

    let count = list.Size().unwrap_or(0);
    let mut sessions = Vec::new();

    for i in 0..count {
        let Ok(sess) = list.GetAt(i) else {
            continue;
        };
        sessions.push(read_single_session(&sess));
    }

    let active_index =
        select_preferred_session_index(&sessions, pinned_id, &current_id, prefer_playing);

    let next_up_track = sessions.get(active_index).and_then(|active| {
        let key = format!("{}|{}", active.title, active.artist);
        if !active.title.is_empty() && key != *last_track_key {
            let changed = !last_track_key.is_empty();
            *last_track_key = key;
            if changed {
                return Some(active.clone());
            }
        }
        None
    });

    if let Ok(mut guard) = snap_arc.write() {
        guard.sessions = sessions;
        guard.active_index = active_index;
        guard.pinned_session_id = (!pinned_id.is_empty()).then(|| pinned_id.to_string());
        if next_up_track.is_some() {
            guard.next_up_track = next_up_track;
        }
    }
    on_update();
}

unsafe fn read_single_session(
    sess: &GlobalSystemMediaTransportControlsSession,
) -> MediaSessionInfo {
    let id = sess
        .SourceAppUserModelId()
        .map(|s| s.to_string_lossy())
        .unwrap_or_default();
    let player_name = friendly_player_name(&id);

    let mut title = String::new();
    let mut artist = String::new();
    let mut album = String::new();
    let mut thumbnail_rgba = None;
    let mut dominant_accent = None;

    if let Ok(op) = sess.TryGetMediaPropertiesAsync() {
        if let Ok(props) = op.get() {
            title = props
                .Title()
                .map(|s| s.to_string_lossy())
                .unwrap_or_default();
            artist = props
                .Artist()
                .map(|s| s.to_string_lossy())
                .unwrap_or_default();
            album = props
                .AlbumTitle()
                .map(|s| s.to_string_lossy())
                .unwrap_or_default();
            if let Ok(thumb_ref) = props.Thumbnail() {
                if let Some((w, h, rgba)) = decode_thumbnail(&thumb_ref) {
                    dominant_accent = extract_dominant_color(&rgba, w, h);
                    thumbnail_rgba = Some((w, h, rgba));
                }
            }
        }
    }

    let mut status = MediaPlaybackState::Closed;
    let mut is_shuffle = false;
    let mut repeat_mode = MediaRepeatMode::None;
    let mut can_play_pause = true;
    let mut can_next = true;
    let mut can_prev = true;

    if let Ok(pb) = sess.GetPlaybackInfo() {
        if let Ok(st) = pb.PlaybackStatus() {
            status = match st {
                GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing => {
                    MediaPlaybackState::Playing
                }
                GlobalSystemMediaTransportControlsSessionPlaybackStatus::Paused => {
                    MediaPlaybackState::Paused
                }
                GlobalSystemMediaTransportControlsSessionPlaybackStatus::Stopped => {
                    MediaPlaybackState::Stopped
                }
                GlobalSystemMediaTransportControlsSessionPlaybackStatus::Changing => {
                    MediaPlaybackState::Changing
                }
                GlobalSystemMediaTransportControlsSessionPlaybackStatus::Opened => {
                    MediaPlaybackState::Opened
                }
                _ => MediaPlaybackState::Closed,
            };
        }
        is_shuffle = pb
            .IsShuffleActive()
            .and_then(|v| v.Value())
            .unwrap_or(false);
        repeat_mode = match pb.AutoRepeatMode().and_then(|v| v.Value()) {
            Ok(MediaPlaybackAutoRepeatMode::Track) => MediaRepeatMode::Track,
            Ok(MediaPlaybackAutoRepeatMode::List) => MediaRepeatMode::List,
            _ => MediaRepeatMode::None,
        };
        if let Ok(ctrl) = pb.Controls() {
            can_play_pause =
                ctrl.IsPauseEnabled().unwrap_or(true) || ctrl.IsPlayEnabled().unwrap_or(true);
            can_next = ctrl.IsNextEnabled().unwrap_or(true);
            can_prev = ctrl.IsPreviousEnabled().unwrap_or(true);
        }
    }

    let mut position_sec = 0.0;
    let mut duration_sec = 0.0;
    let mut can_seek = false;
    if let Ok(tl) = sess.GetTimelineProperties() {
        let start = tl
            .StartTime()
            .map(|t| t.Duration as f64 / 10_000_000.0)
            .unwrap_or(0.0);
        let end = tl
            .EndTime()
            .map(|t| t.Duration as f64 / 10_000_000.0)
            .unwrap_or(0.0);
        let pos = tl
            .Position()
            .map(|t| t.Duration as f64 / 10_000_000.0)
            .unwrap_or(0.0);
        duration_sec = (end - start).max(0.0);
        position_sec = (pos - start).clamp(0.0, duration_sec.max(0.0));
        can_seek = duration_sec > 1.0;
    }

    MediaSessionInfo {
        id,
        player_name,
        title,
        artist,
        album,
        status,
        is_shuffle,
        repeat_mode,
        can_play_pause,
        can_next,
        can_prev,
        can_seek,
        position_sec,
        duration_sec,
        thumbnail_rgba,
        dominant_accent,
    }
}

unsafe fn decode_thumbnail(
    stream_ref: &IRandomAccessStreamReference,
) -> Option<(u32, u32, Vec<u8>)> {
    let stream = stream_ref.OpenReadAsync().ok()?.get().ok()?;
    let size = stream.Size().ok()? as usize;
    if size == 0 || size > 8 * 1024 * 1024 {
        return None;
    }
    let input = stream.GetInputStreamAt(0).ok()?;
    let reader = DataReader::CreateDataReader(&input).ok()?;
    reader.LoadAsync(size as u32).ok()?.get().ok()?;
    let mut bytes = vec![0u8; size];
    reader.ReadBytes(&mut bytes).ok()?;

    let img = image::load_from_memory(&bytes).ok()?;
    let resized = img.thumbnail(128, 128).to_rgba8();
    let (w, h) = resized.dimensions();
    Some((w, h, resized.into_raw()))
}

unsafe fn dispatch_command(
    manager: &GlobalSystemMediaTransportControlsSessionManager,
    pinned_id: &str,
    cmd: MediaCommand,
) {
    let target = if !pinned_id.is_empty() {
        manager.GetSessions().ok().and_then(|list| {
            let count = list.Size().unwrap_or(0);
            (0..count).filter_map(|i| list.GetAt(i).ok()).find(|s| {
                s.SourceAppUserModelId()
                    .map(|id| id.to_string_lossy().eq_ignore_ascii_case(pinned_id))
                    .unwrap_or(false)
            })
        })
    } else {
        manager.GetCurrentSession().ok()
    };

    let Some(sess) = target else {
        return;
    };

    match cmd {
        MediaCommand::PlayPause => {
            let _ = sess.TryTogglePlayPauseAsync();
        }
        MediaCommand::Next => {
            let _ = sess.TrySkipNextAsync();
        }
        MediaCommand::Previous => {
            let _ = sess.TrySkipPreviousAsync();
        }
        MediaCommand::ToggleShuffle => {
            let cur = sess
                .GetPlaybackInfo()
                .ok()
                .and_then(|p| p.IsShuffleActive().ok())
                .and_then(|v| v.Value().ok())
                .unwrap_or(false);
            let _ = sess.TryChangeShuffleActiveAsync(!cur);
        }
        MediaCommand::CycleRepeat => {
            let cur = sess
                .GetPlaybackInfo()
                .ok()
                .and_then(|p| p.AutoRepeatMode().ok())
                .and_then(|v| v.Value().ok())
                .unwrap_or(MediaPlaybackAutoRepeatMode::None);
            let next = match cur {
                MediaPlaybackAutoRepeatMode::None => MediaPlaybackAutoRepeatMode::List,
                MediaPlaybackAutoRepeatMode::List => MediaPlaybackAutoRepeatMode::Track,
                _ => MediaPlaybackAutoRepeatMode::None,
            };
            let _ = sess.TryChangeAutoRepeatModeAsync(next);
        }
        MediaCommand::SeekSeconds(sec) => {
            let ticks = (sec.max(0.0) * 10_000_000.0) as i64;
            let _ = TimeSpan { Duration: ticks };
            let _ = sess.TryChangePlaybackPositionAsync(ticks);
        }
        MediaCommand::SelectSession(_)
        | MediaCommand::PauseOthers(_)
        | MediaCommand::Refresh
        | MediaCommand::CycleSession(_)
        | MediaCommand::ClearPinnedSession
        | MediaCommand::SetPreferPlaying(_) => {}
    }
}

pub fn friendly_player_name(aumid: &str) -> String {
    let lower = aumid.to_ascii_lowercase();
    if lower.contains("spotify") {
        "Spotify".to_string()
    } else if lower.contains("chrome") {
        "Chrome".to_string()
    } else if lower.contains("msedge") {
        "Edge".to_string()
    } else if lower.contains("firefox") {
        "Firefox".to_string()
    } else if lower.contains("vlc") {
        "VLC".to_string()
    } else if lower.contains("foobar") {
        "foobar2000".to_string()
    } else if lower.contains("applemusic") {
        "Apple Music".to_string()
    } else if lower.contains("limusic") {
        "limusic".to_string()
    } else if lower.contains("ardia") {
        "Dia".to_string()
    } else if lower.contains("brave") {
        "Brave".to_string()
    } else if lower.contains("opera") {
        "Opera".to_string()
    } else if lower.contains("vivaldi") {
        "Vivaldi".to_string()
    } else if lower.contains("thebrowsercompany.arc") {
        "Arc".to_string()
    } else if lower.contains("308046b0af4a39cb") {
        "Firefox".to_string()
    } else {
        aumid
            .split(['!', '\\', '.'])
            .rfind(|s| !s.is_empty() && *s != "exe" && *s != "App")
            .unwrap_or("Media")
            .to_string()
    }
}
