use std::collections::VecDeque;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use eframe::egui;
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows_sys::Win32::Foundation::{
    BOOL, CloseHandle, ERROR_ALREADY_EXISTS, ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, GetLastError,
    HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
};
use windows_sys::Win32::System::Memory::SetProcessWorkingSetSizeEx;
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ, RRF_RT_REG_SZ, RegCloseKey, RegDeleteValueW,
    RegGetValueW, RegOpenKeyExW, RegSetValueExW,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, DefWindowProcW, EnumWindows, FindWindowW, GW_OWNER, GWL_EXSTYLE, GWLP_WNDPROC,
    GetClassNameW, GetCursorPos, GetSystemMetrics, GetWindow, GetWindowLongPtrW, GetWindowRect,
    GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, HWND_BOTTOM, HWND_TOPMOST,
    IsIconic, IsWindow, IsWindowVisible, LWA_ALPHA, PostMessageW, SM_CXSCREEN, SM_CYSCREEN,
    SW_RESTORE, SWP_NOACTIVATE, SWP_NOSIZE, SWP_SHOWWINDOW, SetForegroundWindow,
    SetLayeredWindowAttributes, SetWindowLongPtrW, SetWindowPos, ShowWindow, WM_APP, WM_CLOSE,
    WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_TOOLWINDOW,
};

use crate::loggers;

const HIDDEN_COORD: i32 = -32000;
const DEFAULT_WIN_W: i32 = 640;
const DEFAULT_WIN_H: i32 = 420;
const MIN_WIN_W: i32 = 480;
const MIN_WIN_H: i32 = 300;
const BLUR_TOGGLE_GUARD_MS: u64 = 300;
const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const AUTOSTART_VALUE_NAME: &str = "REPLIKA";
const INSTANCE_MUTEX_NAME: &str = "Local\\REPLIKA_SINGLE_INSTANCE_MUTEX";
const WM_REPLIKA_WAKE: u32 = WM_APP + 0x42;
const WM_CLIPBOARDUPDATE: u32 = 0x031D;
const CF_UNICODETEXT: u32 = 13;
const MAX_CLIPBOARD_ENTRIES: usize = 20;
const MAX_CLIPBOARD_CHARS: usize = 8192;

type RawWndProc = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

struct WakeState {
    ctx: egui::Context,
    visible: Arc<AtomicBool>,
    tx: mpsc::Sender<SystemEvent>,
}

static CACHED_HWND: AtomicIsize = AtomicIsize::new(0);
static ORIG_WNDPROC: AtomicIsize = AtomicIsize::new(0);
static WAKE_STATE: OnceLock<WakeState> = OnceLock::new();
static PROCESS_START: OnceLock<Instant> = OnceLock::new();
static LAST_BLUR_HIDE_MS: AtomicU64 = AtomicU64::new(u64::MAX);
static CLIPBOARD_HISTORY: OnceLock<Mutex<VecDeque<ClipboardEntry>>> = OnceLock::new();
static CLIPBOARD_REVISION: AtomicU64 = AtomicU64::new(0);

unsafe extern "system" {
    fn CreateMutexW(
        lp_mutex_attributes: *const std::ffi::c_void,
        b_initial_owner: BOOL,
        lp_name: *const u16,
    ) -> HANDLE;
    fn AddClipboardFormatListener(hwnd: HWND) -> BOOL;
    fn OpenClipboard(h_wnd_new_owner: HWND) -> BOOL;
    fn CloseClipboard() -> BOOL;
    fn IsClipboardFormatAvailable(format: u32) -> BOOL;
    fn GetClipboardData(u_format: u32) -> HANDLE;
    fn GlobalLock(h_mem: HANDLE) -> *mut std::ffi::c_void;
    fn GlobalUnlock(h_mem: HANDLE) -> BOOL;
    fn GlobalSize(h_mem: HANDLE) -> usize;
}

