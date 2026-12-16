//! Colour tokens for every theme, plus accent handling.
use crate::gfx::Rgba;
use windows::Win32::{Foundation::ERROR_SUCCESS, System::Registry::*};
use windows::core::{PCWSTR, w};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Material {
    #[default]
    Mica,
    Acrylic,
    Solid,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Corners {
    #[default]
    Round,
    Small,
    Square,
}

/// The themes, in the order the appearance file numbers them.
pub const THEMES: &[&str] = &["Windows", "Light", "Dark", "OLED black", "Sand", "Midnight", "Forest", "Catppuccin", "Plum"];
const LIGHT: usize = 1;
const OLED: usize = 3;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Accent {
    /// The Windows accent colour.
    #[default]
    Windows,
    /// The theme's own colour.
    Theme,
    /// 0xRRGGBB.
    Custom(u32),
}

/// What the person chose. `Theme::resolve` turns it into colours.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Look {
    pub theme: usize,
    pub accent: Accent,
    pub material: Material,
    /// How solid the background is, 0.2 to 1.
    pub opacity: f32,
}

impl Default for Look {
    fn default() -> Self {
        Look { theme: 0, accent: Accent::Windows, material: Material::Mica, opacity: 0.8 }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub struct Theme {
    pub dark: bool,
    pub oled: bool,
    pub bg: Rgba,
    pub side: Rgba,
    pub panel: Rgba,
    pub raised: Rgba,
    pub hover: Rgba,
    pub press: Rgba,
    pub line: Rgba,
    pub edge: Rgba,
    pub text: Rgba,
    pub text2: Rgba,
    pub accent: Rgba,
    pub accent_text: Rgba,
    pub on_accent: Rgba,
    pub danger: Rgba,
    pub good: Rgba,
    pub warn: Rgba,
    pub material: Material,
    pub opacity: f32,
}

fn reg_dword(path: PCWSTR, name: PCWSTR) -> Option<u32> {
    let (mut v, mut n) = (0u32, 4u32);
    // SAFETY: writes at most four bytes into `v`.
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, path, name, RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as _), Some(&mut n)) };
    (r == ERROR_SUCCESS).then_some(v)
}
const PERSONALIZE: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");

