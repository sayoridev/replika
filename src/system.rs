use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use eframe::egui;
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
};
use windows_sys::Win32::System::Memory::SetProcessWorkingSetSizeEx;
use windows_sys::Win32::System::Threading::GetCurrentProcess;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GWL_EXSTYLE, GetCursorPos, GetSystemMetrics, GetWindowLongPtrW, GetWindowRect,
    HWND_BOTTOM, HWND_TOPMOST, LWA_ALPHA, SM_CXSCREEN, SM_CYSCREEN, SWP_NOACTIVATE, SWP_NOSIZE,
    SWP_SHOWWINDOW, SetForegroundWindow, SetLayeredWindowAttributes, SetWindowLongPtrW,
    SetWindowPos, WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_TOOLWINDOW,
};

use crate::loggers;

const HIDDEN_COORD: i32 = -32000;
const DEFAULT_WIN_W: i32 = 640;
const DEFAULT_WIN_H: i32 = 420;
const MIN_WIN_W: i32 = 480;
const MIN_WIN_H: i32 = 300;
const BLUR_TOGGLE_GUARD_MS: u64 = 300;

static CACHED_HWND: AtomicIsize = AtomicIsize::new(0);
static PROCESS_START: OnceLock<Instant> = OnceLock::new();
static LAST_BLUR_HIDE_MS: AtomicU64 = AtomicU64::new(u64::MAX);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SystemEvent {
    Shown,
    OpenTrayMenu(f32, f32),
}

pub struct SystemIntegration {
    _hotkey_manager: Option<GlobalHotKeyManager>,
    tray_icon: Option<TrayIcon>,
    visible: Arc<AtomicBool>,
    rx: Receiver<SystemEvent>,
    pub hotkey_label: String,
}

impl SystemIntegration {
    pub fn init(ctx: &egui::Context, accent_rgb: [u8; 3]) -> Self {
        let _ = PROCESS_START.get_or_init(Instant::now);
        let visible = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();

        let (hotkey_manager, hotkey_label) =
            setup_hotkey(ctx.clone(), Arc::clone(&visible), tx.clone());
        let tray_icon = setup_tray(ctx.clone(), Arc::clone(&visible), tx, accent_rgb);

        set_native_visibility(false);
        loggers::info("SYS", "Window initialized hidden in system tray");

        Self {
            _hotkey_manager: hotkey_manager,
            tray_icon,
            visible,
            rx,
            hotkey_label,
        }
    }

    pub fn update_tray_accent(&self, accent_rgb: [u8; 3]) {
        let Some(tray) = &self.tray_icon else {
            return;
        };
        let Some(icon) = build_tray_icon(accent_rgb) else {
            return;
        };
        if let Err(err) = tray.set_icon(Some(icon)) {
            loggers::warn("SYS", format!("Failed to update tray icon: {err}"));
        }
    }

    #[inline]
    pub fn is_visible(&self) -> bool {
        self.visible.load(Ordering::Acquire)
    }

    #[inline]
    pub fn poll_event(&self) -> Option<SystemEvent> {
        self.rx.try_recv().ok()
    }

    pub fn hide_window(&self, ctx: &egui::Context) {
        self.visible.store(false, Ordering::Release);
        set_native_visibility(false);
        ctx.request_repaint();
    }

    pub fn hide_window_on_blur(&self, ctx: &egui::Context) {
        LAST_BLUR_HIDE_MS.store(uptime_ms(), Ordering::Release);
        self.hide_window(ctx);
    }

    pub fn center_on_cursor_monitor(size_hint: Option<(i32, i32)>) {
        let hwnd = find_replika_hwnd();
        if hwnd.is_null() {
            return;
        }
        let (win_w, win_h) = size_hint.unwrap_or_else(|| window_size_or_default(hwnd));
        let (x, y) = centered_pos_for_cursor_monitor(win_w, win_h);
        unsafe {
            SetWindowPos(hwnd, HWND_TOPMOST, x, y, 0, 0, SWP_NOSIZE | SWP_SHOWWINDOW);
        }
    }

    pub fn bring_to_front() {
        let hwnd = find_replika_hwnd();
        if !hwnd.is_null() {
            unsafe {
                SetForegroundWindow(hwnd);
            }
        }
    }
}

