use crate::input::keymap::{XK_ALT_L, XK_CONTROL_L, XK_ESCAPE, XK_F4, XK_SUPER_L, XK_TAB};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, OnceLock};
use std::thread::{self, JoinHandle};

pub const XK_SUPER_R: u32 = 0xffec;

const VK_TAB: u32 = 0x09;
const VK_ESCAPE: u32 = 0x1B;
const VK_LWIN: u32 = 0x5B;
const VK_RWIN: u32 = 0x5C;
const VK_F4: u32 = 0x73;
const VK_LCONTROL: u32 = 0xA2;
const VK_RCONTROL: u32 = 0xA3;
const VK_LMENU: u32 = 0xA4;
const VK_RMENU: u32 = 0xA5;
const VK_CONTROL: i32 = 0x11;
const VK_MENU: i32 = 0x12;

const LLKHF_ALTDOWN: u32 = 0x20;
const WM_KEYDOWN: usize = 0x0100;
const WM_KEYUP: usize = 0x0101;
const WM_SYSKEYDOWN: usize = 0x0104;
const WM_SYSKEYUP: usize = 0x0105;
const WM_QUIT: u32 = 0x0012;
const WH_KEYBOARD_LL: i32 = 13;

/// Decision returned by the pure hook classifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookAction {
    /// Let Windows handle the key normally.
    Pass,
    /// Suppress the key locally and send a single keysym event to the remote host.
    Capture(u32),
    /// Suppress the key locally and send modifier + key to the remote host.
    CaptureWithAlt(u32),
    /// Suppress the key locally and send Ctrl + key to the remote host.
    CaptureWithCtrl(u32),
}

/// Pure key classification logic (easy to unit test without installing a hook).
pub fn classify_hook_key(
    vk_code: u32,
    alt_down: bool,
    ctrl_down: bool,
    capture_win_key: bool,
    capture_system_shortcuts: bool,
) -> HookAction {
    if capture_win_key {
        match vk_code {
            VK_LWIN => return HookAction::Capture(XK_SUPER_L),
            VK_RWIN => return HookAction::Capture(XK_SUPER_R),
            _ => {}
        }
    }

    if capture_system_shortcuts {
        if alt_down {
            match vk_code {
                VK_TAB => return HookAction::CaptureWithAlt(XK_TAB),
                VK_F4 => return HookAction::CaptureWithAlt(XK_F4),
                VK_ESCAPE => return HookAction::CaptureWithAlt(XK_ESCAPE),
                _ => {}
            }
        }
        if ctrl_down && vk_code == VK_ESCAPE {
            return HookAction::CaptureWithCtrl(XK_ESCAPE);
        }
    }

    HookAction::Pass
}

struct SharedHookState {
    alive: AtomicBool,
    active: AtomicBool,
    capture_win_key: AtomicBool,
    capture_system_shortcuts: AtomicBool,
    alt_down_sent: AtomicBool,
    ctrl_down_sent: AtomicBool,
    seen_count: AtomicU64,
    active_count: AtomicU64,
    fg_match_count: AtomicU64,
    captured_count: AtomicU64,
    last_vk: AtomicU32,
    tx: Sender<(u32, bool)>,
    process_id: u32,
}

/// Live diagnostics from the Windows `WH_KEYBOARD_LL` hook.
#[derive(Debug, Clone, Copy)]
pub struct HookDiagnostics {
    pub alive: bool,
    pub seen: u64,
    pub active: u64,
    pub fg_match: u64,
    pub captured: u64,
    pub last_vk: u32,
}

static HOOK_STATE: OnceLock<Arc<SharedHookState>> = OnceLock::new();

#[repr(C)]
struct KbdLlHookStruct {
    vk_code: u32,
    scan_code: u32,
    flags: u32,
    time: u32,
    dw_extra_info: usize,
}

#[repr(C)]
struct Point {
    x: i32,
    y: i32,
}

#[repr(C)]
struct Msg {
    hwnd: isize,
    message: u32,
    w_param: usize,
    l_param: isize,
    time: u32,
    pt: Point,
}

