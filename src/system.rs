use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};

use eframe::egui;
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::Memory::SetProcessWorkingSetSizeEx;
use windows_sys::Win32::System::Threading::GetCurrentProcess;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowW, SW_HIDE, SW_RESTORE, SW_SHOW, SetForegroundWindow, ShowWindow,
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SystemEvent {
    Shown,
    OpenTrayMenu(f32, f32),
}

pub struct SystemIntegration {
    _hotkey_manager: Option<GlobalHotKeyManager>,
    _tray_icon: Option<TrayIcon>,
    visible: Arc<AtomicBool>,
    rx: Receiver<SystemEvent>,
    pub hotkey_label: String,
}

impl SystemIntegration {
    pub fn init(ctx: &egui::Context) -> Self {
        let visible = Arc::new(AtomicBool::new(true));
        let (tx, rx) = mpsc::channel();

        let (hotkey_manager, hotkey_label) =
            setup_hotkey(ctx.clone(), Arc::clone(&visible), tx.clone());
        let tray_icon = setup_tray(ctx.clone(), Arc::clone(&visible), tx);

        Self {
            _hotkey_manager: hotkey_manager,
            _tray_icon: tray_icon,
            visible,
            rx,
            hotkey_label,
        }
    }

    pub fn is_visible(&self) -> bool {
        self.visible.load(Ordering::SeqCst)
    }

    pub fn poll_events(&self) -> Vec<SystemEvent> {
        let mut events = Vec::new();
        while let Ok(ev) = self.rx.try_recv() {
            events.push(ev);
        }
        events
    }

    pub fn hide_window(&self) {
        self.visible.store(false, Ordering::SeqCst);
        set_native_visibility(false);
    }
}

fn find_replika_hwnd() -> HWND {
    let title: Vec<u16> = "REPLIKA\0".encode_utf16().collect();
    unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) }
}

fn set_native_visibility(show: bool) {
    let hwnd = find_replika_hwnd();
    if hwnd.is_null() {
        return;
    }
    unsafe {
        if show {
            ShowWindow(hwnd, SW_RESTORE);
            ShowWindow(hwnd, SW_SHOW);
            SetForegroundWindow(hwnd);
        } else {
            ShowWindow(hwnd, SW_HIDE);
            SetProcessWorkingSetSizeEx(GetCurrentProcess(), usize::MAX, usize::MAX, 0);
        }
    }
}

fn toggle_visibility(ctx: &egui::Context, visible: &AtomicBool, tx: &mpsc::Sender<SystemEvent>) {
    let was_visible = visible.fetch_xor(true, Ordering::SeqCst);
    if was_visible {
        set_native_visibility(false);
    } else {
        let _ = tx.send(SystemEvent::Shown);
        set_native_visibility(true);
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }
    ctx.request_repaint();
}

fn setup_hotkey(
    ctx: egui::Context,
    visible: Arc<AtomicBool>,
    tx: mpsc::Sender<SystemEvent>,
) -> (Option<GlobalHotKeyManager>, String) {
    let Ok(manager) = GlobalHotKeyManager::new() else {
        eprintln!("[REPLIKA] Failed to initialize GlobalHotKeyManager");
        return (None, "NONE".to_string());
    };

    let primary = HotKey::new(Some(Modifiers::ALT), Code::Space);
    let fallback = HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::Space);

    let (hotkey, label) = if manager.register(primary).is_ok() {
        (primary, "Alt+Space".to_string())
    } else if manager.register(fallback).is_ok() {
        eprintln!("[REPLIKA] Alt+Space busy, registered fallback: Ctrl+Alt+Space");
        (fallback, "Ctrl+Alt+Space".to_string())
    } else {
        eprintln!("[REPLIKA] Failed to register global hotkey");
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
                MouseButton::Left => toggle_visibility(&ctx, &visible, &tx),
                MouseButton::Right => {
                    visible.store(true, Ordering::SeqCst);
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

    let icon = build_tray_icon()?;
    TrayIconBuilder::new()
        .with_tooltip("REPLIKA // Left-click: Toggle | Right-click: Menu")
        .with_icon(icon)
        .build()
        .ok()
}

fn build_tray_icon() -> Option<Icon> {
    const SIZE: u32 = 16;
    let mut rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);

    for y in 0..SIZE {
        for x in 0..SIZE {
            let is_border = x == 0 || y == 0 || x == SIZE - 1 || y == SIZE - 1;
            let is_center = (5..=10).contains(&x) && (5..=10).contains(&y);

            let pixel = if is_border || is_center {
                [214, 58, 52, 255] // SIGNALIS ACCENT_RED
            } else {
                [12, 13, 15, 255] // BG_DARK
            };
            rgba.extend_from_slice(&pixel);
        }
    }

    Icon::from_rgba(rgba, SIZE, SIZE).ok()
}
