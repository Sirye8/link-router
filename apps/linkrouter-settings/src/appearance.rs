//! Theme, accent, density and motion. These only affect this window, so they
//! are kept in their own small file instead of the routing configuration.

use std::path::PathBuf;

use linkrouter_windows::paths;
use linkrouter_windows::registry::{Key, Root};
use serde_json::json;
use slint::Color;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Appearance {
    /// 0 system, 1 light, 2 dark, 3 black (OLED)
    pub theme: i32,
    /// 0 Windows, 1–6 presets, 7 custom
    pub accent: i32,
    pub hex: String,
    /// 0 comfortable, 1 compact
    pub density: i32,
    /// 0 follow Windows, 1 on, 2 off
    pub animations: i32,
}

const PRESETS: [u32; 6] = [0x2563eb, 0x7c3aed, 0x16a34a, 0xdc2626, 0xea580c, 0xdb2777];
const FALLBACK_ACCENT: u32 = 0x5b5bf0;

fn path() -> PathBuf {
    paths::config_dir().join("appearance.json")
}

pub fn load() -> Appearance {
    let Ok(text) = std::fs::read_to_string(path()) else { return Appearance::default() };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { return Appearance::default() };
    let int = |k: &str, max: i64| v[k].as_i64().filter(|n| (0..=max).contains(n)).unwrap_or(0) as i32;
    Appearance {
        theme: int("theme", 3),
        accent: int("accent", 7),
        hex: v["hex"].as_str().unwrap_or("").to_owned(),
        density: int("density", 1),
        animations: int("animations", 2),
    }
}

pub fn save(a: &Appearance) {
    let v = json!({ "theme": a.theme, "accent": a.accent, "hex": a.hex, "density": a.density, "animations": a.animations });
    let _ = std::fs::create_dir_all(paths::config_dir());
    let _ = std::fs::write(path(), v.to_string());
}

fn personalize(name: &str) -> Option<u32> {
    Key::open(Root::CurrentUser, r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")?.dword(name)
}

/// Windows uses a light theme for apps.
pub fn system_light() -> bool {
    personalize("AppsUseLightTheme").is_none_or(|v| v != 0)
}

/// Windows' accent colour as 0xRRGGBB.
pub fn windows_accent() -> Option<u32> {
    let abgr = Key::open(Root::CurrentUser, r"Software\Microsoft\Windows\DWM")?.dword("AccentColor")?;
    let (r, g, b) = (abgr & 0xff, (abgr >> 8) & 0xff, (abgr >> 16) & 0xff);
    Some((r << 16) | (g << 8) | b)
}

/// Windows' "Animation effects" setting.
pub fn windows_animations() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW};
    let mut on: i32 = 1;
    // SAFETY: writes one BOOL.
    let ok = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&mut on as *mut i32).cast(), 0) };
    ok == 0 || on != 0
}

pub fn high_contrast() -> bool {
    use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
    use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETHIGHCONTRAST, SystemParametersInfoW};
    let mut hc = HIGHCONTRASTW { cbSize: size_of::<HIGHCONTRASTW>() as u32, dwFlags: 0, lpszDefaultScheme: std::ptr::null_mut() };
    // SAFETY: `hc` is sized as the call expects.
    let ok = unsafe { SystemParametersInfoW(SPI_GETHIGHCONTRAST, hc.cbSize, (&mut hc as *mut HIGHCONTRASTW).cast(), 0) };
    ok != 0 && hc.dwFlags & HCF_HIGHCONTRASTON != 0
}

pub fn parse_hex(text: &str) -> Option<u32> {
    let t = text.trim().trim_start_matches('#');
    match t.len() {
        6 => u32::from_str_radix(t, 16).ok(),
        3 => {
            let v = u32::from_str_radix(t, 16).ok()?;
            let (r, g, b) = ((v >> 8) & 0xf, (v >> 4) & 0xf, v & 0xf);
            Some(((r * 17) << 16) | ((g * 17) << 8) | (b * 17))
        }
        _ => None,
    }
}

fn luminance(rgb: u32) -> f64 {
    let c = |v: u32| {
        let s = f64::from(v) / 255.0;
        if s <= 0.039_28 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * c((rgb >> 16) & 0xff) + 0.7152 * c((rgb >> 8) & 0xff) + 0.0722 * c(rgb & 0xff)
}

/// WCAG contrast ratio between two colours.
pub fn contrast(a: u32, b: u32) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// What the window uses: (theme mode for `Theme.mode`, accent, warning, animations).
pub struct Resolved {
    pub mode: i32,
    pub accent: Color,
    pub warning: String,
    pub animations: bool,
    pub high_contrast: bool,
}

pub fn resolve(a: &Appearance) -> Resolved {
    let mode = match a.theme {
        1 => 0,
        2 => 1,
        3 => 2,
        _ => i32::from(!system_light()),
    };
    let accent = match a.accent {
        1..=6 => PRESETS[(a.accent - 1) as usize],
        7 => parse_hex(&a.hex).unwrap_or(FALLBACK_ACCENT),
        _ => windows_accent().unwrap_or(FALLBACK_ACCENT),
    };
    let surface = match mode {
        0 => 0xffffff,
        1 => 0x24252b,
        _ => 0x0b0b0c,
    };
    let mut warning = String::new();
    if a.accent == 7 && parse_hex(&a.hex).is_none() {
        warning = "Type a colour such as #5b5bf0.".into();
    } else if contrast(accent, surface) < 3.0 {
        warning = format!(
            "This colour is hard to see on the {} theme (contrast {:.1}:1, 3:1 is needed), so text uses a {} shade of it.",
            if mode == 0 { "light" } else { "dark" },
            contrast(accent, surface),
            if mode == 0 { "darker" } else { "lighter" }
        );
    }
    let animations = match a.animations {
        1 => true,
        2 => false,
        _ => windows_animations(),
    };
    Resolved { mode, accent: Color::from_rgb_u8((accent >> 16) as u8, (accent >> 8) as u8, accent as u8), warning, animations, high_contrast: high_contrast() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_colours_and_contrast() {
        assert_eq!(parse_hex("#5b5bf0"), Some(0x5b5bf0));
        assert_eq!(parse_hex("fff"), Some(0xffffff));
        assert_eq!(parse_hex("#12"), None);
        assert!((contrast(0x000000, 0xffffff) - 21.0).abs() < 0.01);
        assert!(contrast(0xffff00, 0xffffff) < 3.0);
    }
}