fn clipboard_store() -> &'static Mutex<VecDeque<ClipboardEntry>> {
    CLIPBOARD_HISTORY.get_or_init(|| Mutex::new(VecDeque::with_capacity(MAX_CLIPBOARD_ENTRIES)))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipboardEntry {
    pub text: String,
    pub preview: String,
    pub preview_lower: String,
    pub text_lower: String,
    pub description: String,
}

impl ClipboardEntry {
    pub fn from_text(text: String) -> Self {
        let char_count = text.chars().count();
        let line_count = text.lines().count().max(1);
        let preview = build_clipboard_preview(&text);
        let preview_lower = preview.to_lowercase();
        let text_lower = text.to_lowercase();
        let description = if line_count > 1 {
            format!("CLIP · {line_count} lines · {char_count} chars")
        } else if char_count == 1 {
            "CLIP · 1 char".to_string()
        } else {
            format!("CLIP · {char_count} chars")
        };

        Self {
            text,
            preview,
            preview_lower,
            text_lower,
            description,
        }
    }
}

pub struct SingleInstanceGuard {
    handle: HANDLE,
}

impl SingleInstanceGuard {
    pub fn acquire() -> Option<Self> {
        let mutex_name_w = encode_wide(INSTANCE_MUTEX_NAME);
        let handle = unsafe { CreateMutexW(std::ptr::null(), 0, mutex_name_w.as_ptr()) };

        if handle.is_null() {
            return Some(Self {
                handle: std::ptr::null_mut(),
            });
        }

        let last_err = unsafe { GetLastError() };
        if last_err == ERROR_ALREADY_EXISTS {
            unsafe {
                CloseHandle(handle);
            }
            wake_existing_instance();
            return None;
        }

        Some(Self { handle })
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                CloseHandle(self.handle);
            }
        }
    }
}