fn uptime_ms() -> u64 {
    let start = PROCESS_START.get_or_init(Instant::now);
    u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX)
}

fn was_just_hidden_by_blur() -> bool {
    let last = LAST_BLUR_HIDE_MS.load(Ordering::Acquire);
    if last == u64::MAX {
        return false;
    }
    uptime_ms().saturating_sub(last) < BLUR_TOGGLE_GUARD_MS
}

fn find_replika_hwnd() -> HWND {
    let cached = CACHED_HWND.load(Ordering::Acquire);
    if cached != 0 {
        return cached as HWND;
    }

    let title: [u16; 8] = [
        b'R' as u16,
        b'E' as u16,
        b'P' as u16,
        b'L' as u16,
        b'I' as u16,
        b'K' as u16,
        b'A' as u16,
        0,
    ];
    let hwnd = unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) };
    if !hwnd.is_null() {
        CACHED_HWND.store(hwnd as isize, Ordering::Release);
    }
    hwnd
}

fn window_size_or_default(hwnd: HWND) -> (i32, i32) {
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    if unsafe { GetWindowRect(hwnd, &mut rect) } != 0 {
        let w = rect.right - rect.left;
        let h = rect.bottom - rect.top;
        if w >= MIN_WIN_W && h >= MIN_WIN_H {
            return (w, h);
        }
    }
    (DEFAULT_WIN_W, DEFAULT_WIN_H)
}

fn cursor_monitor_work_area() -> Option<RECT> {
    let mut pt = POINT { x: 0, y: 0 };
    if unsafe { GetCursorPos(&mut pt) } == 0 {
        return None;
    }

    let hmon = unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
    if hmon.is_null() {
        return None;
    }

    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        rcMonitor: RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        },
        rcWork: RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        },
        dwFlags: 0,
    };

    if unsafe { GetMonitorInfoW(hmon, &mut info) } != 0 {
        Some(info.rcWork)
    } else {
        None
    }
}

fn center_in_rect(rect: RECT, win_w: i32, win_h: i32) -> (i32, i32) {
    let area_w = rect.right - rect.left;
    let area_h = rect.bottom - rect.top;
    let x = rect.left + ((area_w - win_w) / 2).max(0);
    let y = rect.top + ((area_h - win_h) / 2).max(0);
    (x, y)
}

fn centered_pos_for_cursor_monitor(win_w: i32, win_h: i32) -> (i32, i32) {
    if let Some(work) = cursor_monitor_work_area() {
        center_in_rect(work, win_w, win_h)
    } else {
        let (screen_w, screen_h) =
            unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
        let fallback = RECT {
            left: 0,
            top: 0,
            right: screen_w,
            bottom: screen_h,
        };
        center_in_rect(fallback, win_w, win_h)
    }
}

fn set_native_visibility(show: bool) {
    let hwnd = find_replika_hwnd();
    if hwnd.is_null() {
        return;
    }

    unsafe {
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let target_ex = (ex_style & !(WS_EX_APPWINDOW as isize))
            | (WS_EX_TOOLWINDOW as isize)
            | (WS_EX_LAYERED as isize);
        if ex_style != target_ex {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, target_ex);
        }

        if show {
            let (win_w, win_h) = window_size_or_default(hwnd);
            let (restore_x, restore_y) = centered_pos_for_cursor_monitor(win_w, win_h);

            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                restore_x,
                restore_y,
                0,
                0,
                SWP_NOSIZE | SWP_SHOWWINDOW,
            );
            SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA);
            SetForegroundWindow(hwnd);
        } else {
            SetLayeredWindowAttributes(hwnd, 0, 0, LWA_ALPHA);
            SetWindowPos(
                hwnd,
                HWND_BOTTOM,
                HIDDEN_COORD,
                HIDDEN_COORD,
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE,
            );
            SetProcessWorkingSetSizeEx(GetCurrentProcess(), usize::MAX, usize::MAX, 0);
        }
    }
}

fn toggle_visibility(ctx: &egui::Context, visible: &AtomicBool, tx: &mpsc::Sender<SystemEvent>) {
    let was_visible = visible.fetch_xor(true, Ordering::AcqRel);
    if was_visible {
        set_native_visibility(false);
        ctx.request_repaint();
    } else {
        let _ = tx.send(SystemEvent::Shown);
        set_native_visibility(true);
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        ctx.request_repaint();
    }
}