pub fn windows_is_light() -> bool {
    reg_dword(PERSONALIZE, w!("AppsUseLightTheme")).unwrap_or(1) != 0
}
fn windows_transparency() -> bool {
    reg_dword(PERSONALIZE, w!("EnableTransparency")).unwrap_or(1) != 0
}
pub fn windows_accent() -> Rgba {
    // Stored as AABBGGRR.
    let v = reg_dword(w!("Software\\Microsoft\\Windows\\DWM"), w!("AccentColor")).unwrap_or(0xFFD47800);
    Rgba::hex(((v & 0xFF) << 16) | (v & 0xFF00) | ((v >> 16) & 0xFF))
}
/// Windows' high-contrast mode is on.
pub fn high_contrast() -> bool {
    use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
    use windows::Win32::UI::WindowsAndMessaging::{SPI_GETHIGHCONTRAST, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW};
    let mut hc = HIGHCONTRASTW { cbSize: size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
    // SAFETY: `hc` is sized as the call expects.
    let ok = unsafe { SystemParametersInfoW(SPI_GETHIGHCONTRAST, hc.cbSize, Some(&mut hc as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
    ok.is_ok() && hc.dwFlags.contains(HCF_HIGHCONTRASTON)
}

pub const ACCENTS: &[(u32, &str)] = &[
    (0x3B82C4, "Blue"),
    (0x2A9D8F, "Teal"),
    (0x4C9A4E, "Green"),
    (0xC9922B, "Amber"),
    (0xD9663B, "Orange"),
    (0xCF4B5A, "Red"),
    (0xC2578F, "Pink"),
    (0x8867C6, "Violet"),
    (0x7A8290, "Grey"),
];

impl Theme {
    pub fn resolve(c: &Look) -> Theme {
        let hc = high_contrast();
        let id = match c.theme {
            _ if hc => {
                if windows_is_light() {
                    LIGHT
                } else {
                    OLED
                }
            }
            0 if windows_is_light() => LIGHT,
            0 => 2,
            n if n < THEMES.len() => n,
            _ => 2,
        };
        // base, sidebar, text, own accent, dark
        let (bg, side, text, own, dark) = match id {
            1 => (0xF7F8F9, 0xEEF0F2, 0x1B1D20, 0x2F6FAE, false),
            3 => (0x000000, 0x000000, 0xF2F3F4, 0x6FA8DC, true),
            4 => (0xF6F1E7, 0xECE5D6, 0x2E2820, 0xA4622A, false),
            5 => (0x10172A, 0x0B1120, 0xE4E9F5, 0x7C9CF0, true),
            6 => (0x131C18, 0x0E1512, 0xE3ECE6, 0x6DBB8A, true),
            7 => (0x1E1E2E, 0x181825, 0xCDD6F4, 0xCBA6F7, true),
            8 => (0x1F1626, 0x17101D, 0xEFE6F3, 0xC58BE0, true),
            _ => (0x1F2022, 0x18191B, 0xF2F3F4, 0x6FA8DC, true),
        };
        let (bg, side, text) = (Rgba::hex(bg), Rgba::hex(side), Rgba::hex(text));
        let oled = id == OLED;
        let raw = match c.accent {
            Accent::Windows => windows_accent(),
            Accent::Theme => Rgba::hex(own),
            Accent::Custom(v) => Rgba::hex(v),
        };
        // A near-black accent on a dark theme (or white on light) would vanish: move it until it reads.
        let mut accent = raw.until_contrast(bg, text, 3.0);
        // White lettering looks right on a mid-tone accent in light themes; a touch darker makes it readable.
        let white = Rgba::hex(0xFFFFFF);
        if !dark && accent.contrast(white) >= 2.8 {
            accent = accent.until_contrast(white, Rgba::hex(0), 4.6);
        }
        let fg = |a: f32| text.alpha(a);
        Theme {
            dark,
            oled,
            bg,
            side,
            text,
            panel: if dark { Rgba(1.0, 1.0, 1.0, if oled { 0.055 } else { 0.045 }) } else { Rgba(1.0, 1.0, 1.0, 0.75) },
            raised: bg.mix(text, if oled { 0.09 } else { 0.07 }),
            hover: fg(0.08),
            press: fg(0.045),
            line: fg(if oled || hc { 0.2 } else { 0.09 }),
            edge: fg(if oled || hc { 0.3 } else { 0.14 }),
            text2: bg.mix(
                text,
                if hc {
                    0.85
                } else if dark {
                    0.70
                } else {
                    0.68
                },
            ),
            accent,
            accent_text: raw.until_contrast(bg, text, 4.6),
            on_accent: if accent.contrast(white) >= 4.5 { white } else { Rgba::hex(0) },
            danger: Rgba::hex(if dark { 0xF0808A } else { 0xB3303C }),
            good: Rgba::hex(if dark { 0x7CCB92 } else { 0x23763B }),
            warn: Rgba::hex(if dark { 0xE8B65A } else { 0x8A5A00 }),
            material: if oled || hc || !windows_transparency() { Material::Solid } else { c.material },
            opacity: c.opacity.clamp(0.2, 1.0),
        }
    }
    /// Window background: see-through enough for the blur, or fully solid.
    pub fn backdrop(&self, base: Rgba) -> Rgba {
        if self.material == Material::Solid { base } else { base.alpha(self.opacity) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_theme_and_accent_stays_readable() {
        for (id, name) in THEMES.iter().enumerate() {
            for hex in ACCENTS.iter().map(|a| a.0).chain([0x000000, 0xFFFFFF, 0xFFFF00, 0x0000FF]) {
                let t = Theme::resolve(&Look { theme: id, accent: Accent::Custom(hex), ..Default::default() });
                assert!(t.text.contrast(t.bg) >= 7.0, "{name} text");
                assert!(t.text2.contrast(t.bg) >= 4.5, "{name} secondary text");
                assert!(t.accent.contrast(t.bg) >= 2.9, "{name} accent {hex:06X}");
                assert!(t.on_accent.contrast(t.accent) >= 4.5, "{name} on accent {hex:06X}");
                assert!(t.danger.contrast(t.bg) >= 4.5 && t.good.contrast(t.bg) >= 4.5 && t.warn.contrast(t.bg) >= 4.5, "{name} status");
            }
        }
    }
}
