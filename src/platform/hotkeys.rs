use crate::config::HotkeyChoice;
use std::sync::mpsc::Sender;
use std::sync::OnceLock;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL,
    MOD_NOREPEAT, MOD_WIN, VK_CAPITAL, VK_INSERT, VK_LWIN, VK_NUMLOCK, VK_RWIN, VK_SCROLL,
    VK_SPACE, VK_VOLUME_DOWN, VK_VOLUME_MUTE, VK_VOLUME_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, PostThreadMessageW, SetWindowsHookExW,
    TranslateMessage, UnhookWindowsHookEx, HHOOK, KBDLLHOOKSTRUCT, MSG, WH_KEYBOARD_LL, WM_HOTKEY,
    WM_KEYDOWN, WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

#[derive(Debug, Clone)]
pub enum HotkeyEvent {
    ToggleLauncher,
    ToggleDock,
    ToggleVolumeFlyout,
    QuickTodoShortcut,
    LaunchDockSlot(usize),
    LockKeyChanged {
        vk: u16,
        is_on: bool,
    },
    VolumeKeyPressed,
    /// A volume key we swallowed (Windows never saw it): the app changes the volume
    /// itself and shows only our OSD.
    VolumeKey {
        vk: u16,
    },
    WinKeyTapped,
}

/// When set, volume keys are consumed by our hook so the native Windows volume OSD
/// (and any other listener) does not pop up next to ours.
pub static SWALLOW_VOLUME_KEYS: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

static HOOK_SENDER: OnceLock<Sender<HotkeyEvent>> = OnceLock::new();
static WIN_DOWN_ALONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub const ID_HOTKEY_LAUNCHER: i32 = 1001;
pub const ID_HOTKEY_DOCK: i32 = 1002;
pub const ID_HOTKEY_VOLUME: i32 = 1003;
pub const ID_HOTKEY_TODO: i32 = 1004;
pub const ID_HOTKEY_WIN_NUM_BASE: i32 = 1100;

pub struct HotkeyWorker {
    thread_id: u32,
    join: Option<std::thread::JoinHandle<()>>,
}

impl HotkeyWorker {
    pub fn start(
        tx: Sender<HotkeyEvent>,
        launcher: HotkeyChoice,
        dock: HotkeyChoice,
        volume_shortcut: bool,
        todo_shortcut: bool,
        win_numbers: bool,
    ) -> Self {
        let _ = HOOK_SENDER.set(tx.clone());
        let (tid_tx, tid_rx) = std::sync::mpsc::channel::<u32>();

        let join = std::thread::Builder::new()
            .name("bt-hotkeys".into())
            .spawn(move || unsafe {
                let tid = windows::Win32::System::Threading::GetCurrentThreadId();
                let _ = tid_tx.send(tid);

                register_choice(ID_HOTKEY_LAUNCHER, launcher);
                register_choice(ID_HOTKEY_DOCK, dock);
                if volume_shortcut {
                    let _ = RegisterHotKey(
                        None,
                        ID_HOTKEY_VOLUME,
                        MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
                        b'V' as u32,
                    );
                }
                if todo_shortcut {
                    let _ =
                        RegisterHotKey(None, ID_HOTKEY_TODO, MOD_ALT | MOD_NOREPEAT, b'T' as u32);
                }
                if win_numbers {
                    for idx in 0..10usize {
                        let vk = if idx == 9 {
                            b'0' as u32
                        } else {
                            b'1' as u32 + idx as u32
                        };
                        let _ = RegisterHotKey(
                            None,
                            ID_HOTKEY_WIN_NUM_BASE + idx as i32,
                            MOD_WIN | MOD_NOREPEAT,
                            vk,
                        );
                    }
                }

                let hook: HHOOK =
                    SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_keyboard_proc), None, 0)
                        .unwrap_or_default();

                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    if msg.message == WM_HOTKEY {
                        let id = msg.wParam.0 as i32;
                        match id {
                            ID_HOTKEY_LAUNCHER => {
                                let _ = tx.send(HotkeyEvent::ToggleLauncher);
                            }
                            ID_HOTKEY_DOCK => {
                                let _ = tx.send(HotkeyEvent::ToggleDock);
                            }
                            ID_HOTKEY_VOLUME => {
                                let _ = tx.send(HotkeyEvent::ToggleVolumeFlyout);
                            }
                            ID_HOTKEY_TODO => {
                                let _ = tx.send(HotkeyEvent::QuickTodoShortcut);
                            }
                            x if (ID_HOTKEY_WIN_NUM_BASE..ID_HOTKEY_WIN_NUM_BASE + 10)
                                .contains(&x) =>
                            {
                                let _ = tx.send(HotkeyEvent::LaunchDockSlot(
                                    (x - ID_HOTKEY_WIN_NUM_BASE) as usize,
                                ));
                            }
                            _ => {}
                        }
                        crate::ui::window_base::wake_app();
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }

                if !hook.0.is_null() {
                    let _ = UnhookWindowsHookEx(hook);
                }
                let _ = UnregisterHotKey(None, ID_HOTKEY_LAUNCHER);
                let _ = UnregisterHotKey(None, ID_HOTKEY_DOCK);
                let _ = UnregisterHotKey(None, ID_HOTKEY_VOLUME);
                let _ = UnregisterHotKey(None, ID_HOTKEY_TODO);
                for idx in 0..10i32 {
                    let _ = UnregisterHotKey(None, ID_HOTKEY_WIN_NUM_BASE + idx);
                }
            })
            .ok();

        let thread_id = tid_rx.recv().unwrap_or(0);
        Self { thread_id, join }
    }
}