extern "system" {
    fn GetModuleHandleW(lp_module_name: *const u16) -> isize;
    fn GetLastError() -> u32;
    fn SetWindowsHookExW(
        id_hook: i32,
        lpfn: Option<extern "system" fn(i32, usize, isize) -> isize>,
        hmod: isize,
        dw_thread_id: u32,
    ) -> isize;
    fn CallNextHookEx(hhk: isize, n_code: i32, w_param: usize, l_param: isize) -> isize;
    fn UnhookWindowsHookEx(hhk: isize) -> i32;
    fn GetMessageW(lp_msg: *mut Msg, h_wnd: isize, msg_min: u32, msg_max: u32) -> i32;
    fn TranslateMessage(lp_msg: *const Msg) -> i32;
    fn DispatchMessageW(lp_msg: *const Msg) -> isize;
    fn PostThreadMessageW(id_thread: u32, msg: u32, w_param: usize, l_param: isize) -> i32;
    fn GetCurrentThreadId() -> u32;
    fn GetCurrentProcessId() -> u32;
    fn GetForegroundWindow() -> isize;
    fn GetWindowThreadProcessId(h_wnd: isize, lpdw_process_id: *mut u32) -> u32;
    fn GetAsyncKeyState(v_key: i32) -> i16;
}

extern "system" fn low_level_keyboard_proc(n_code: i32, w_param: usize, l_param: isize) -> isize {
    if n_code >= 0 {
        if let Some(state) = HOOK_STATE.get() {
            let is_down = w_param == WM_KEYDOWN || w_param == WM_SYSKEYDOWN;
            let is_up = w_param == WM_KEYUP || w_param == WM_SYSKEYUP;

            if is_down || is_up {
                let kb = unsafe { &*(l_param as *const KbdLlHookStruct) };
                state.seen_count.fetch_add(1, Ordering::Relaxed);
                state.last_vk.store(kb.vk_code, Ordering::Relaxed);

                // If we previously synthesized Alt/Ctrl down for an intercepted shortcut,
                // release it remotely as soon as the physical modifier key is released.
                if is_up {
                    if (kb.vk_code == VK_LMENU || kb.vk_code == VK_RMENU)
                        && state.alt_down_sent.swap(false, Ordering::SeqCst)
                    {
                        let _ = state.tx.send((XK_ALT_L, false));
                    } else if (kb.vk_code == VK_LCONTROL || kb.vk_code == VK_RCONTROL)
                        && state.ctrl_down_sent.swap(false, Ordering::SeqCst)
                    {
                        let _ = state.tx.send((XK_CONTROL_L, false));
                    }
                }

                if state.active.load(Ordering::Relaxed) {
                    state.active_count.fetch_add(1, Ordering::Relaxed);
                    let mut fg_pid = 0u32;
                    let fg_hwnd = unsafe { GetForegroundWindow() };
                    if fg_hwnd != 0 {
                        unsafe { GetWindowThreadProcessId(fg_hwnd, &mut fg_pid) };
                    }
                    if fg_pid == state.process_id {
                        state.fg_match_count.fetch_add(1, Ordering::Relaxed);
                        let alt_down = (kb.flags & LLKHF_ALTDOWN) != 0
                            || unsafe { GetAsyncKeyState(VK_MENU) } < 0;
                        let ctrl_down = unsafe { GetAsyncKeyState(VK_CONTROL) } < 0;
                        let cap_win = state.capture_win_key.load(Ordering::Relaxed);
                        let cap_sys = state.capture_system_shortcuts.load(Ordering::Relaxed);

                        match classify_hook_key(kb.vk_code, alt_down, ctrl_down, cap_win, cap_sys) {
                            HookAction::Pass => {}
                            HookAction::Capture(keysym) => {
                                state.captured_count.fetch_add(1, Ordering::Relaxed);
                                let _ = state.tx.send((keysym, is_down));
                                return 1;
                            }
                            HookAction::CaptureWithAlt(keysym) => {
                                state.captured_count.fetch_add(1, Ordering::Relaxed);
                                if is_down && !state.alt_down_sent.swap(true, Ordering::SeqCst) {
                                    let _ = state.tx.send((XK_ALT_L, true));
                                }
                                let _ = state.tx.send((keysym, is_down));
                                return 1;
                            }
                            HookAction::CaptureWithCtrl(keysym) => {
                                state.captured_count.fetch_add(1, Ordering::Relaxed);
                                if is_down && !state.ctrl_down_sent.swap(true, Ordering::SeqCst) {
                                    let _ = state.tx.send((XK_CONTROL_L, true));
                                }
                                let _ = state.tx.send((keysym, is_down));
                                return 1;
                            }
                        }
                    }
                }
            }
        }
    }

    unsafe { CallNextHookEx(0, n_code, w_param, l_param) }
}

/// Manages a background Windows `WH_KEYBOARD_LL` hook thread.
pub struct WinHook {
    state: Arc<SharedHookState>,
    rx: Receiver<(u32, bool)>,
    thread_id: u32,
    join: Option<JoinHandle<()>>,
}