fn wake_existing_instance() {
    for _ in 0..10 {
        let hwnd = find_replika_hwnd();
        if !hwnd.is_null() {
            unsafe {
                SetForegroundWindow(hwnd);
                PostMessageW(hwnd, WM_REPLIKA_WAKE, 0, 0);
            }
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SystemEvent {
    Shown,
    OpenTrayMenu(f32, f32),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowEntry {
    pub hwnd: isize,
    pub title: String,
    pub title_lower: String,
    pub description: String,
    pub process_lower: String,
}

pub struct SystemIntegration {
    hotkey_manager: Option<GlobalHotKeyManager>,
    active_hotkey: Option<HotKey>,
    active_hotkey_id: Arc<AtomicU64>,
    tray_icon: Option<TrayIcon>,
    visible: Arc<AtomicBool>,
    rx: Receiver<SystemEvent>,
    pub hotkey_label: String,
}

impl SystemIntegration {
    pub fn init(
        ctx: &egui::Context,
        accent_rgb: [u8; 3],
        custom_hotkey: Option<(HotKey, String)>,
    ) -> Self {
        let _ = PROCESS_START.get_or_init(Instant::now);
        let visible = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        let active_hotkey_id = Arc::new(AtomicU64::new(u64::MAX));

        let _ = WAKE_STATE.set(WakeState {
            ctx: ctx.clone(),
            visible: Arc::clone(&visible),
            tx: tx.clone(),
        });
        install_wake_subclass();
        capture_current_clipboard();

        let (hotkey_manager, active_hotkey, hotkey_label) = setup_hotkey(
            ctx.clone(),
            Arc::clone(&visible),
            tx.clone(),
            Arc::clone(&active_hotkey_id),
            custom_hotkey,
        );
        let tray_icon = setup_tray(ctx.clone(), Arc::clone(&visible), tx, accent_rgb);

        set_native_visibility(false);
        loggers::info("SYS", "Window initialized hidden in system tray");

        Self {
            hotkey_manager,
            active_hotkey,
            active_hotkey_id,
            tray_icon,
            visible,
            rx,
            hotkey_label,
        }
    }

    pub fn update_hotkey(&mut self, custom_hotkey: Option<(HotKey, String)>) {
        let Some(manager) = &self.hotkey_manager else {
            return;
        };

        let (target_hk, target_label) = custom_hotkey.unwrap_or_else(|| {
            (
                HotKey::new(Some(Modifiers::ALT), Code::Space),
                "Alt+Space".to_string(),
            )
        });

        if self.active_hotkey == Some(target_hk) {
            return;
        }

        let previous_hk = self.active_hotkey;
        if let Some(old) = previous_hk {
            let _ = manager.unregister(old);
        }

        if manager.register(target_hk).is_ok() {
            self.active_hotkey = Some(target_hk);
            self.active_hotkey_id
                .store(u64::from(target_hk.id()), Ordering::Release);
            self.hotkey_label = target_label.clone();
            loggers::info("SYS", format!("Updated global hotkey to: {target_label}"));
        } else {
            loggers::warn(
                "SYS",
                format!("Failed to register configured hotkey '{target_label}'; keeping previous"),
            );
            if let Some(old) = previous_hk
                && manager.register(old).is_ok()
            {
                self.active_hotkey = Some(old);
                self.active_hotkey_id
                    .store(u64::from(old.id()), Ordering::Release);
            }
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

    pub fn is_autostart_enabled() -> bool {
        let subkey_w = encode_wide(RUN_SUBKEY);
        let value_w = encode_wide(AUTOSTART_VALUE_NAME);
        let mut data_size: u32 = 0;

        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                subkey_w.as_ptr(),
                value_w.as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut data_size,
            )
        };

        status == ERROR_SUCCESS && data_size > 2
    }

    pub fn set_autostart(enable: bool) -> io::Result<bool> {
        let subkey_w = encode_wide(RUN_SUBKEY);
        let value_w = encode_wide(AUTOSTART_VALUE_NAME);
        let mut hkey: HKEY = std::ptr::null_mut();

        let open_status = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                subkey_w.as_ptr(),
                0,
                KEY_SET_VALUE,
                &mut hkey,
            )
        };

        if open_status != ERROR_SUCCESS {
            return Err(io::Error::from_raw_os_error(open_status as i32));
        }

        let op_status = if enable {
            match std::env::current_exe() {
                Ok(exe_path) => {
                    let cmd = format_autostart_command(&exe_path);
                    let cmd_w = encode_wide(&cmd);
                    let byte_len = std::mem::size_of_val(cmd_w.as_slice()) as u32;
                    unsafe {
                        RegSetValueExW(
                            hkey,
                            value_w.as_ptr(),
                            0,
                            REG_SZ,
                            cmd_w.as_ptr().cast::<u8>(),
                            byte_len,
                        )
                    }
                }
                Err(err) => {
                    unsafe {
                        RegCloseKey(hkey);
                    }
                    return Err(err);
                }
            }
        } else {
            let status = unsafe { RegDeleteValueW(hkey, value_w.as_ptr()) };
            if status == ERROR_FILE_NOT_FOUND {
                ERROR_SUCCESS
            } else {
                status
            }
        };

        unsafe {
            RegCloseKey(hkey);
        }

        if op_status == ERROR_SUCCESS {
            Ok(enable)
        } else {
            Err(io::Error::from_raw_os_error(op_status as i32))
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

    #[inline]
    pub fn clipboard_revision() -> u64 {
        CLIPBOARD_REVISION.load(Ordering::Acquire)
    }

    pub fn clipboard_history() -> Vec<ClipboardEntry> {
        let store = clipboard_store();
        match store.lock() {
            Ok(guard) => guard.iter().cloned().collect(),
            Err(_) => Vec::new(),
        }
    }

    pub fn remove_clipboard_entry(text: &str) -> bool {
        let store = clipboard_store();
        let Ok(mut guard) = store.lock() else {
            return false;
        };
        if let Some(pos) = guard.iter().position(|e| e.text == text) {
            guard.remove(pos);
            CLIPBOARD_REVISION.fetch_add(1, Ordering::Release);
            true
        } else {
            false
        }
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

    pub fn enumerate_open_windows() -> Vec<WindowEntry> {
        struct EnumCtx {
            self_hwnd: HWND,
            windows: Vec<WindowEntry>,
        }

        unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
            if hwnd.is_null() || lparam == 0 {
                return 1;
            }

            let ctx = unsafe { &mut *(lparam as *mut EnumCtx) };
            if hwnd == ctx.self_hwnd {
                return 1;
            }

            if unsafe { IsWindowVisible(hwnd) } == 0 {
                return 1;
            }

            let ex_style = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
            let is_app_window = (ex_style & WS_EX_APPWINDOW) != 0;
            if (ex_style & WS_EX_TOOLWINDOW) != 0 && !is_app_window {
                return 1;
            }

            let owner = unsafe { GetWindow(hwnd, GW_OWNER) };
            if !owner.is_null() && !is_app_window {
                return 1;
            }

            let text_len = unsafe { GetWindowTextLengthW(hwnd) };
            if text_len <= 0 {
                return 1;
            }

            let mut title_buf = vec![0u16; (text_len as usize) + 2];
            let copied =
                unsafe { GetWindowTextW(hwnd, title_buf.as_mut_ptr(), title_buf.len() as i32) };
            if copied <= 0 {
                return 1;
            }

            let title = String::from_utf16_lossy(&title_buf[..copied as usize])
                .trim()
                .to_string();
            if title.is_empty() || title == "REPLIKA" || title == "Program Manager" {
                return 1;
            }

            let mut class_buf = [0u16; 128];
            let class_len =
                unsafe { GetClassNameW(hwnd, class_buf.as_mut_ptr(), class_buf.len() as i32) };
            if class_len > 0 {
                let class_name = String::from_utf16_lossy(&class_buf[..class_len as usize]);
                if is_ignored_window_class(&class_name) {
                    return 1;
                }
            }

            let process_name = window_process_name(hwnd).unwrap_or_else(|| "Window".to_string());
            let is_minimized = unsafe { IsIconic(hwnd) } != 0;
            let description = if is_minimized {
                format!("WIN · {process_name} (minimized)")
            } else {
                format!("WIN · {process_name}")
            };

            ctx.windows.push(WindowEntry {
                hwnd: hwnd as isize,
                title_lower: title.to_lowercase(),
                title,
                description,
                process_lower: process_name.to_lowercase(),
            });

            1
        }

        let mut ctx = EnumCtx {
            self_hwnd: find_replika_hwnd(),
            windows: Vec::new(),
        };

        unsafe {
            EnumWindows(Some(enum_proc), std::ptr::from_mut(&mut ctx) as LPARAM);
        }

        ctx.windows
    }

    pub fn activate_window(hwnd_raw: isize) -> bool {
        if hwnd_raw == 0 {
            return false;
        }
        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) == 0 {
                return false;
            }
            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            }
            SetForegroundWindow(hwnd) != 0
        }
    }

    pub fn close_window(hwnd_raw: isize) -> bool {
        if hwnd_raw == 0 {
            return false;
        }
        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) == 0 {
                return false;
            }
            PostMessageW(hwnd, WM_CLOSE, 0, 0) != 0
        }
    }
}