impl Drop for HotkeyWorker {
    fn drop(&mut self) {
        if self.thread_id != 0 {
            unsafe {
                let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

unsafe fn register_choice(id: i32, choice: HotkeyChoice) {
    let (mods, vk): (HOT_KEY_MODIFIERS, u32) = match choice {
        HotkeyChoice::Disabled => return,
        HotkeyChoice::AltSpace => (MOD_ALT | MOD_NOREPEAT, VK_SPACE.0 as u32),
        HotkeyChoice::CtrlSpace => (MOD_CONTROL | MOD_NOREPEAT, VK_SPACE.0 as u32),
        HotkeyChoice::CtrlAltSpace => (MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, VK_SPACE.0 as u32),
        HotkeyChoice::CtrlAltD => (MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, b'D' as u32),
        HotkeyChoice::WinAltD => (MOD_WIN | MOD_ALT | MOD_NOREPEAT, b'D' as u32),
    };
    let _ = RegisterHotKey(None, id, mods, vk);
}

/// Sends a hook event and wakes the controller so it is handled right away.
fn emit(ev: HotkeyEvent) {
    if let Some(tx) = HOOK_SENDER.get() {
        let _ = tx.send(ev);
    }
    crate::ui::window_base::wake_app();
}

/// Win+1..0 activate dock apps (handled in the hook: Explorer owns those hotkeys, so
/// RegisterHotKey for them fails while the native taskbar exists).
pub static WIN_NUMBERS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static DIGIT_HELD: std::sync::atomic::AtomicU16 = std::sync::atomic::AtomicU16::new(0);

unsafe extern "system" fn ll_keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        let msg = wparam.0 as u32;
        let vk = kb.vkCode as u16;

        if (0x30..=0x39).contains(&vk) && WIN_NUMBERS.load(std::sync::atomic::Ordering::Relaxed) {
            use windows::Win32::UI::Input::KeyboardAndMouse::{
                keybd_event, GetAsyncKeyState, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP,
            };
            let down = |k: i32| (GetAsyncKeyState(k) as u16 & 0x8000) != 0;
            let win = down(VK_LWIN.0 as i32) || down(VK_RWIN.0 as i32);
            let other = down(0x10) || down(0x11) || down(0x12);
            if win && !other {
                let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
                if is_down {
                    WIN_DOWN_ALONE.store(false, std::sync::atomic::Ordering::Relaxed);
                    // Ignore auto-repeat while the digit stays held.
                    if DIGIT_HELD.swap(vk, std::sync::atomic::Ordering::Relaxed) != vk {
                        let idx = if vk == 0x30 { 9 } else { (vk - 0x31) as usize };
                        emit(HotkeyEvent::LaunchDockSlot(idx));
                        // A dummy key keeps Windows from opening Start when Win is released.
                        keybd_event(0xE8, 0, KEYBD_EVENT_FLAGS(0), 0);
                        keybd_event(0xE8, 0, KEYEVENTF_KEYUP, 0);
                    }
                } else {
                    DIGIT_HELD.store(0, std::sync::atomic::Ordering::Relaxed);
                }
                return LRESULT(1);
            }
            if !(msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN) {
                DIGIT_HELD.store(0, std::sync::atomic::Ordering::Relaxed);
            }
        }

        let is_volume_key =
            vk == VK_VOLUME_UP.0 || vk == VK_VOLUME_DOWN.0 || vk == VK_VOLUME_MUTE.0;
        if is_volume_key && SWALLOW_VOLUME_KEYS.load(std::sync::atomic::Ordering::Relaxed) {
            if msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN {
                emit(HotkeyEvent::VolumeKey { vk });
            }
            return LRESULT(1);
        }

        if msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN {
            if vk == VK_LWIN.0 || vk == VK_RWIN.0 {
                WIN_DOWN_ALONE.store(true, std::sync::atomic::Ordering::Relaxed);
            } else {
                WIN_DOWN_ALONE.store(false, std::sync::atomic::Ordering::Relaxed);
            }

            if vk == VK_VOLUME_UP.0 || vk == VK_VOLUME_DOWN.0 || vk == VK_VOLUME_MUTE.0 {
                emit(HotkeyEvent::VolumeKeyPressed);
            }
        } else if msg == WM_KEYUP || msg == WM_SYSKEYUP {
            if (vk == VK_LWIN.0 || vk == VK_RWIN.0)
                && WIN_DOWN_ALONE.swap(false, std::sync::atomic::Ordering::Relaxed)
            {
                emit(HotkeyEvent::WinKeyTapped);
            }

            if vk == VK_CAPITAL.0 || vk == VK_NUMLOCK.0 || vk == VK_SCROLL.0 || vk == VK_INSERT.0 {
                // On KEYUP Windows has already toggled the low-order bit of GetKeyState.
                let is_on = (GetKeyState(vk as i32) & 1) != 0;
                emit(HotkeyEvent::LockKeyChanged { vk, is_on });
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}