impl WinHook {
    /// Starts the low-level keyboard hook thread. Returns `None` if initialization fails.
    pub fn start() -> Option<Self> {
        let (tx, rx) = mpsc::channel();
        let state = Arc::new(SharedHookState {
            alive: AtomicBool::new(false),
            active: AtomicBool::new(false),
            capture_win_key: AtomicBool::new(true),
            capture_system_shortcuts: AtomicBool::new(false),
            alt_down_sent: AtomicBool::new(false),
            ctrl_down_sent: AtomicBool::new(false),
            seen_count: AtomicU64::new(0),
            active_count: AtomicU64::new(0),
            fg_match_count: AtomicU64::new(0),
            captured_count: AtomicU64::new(0),
            last_vk: AtomicU32::new(0),
            tx,
            process_id: unsafe { GetCurrentProcessId() },
        });
        if HOOK_STATE.set(Arc::clone(&state)).is_err() {
            return None;
        }

        let (init_tx, init_rx) = mpsc::channel();
        let state_thread = Arc::clone(&state);
        let join = thread::Builder::new()
            .name("gavnc-win-hook".into())
            .spawn(move || unsafe {
                let tid = GetCurrentThreadId();
                let hmod = GetModuleHandleW(std::ptr::null());
                let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(low_level_keyboard_proc), hmod, 0);
                if hook == 0 {
                    let err = GetLastError();
                    tracing::error!("SetWindowsHookExW(WH_KEYBOARD_LL) failed: error {err}");
                    let _ = init_tx.send(Err(err));
                    return;
                }
                state_thread.alive.store(true, Ordering::Relaxed);
                let _ = init_tx.send(Ok(tid));
                let mut msg = std::mem::zeroed::<Msg>();
                while GetMessageW(&mut msg, 0, 0, 0) > 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                state_thread.alive.store(false, Ordering::Relaxed);
                UnhookWindowsHookEx(hook);
            })
            .ok()?;

        let thread_id = init_rx.recv().ok()?.ok()?;
        Some(Self {
            state,
            rx,
            thread_id,
            join: Some(join),
        })
    }

    /// Updates whether the hook should currently intercept keys for the active VNC session.
    pub fn set_state(&self, active: bool, capture_win_key: bool, capture_system_shortcuts: bool) {
        self.state.active.store(active, Ordering::Relaxed);
        self.state
            .capture_win_key
            .store(capture_win_key, Ordering::Relaxed);
        self.state
            .capture_system_shortcuts
            .store(capture_system_shortcuts, Ordering::Relaxed);
    }

    /// Returns live diagnostic counters from the hook callback.
    pub fn diagnostics(&self) -> HookDiagnostics {
        HookDiagnostics {
            alive: self.state.alive.load(Ordering::Relaxed),
            seen: self.state.seen_count.load(Ordering::Relaxed),
            active: self.state.active_count.load(Ordering::Relaxed),
            fg_match: self.state.fg_match_count.load(Ordering::Relaxed),
            captured: self.state.captured_count.load(Ordering::Relaxed),
            last_vk: self.state.last_vk.load(Ordering::Relaxed),
        }
    }

    /// Drains all captured `(keysym, down)` events since the last frame.
    pub fn drain_events(&self) -> Vec<(u32, bool)> {
        let mut out = Vec::new();
        while let Ok(ev) = self.rx.try_recv() {
            out.push(ev);
        }
        out
    }
}

impl Drop for WinHook {
    fn drop(&mut self) {
        self.state.active.store(false, Ordering::Relaxed);
        unsafe {
            PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0);
        }
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_win_and_system_shortcuts() {
        assert_eq!(
            classify_hook_key(VK_LWIN, false, false, true, false),
            HookAction::Capture(XK_SUPER_L)
        );
        assert_eq!(
            classify_hook_key(VK_RWIN, false, false, true, false),
            HookAction::Capture(XK_SUPER_R)
        );
        assert_eq!(
            classify_hook_key(VK_LWIN, false, false, false, false),
            HookAction::Pass
        );
        assert_eq!(
            classify_hook_key(VK_TAB, true, false, true, false),
            HookAction::Pass
        );
        assert_eq!(
            classify_hook_key(VK_TAB, true, false, true, true),
            HookAction::CaptureWithAlt(XK_TAB)
        );
        assert_eq!(
            classify_hook_key(VK_F4, true, false, false, true),
            HookAction::CaptureWithAlt(XK_F4)
        );
        assert_eq!(
            classify_hook_key(VK_ESCAPE, false, true, false, true),
            HookAction::CaptureWithCtrl(XK_ESCAPE)
        );
    }

    #[test]
    fn hook_installs_and_stops_cleanly() {
        assert_eq!(std::mem::size_of::<KbdLlHookStruct>(), 24);
        assert_eq!(std::mem::size_of::<Msg>(), 48);
        let hook = WinHook::start().expect("WH_KEYBOARD_LL hook should install");
        drop(hook);
    }
}