fn install_wake_subclass() {
    let hwnd = find_replika_hwnd();
    if hwnd.is_null() {
        return;
    }

    let current = unsafe { GetWindowLongPtrW(hwnd, GWLP_WNDPROC) };
    let target = wake_wnd_proc as *const () as isize;
    if current != 0 && current != target {
        ORIG_WNDPROC.store(current, Ordering::Release);
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_WNDPROC, target);
        }
    }

    if unsafe { AddClipboardFormatListener(hwnd) } != 0 {
        loggers::info("SYS", "Clipboard format listener registered");
    } else {
        loggers::warn("SYS", "Failed to register clipboard format listener");
    }
}

unsafe extern "system" fn wake_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_REPLIKA_WAKE {
        if let Some(state) = WAKE_STATE.get() {
            state.visible.store(true, Ordering::Release);
            let _ = state.tx.send(SystemEvent::Shown);
            set_native_visibility(true);
            state.ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            state.ctx.request_repaint();
        }
        return 0;
    }

    if msg == WM_CLIPBOARDUPDATE {
        capture_current_clipboard();
        return 0;
    }

    let orig = ORIG_WNDPROC.load(Ordering::Acquire);
    if orig != 0 {
        let proc: RawWndProc = unsafe { std::mem::transmute(orig) };
        unsafe { CallWindowProcW(Some(proc), hwnd, msg, wparam, lparam) }
    } else {
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }
}

