use eframe::egui::Color32;
use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};

use crate::loggers;

const DWM_SUBKEY: &str = "Software\\Microsoft\\Windows\\DWM";
const DEFAULT_ACCENT_RGB: [u8; 3] = [214, 58, 52];

const BG_DARK_RGB: [u8; 3] = [12, 13, 15];
const BG_PANEL_RGB: [u8; 3] = [20, 22, 26];
const BORDER_BASE_RGB: [u8; 3] = [48, 52, 60];
const MIN_ACCENT_LUMA: f32 = 85.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    pub bg_dark: Color32,
    pub bg_panel: Color32,
    pub bg_selected: Color32,
    pub bg_err_row: Color32,
    pub accent: Color32,
    pub status_warn: Color32,
    pub status_error: Color32,
    pub border_subtle: Color32,
    pub text_primary: Color32,
    pub text_muted: Color32,
}

impl Theme {
    pub fn from_windows() -> Self {
        let (raw_rgb, source) = detect_windows_accent();
        let theme = Self::from_accent_rgb(raw_rgb);
        loggers::info(
            "THM",
            format!(
                "Loaded accent #{} (raw #{}) from {source}",
                format_hex(theme.accent_rgb()),
                format_hex(raw_rgb),
            ),
        );
        theme
    }

    pub fn from_windows_quiet() -> Self {
        let (raw_rgb, _) = detect_windows_accent();
        Self::from_accent_rgb(raw_rgb)
    }

    pub fn from_accent_rgb(raw_rgb: [u8; 3]) -> Self {
        let accent_rgb = ensure_dark_bg_contrast(raw_rgb);
        let selected_rgb = blend_rgb(BG_PANEL_RGB, accent_rgb, 0.16);
        let border_rgb = blend_rgb(BORDER_BASE_RGB, accent_rgb, 0.14);

        Self {
            bg_dark: to_color32(BG_DARK_RGB),
            bg_panel: to_color32(BG_PANEL_RGB),
            bg_selected: to_color32(selected_rgb),
            bg_err_row: Color32::from_rgb(40, 16, 18),
            accent: to_color32(accent_rgb),
            status_warn: Color32::from_rgb(224, 172, 64),
            status_error: Color32::from_rgb(214, 58, 52),
            border_subtle: to_color32(border_rgb),
            text_primary: Color32::from_rgb(228, 230, 235),
            text_muted: Color32::from_rgb(132, 138, 148),
        }
    }

    #[inline]
    pub fn accent_rgb(&self) -> [u8; 3] {
        [self.accent.r(), self.accent.g(), self.accent.b()]
    }

    pub fn accent_hex(&self) -> String {
        format_hex(self.accent_rgb())
    }
}

fn detect_windows_accent() -> ([u8; 3], &'static str) {
    if let Some(dword) = read_hkcu_dword(DWM_SUBKEY, "AccentColor") {
        return (parse_abgr(dword), "DWM\\AccentColor");
    }
    if let Some(dword) = read_hkcu_dword(DWM_SUBKEY, "ColorizationColor") {
        return (parse_argb(dword), "DWM\\ColorizationColor");
    }
    (DEFAULT_ACCENT_RGB, "fallback")
}

fn encode_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn read_hkcu_dword(subkey: &str, value_name: &str) -> Option<u32> {
    let subkey_w = encode_wide(subkey);
    let value_w = encode_wide(value_name);
    let mut data: u32 = 0;
    let mut data_size = std::mem::size_of::<u32>() as u32;

    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey_w.as_ptr(),
            value_w.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            std::ptr::from_mut(&mut data).cast::<std::ffi::c_void>(),
            &mut data_size,
        )
    };

    if status == ERROR_SUCCESS {
        Some(data)
    } else {
        None
    }
}

fn parse_abgr(dword: u32) -> [u8; 3] {
    [
        (dword & 0xFF) as u8,
        ((dword >> 8) & 0xFF) as u8,
        ((dword >> 16) & 0xFF) as u8,
    ]
}

fn parse_argb(dword: u32) -> [u8; 3] {
    [
        ((dword >> 16) & 0xFF) as u8,
        ((dword >> 8) & 0xFF) as u8,
        (dword & 0xFF) as u8,
    ]
}

fn relative_luma(rgb: [u8; 3]) -> f32 {
    0.2126 * f32::from(rgb[0]) + 0.7152 * f32::from(rgb[1]) + 0.0722 * f32::from(rgb[2])
}

fn blend_rgb(base: [u8; 3], overlay: [u8; 3], alpha: f32) -> [u8; 3] {
    let a = alpha.clamp(0.0, 1.0);
    let inv = 1.0 - a;
    [
        (f32::from(base[0]) * inv + f32::from(overlay[0]) * a).round() as u8,
        (f32::from(base[1]) * inv + f32::from(overlay[1]) * a).round() as u8,
        (f32::from(base[2]) * inv + f32::from(overlay[2]) * a).round() as u8,
    ]
}

fn ensure_dark_bg_contrast(rgb: [u8; 3]) -> [u8; 3] {
    let luma = relative_luma(rgb);
    if luma >= MIN_ACCENT_LUMA {
        return rgb;
    }
    let lift = ((MIN_ACCENT_LUMA - luma) / (255.0 - luma)).clamp(0.0, 1.0);
    blend_rgb(rgb, [255, 255, 255], lift)
}

#[inline]
fn to_color32(rgb: [u8; 3]) -> Color32 {
    Color32::from_rgb(rgb[0], rgb[1], rgb[2])
}

fn format_hex(rgb: [u8; 3]) -> String {
    format!("{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_dwm_abgr_accent_color() {
        // Windows 11 default blue (#0078D4) stored as 0xFFD47800 in ABGR
        assert_eq!(parse_abgr(0xFFD4_7800), [0x00, 0x78, 0xD4]);
    }

    #[test]
    fn parses_dwm_argb_colorization_color() {
        assert_eq!(parse_argb(0xC400_78D4), [0x00, 0x78, 0xD4]);
    }

    #[test]
    fn preserves_readable_accent_without_shifting() {
        let win_blue = [0, 120, 212];
        assert_eq!(ensure_dark_bg_contrast(win_blue), win_blue);
        assert_eq!(
            ensure_dark_bg_contrast(DEFAULT_ACCENT_RGB),
            DEFAULT_ACCENT_RGB
        );
    }

    #[test]
    fn lifts_very_dark_accent_for_dark_theme_legibility() {
        let dark_navy = [0, 20, 60];
        let adjusted = ensure_dark_bg_contrast(dark_navy);
        assert!(relative_luma(adjusted) >= MIN_ACCENT_LUMA - 1.0);
        assert!(adjusted[2] > adjusted[1]);
        assert!(adjusted[1] > adjusted[0]);
    }

    #[test]
    fn derives_tinted_selection_from_accent() {
        let theme = Theme::from_accent_rgb([0, 120, 212]);
        assert_eq!(theme.accent, Color32::from_rgb(0, 120, 212));
        assert!(theme.bg_selected.b() > theme.bg_selected.r());
    }
}