fn setup_hotkey(
    ctx: egui::Context,
    visible: Arc<AtomicBool>,
    tx: mpsc::Sender<SystemEvent>,
) -> (Option<GlobalHotKeyManager>, String) {
    let Ok(manager) = GlobalHotKeyManager::new() else {
        loggers::warn("SYS", "Failed to create GlobalHotKeyManager");
        return (None, "NONE".to_string());
    };

    let primary = HotKey::new(Some(Modifiers::ALT), Code::Space);
    let fallback = HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::Space);

    let (hotkey, label) = if manager.register(primary).is_ok() {
        loggers::info("SYS", "Registered global hotkey: Alt+Space");
        (primary, "Alt+Space".to_string())
    } else if manager.register(fallback).is_ok() {
        loggers::warn(
            "SYS",
            "Alt+Space unavailable; registered fallback hotkey: Ctrl+Alt+Space",
        );
        (fallback, "Ctrl+Alt+Space".to_string())
    } else {
        loggers::warn("SYS", "Failed to register any global hotkey");
        return (None, "NONE".to_string());
    };

    let hotkey_id = hotkey.id();
    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
        if event.id == hotkey_id && event.state == HotKeyState::Pressed {
            toggle_visibility(&ctx, &visible, &tx);
        }
    }));

    (Some(manager), label)
}

fn setup_tray(
    ctx: egui::Context,
    visible: Arc<AtomicBool>,
    tx: mpsc::Sender<SystemEvent>,
    accent_rgb: [u8; 3],
) -> Option<TrayIcon> {
    TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
        if let TrayIconEvent::Click {
            button,
            button_state: MouseButtonState::Up,
            position,
            ..
        } = event
        {
            match button {
                MouseButton::Left => {
                    if !visible.load(Ordering::Acquire) && was_just_hidden_by_blur() {
                        LAST_BLUR_HIDE_MS.store(u64::MAX, Ordering::Release);
                        return;
                    }
                    toggle_visibility(&ctx, &visible, &tx);
                }
                MouseButton::Right => {
                    visible.store(true, Ordering::Release);
                    let _ = tx.send(SystemEvent::OpenTrayMenu(
                        position.x as f32,
                        position.y as f32,
                    ));
                    set_native_visibility(true);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    ctx.request_repaint();
                }
                MouseButton::Middle => {}
            }
        }
    }));

    let icon = build_tray_icon(accent_rgb)?;
    match TrayIconBuilder::new()
        .with_tooltip("REPLIKA // Left-click: Toggle | Right-click: Menu")
        .with_icon(icon)
        .build()
    {
        Ok(tray) => {
            loggers::info("SYS", "System tray icon initialized");
            Some(tray)
        }
        Err(err) => {
            loggers::warn("SYS", format!("System tray initialization failed: {err}"));
            None
        }
    }
}

fn build_tray_icon(accent_rgb: [u8; 3]) -> Option<Icon> {
    const SIZE: u32 = 16;
    let mut rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    let accent_pixel = [accent_rgb[0], accent_rgb[1], accent_rgb[2], 255];

    for y in 0..SIZE {
        for x in 0..SIZE {
            let is_border = x == 0 || y == 0 || x == SIZE - 1 || y == SIZE - 1;
            let is_center = (5..=10).contains(&x) && (5..=10).contains(&y);

            let pixel = if is_border || is_center {
                accent_pixel
            } else {
                [12, 13, 15, 255]
            };
            rgba.extend_from_slice(&pixel);
        }
    }

    Icon::from_rgba(rgba, SIZE, SIZE).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn centers_on_primary_monitor_work_area() {
        let work = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        assert_eq!(center_in_rect(work, 640, 420), (640, 310));
    }

    #[test]
    fn centers_on_left_secondary_monitor_with_negative_coords() {
        let work = RECT {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1040,
        };
        assert_eq!(center_in_rect(work, 640, 420), (-1280, 310));
    }

    #[test]
    fn clamps_to_work_area_origin_when_window_exceeds_monitor() {
        let work = RECT {
            left: 1920,
            top: 40,
            right: 2400,
            bottom: 400,
        };
        assert_eq!(center_in_rect(work, 640, 420), (1920, 40));
    }
}