fn capture_current_clipboard() {
    let Some(text) = read_clipboard_unicode_text() else {
        return;
    };

    let store = clipboard_store();
    if let Ok(mut guard) = store.lock()
        && push_clipboard_text(&mut guard, text)
    {
        CLIPBOARD_REVISION.fetch_add(1, Ordering::Release);
    }
}

fn push_clipboard_text(buf: &mut VecDeque<ClipboardEntry>, text: String) -> bool {
    if text.trim().is_empty() {
        return false;
    }
    if let Some(pos) = buf.iter().position(|e| e.text == text) {
        if pos == 0 {
            return false;
        }
        buf.remove(pos);
    }
    if buf.len() >= MAX_CLIPBOARD_ENTRIES {
        buf.pop_back();
    }
    buf.push_front(ClipboardEntry::from_text(text));
    true
}

fn build_clipboard_preview(text: &str) -> String {
    let mut out = String::with_capacity(text.len().min(160));
    let mut last_was_space = true;
    let mut count = 0usize;

    for ch in text.chars() {
        if count >= 160 {
            out.push_str("...");
            break;
        }
        if ch.is_whitespace() {
            if !last_was_space {
                out.push(' ');
                last_was_space = true;
                count += 1;
            }
        } else {
            out.push(ch);
            last_was_space = false;
            count += 1;
        }
    }

    if out.ends_with(' ') {
        out.pop();
    }
    out
}

fn read_clipboard_unicode_text() -> Option<String> {
    if unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT) } == 0 {
        return None;
    }

    let mut opened = false;
    for _ in 0..3 {
        if unsafe { OpenClipboard(std::ptr::null_mut()) } != 0 {
            opened = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    if !opened {
        return None;
    }

    let result = unsafe {
        let handle = GetClipboardData(CF_UNICODETEXT);
        if handle.is_null() {
            None
        } else {
            let byte_size = GlobalSize(handle);
            let ptr = GlobalLock(handle).cast::<u16>();
            if ptr.is_null() || byte_size < 2 {
                if !ptr.is_null() {
                    GlobalUnlock(handle);
                }
                None
            } else {
                let max_u16 = (byte_size / 2).min(MAX_CLIPBOARD_CHARS + 1);
                let slice = std::slice::from_raw_parts(ptr, max_u16);
                let len = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
                let text = String::from_utf16_lossy(&slice[..len]);
                GlobalUnlock(handle);
                Some(text)
            }
        }
    };

    unsafe {
        CloseClipboard();
    }

    result.filter(|s| !s.trim().is_empty())
}

fn encode_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn format_autostart_command(exe_path: &Path) -> String {
    format!("\"{}\"", exe_path.display())
}

fn is_ignored_window_class(class_name: &str) -> bool {
    matches!(
        class_name,
        "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "Windows.UI.Core.CoreWindow"
            | "TopLevelWindowForOverflowXamlIsland"
    )
}

fn window_process_name(hwnd: HWND) -> Option<String> {
    let mut pid: u32 = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut pid);
    }
    if pid == 0 {
        return None;
    }

    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return None;
    }

    let mut path_buf = [0u16; 512];
    let mut len = path_buf.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(handle, 0, path_buf.as_mut_ptr(), &mut len) } != 0;
    unsafe {
        CloseHandle(handle);
    }

    if !ok || len == 0 {
        return None;
    }

    let full_path = String::from_utf16_lossy(&path_buf[..len as usize]);
    Path::new(&full_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .map(ToString::to_string)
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
    active_hotkey_id: Arc<AtomicU64>,
    custom_hotkey: Option<(HotKey, String)>,
) -> (Option<GlobalHotKeyManager>, Option<HotKey>, String) {
    let Ok(manager) = GlobalHotKeyManager::new() else {
        loggers::warn("SYS", "Failed to create GlobalHotKeyManager");
        return (None, None, "NONE".to_string());
    };

    let primary = HotKey::new(Some(Modifiers::ALT), Code::Space);
    let fallback = HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::Space);

    let registered = if let Some((custom_hk, custom_label)) = custom_hotkey {
        if manager.register(custom_hk).is_ok() {
            loggers::info(
                "SYS",
                format!("Registered configured global hotkey: {custom_label}"),
            );
            Some((custom_hk, custom_label))
        } else {
            loggers::warn(
                "SYS",
                format!(
                    "Configured hotkey '{custom_label}' unavailable; falling back to Alt+Space"
                ),
            );
            None
        }
    } else {
        None
    };

    let (hotkey, label) = if let Some(pair) = registered {
        pair
    } else if manager.register(primary).is_ok() {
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
        return (None, None, "NONE".to_string());
    };

    active_hotkey_id.store(u64::from(hotkey.id()), Ordering::Release);
    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
        let target_id = active_hotkey_id.load(Ordering::Acquire);
        if u64::from(event.id) == target_id && event.state == HotKeyState::Pressed {
            toggle_visibility(&ctx, &visible, &tx);
        }
    }));

    (Some(manager), Some(hotkey), label)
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

    #[test]
    fn filters_shell_window_classes() {
        assert!(is_ignored_window_class("Progman"));
        assert!(is_ignored_window_class("Shell_TrayWnd"));
        assert!(!is_ignored_window_class("CASCADIA_HOSTING_WINDOW_CLASS"));
    }

    #[test]
    fn quotes_executable_path_for_run_registry_key() {
        let path = Path::new(r"C:\Program Files\REPLIKA\replika.exe");
        assert_eq!(
            format_autostart_command(path),
            r#""C:\Program Files\REPLIKA\replika.exe""#
        );
    }

    #[test]
    fn clipboard_ring_buffer_deduplicates_and_caps_capacity() {
        let mut buf = VecDeque::new();
        for i in 0..25 {
            assert!(push_clipboard_text(&mut buf, format!("item-{i}")));
        }
        assert_eq!(buf.len(), MAX_CLIPBOARD_ENTRIES);
        assert_eq!(buf[0].text, "item-24");

        // Re-inserting an existing item promotes it to index 0 without growing
        assert!(push_clipboard_text(&mut buf, "item-10".to_string()));
        assert_eq!(buf.len(), MAX_CLIPBOARD_ENTRIES);
        assert_eq!(buf[0].text, "item-10");

        // Re-inserting the current head is a no-op
        assert!(!push_clipboard_text(&mut buf, "item-10".to_string()));
    }

    #[test]
    fn clipboard_entry_collapses_multiline_preview_and_preserves_raw_text() {
        let entry =
            ClipboardEntry::from_text("  fn main() {\n    println!(\"hi\");\n  }".to_string());
        assert_eq!(entry.preview, "fn main() { println!(\"hi\"); }");
        assert_eq!(entry.description, "CLIP · 3 lines · 37 chars");
        assert!(entry.text.contains('\n'));
    }
}
