//! Theme, accent, background, density and motion. These only affect this
//! window, so they are kept in their own small file instead of the routing
//! configuration.

use std::path::PathBuf;

use linkrouter_ui::theme::{Accent, Look, Material, THEMES};
use linkrouter_windows::paths;
use serde_json::{Value, json};

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Appearance {
    pub look: Look,
    /// 0 comfortable, 1 compact
    pub density: usize,
    /// 0 follow Windows, 1 on, 2 off
    pub animations: usize,
}

/// The accent colours version 1.2 offered, for reading its file.
const OLD_PRESETS: [u32; 6] = [0x2563eb, 0x7c3aed, 0x16a34a, 0xdc2626, 0xea580c, 0xdb2777];

fn path() -> PathBuf {
    paths::config_dir().join("appearance.json")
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

pub fn read(v: &Value) -> Appearance {
    let int = |k: &str, max: u64| v[k].as_u64().filter(|n| *n <= max).unwrap_or(0) as usize;
    let accent = match &v["accent"] {
        Value::String(s) if s == "theme" => Accent::Theme,
        Value::String(s) => parse_hex(s).map_or(Accent::Windows, Accent::Custom),
        // Version 1.2: 0 Windows, 1 to 6 its presets, 7 the colour in "hex".
        Value::Number(n) => match n.as_u64() {
            Some(i @ 1..=6) => Accent::Custom(OLD_PRESETS[i as usize - 1]),
            Some(7) => parse_hex(v["hex"].as_str().unwrap_or("")).map_or(Accent::Windows, Accent::Custom),
            _ => Accent::Windows,
        },
        _ => Accent::Windows,
    };
    let material = match v["material"].as_str() {
        Some("acrylic") => Material::Acrylic,
        Some("solid") => Material::Solid,
        _ => Material::Mica,
    };
    Appearance {
        look: Look {
            theme: int("theme", THEMES.len() as u64 - 1),
            accent,
            material,
            opacity: v["opacity"].as_f64().map_or(Look::default().opacity, |o| o.clamp(0.2, 1.0) as f32),
        },
        density: int("density", 1),
        animations: int("animations", 2),
    }
}

pub fn load() -> Appearance {
    std::fs::read_to_string(path()).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).map(|v| read(&v)).unwrap_or_default()
}

pub fn save(a: &Appearance) {
    let accent = match a.look.accent {
        Accent::Windows => "windows".to_owned(),
        Accent::Theme => "theme".to_owned(),
        Accent::Custom(v) => format!("{v:06x}"),
    };
    let material = match a.look.material {
        Material::Mica => "mica",
        Material::Acrylic => "acrylic",
        Material::Solid => "solid",
    };
    let v = json!({
        "theme": a.look.theme, "accent": accent, "material": material, "opacity": (a.look.opacity * 100.0).round() / 100.0,
        "density": a.density, "animations": a.animations,
    });
    let _ = std::fs::create_dir_all(paths::config_dir());
    let _ = std::fs::write(path(), v.to_string());
}

/// Animations play.
pub fn animate(a: &Appearance) -> bool {
    match a.animations {
        1 => true,
        2 => false,
        _ => linkrouter_ui::win::animations_on(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_colours() {
        assert_eq!(parse_hex("#5b5bf0"), Some(0x5b5bf0));
        assert_eq!(parse_hex("fff"), Some(0xffffff));
        assert_eq!(parse_hex("#12"), None);
    }

    #[test]
    fn reads_the_old_file_and_round_trips() {
        let old = read(&json!({ "theme": 2, "accent": 3, "density": 1, "animations": 2 }));
        assert_eq!((old.look.theme, old.look.accent, old.density, old.animations), (2, Accent::Custom(0x16a34a), 1, 2));
        let custom = read(&json!({ "accent": 7, "hex": "#abc" }));
        assert_eq!(custom.look.accent, Accent::Custom(0xaabbcc));
        let a = Appearance { look: Look { theme: 7, accent: Accent::Theme, material: Material::Acrylic, opacity: 0.6 }, density: 0, animations: 1 };
        let v = json!({ "theme": 7, "accent": "theme", "material": "acrylic", "opacity": 0.6, "density": 0, "animations": 1 });
        assert_eq!(read(&v), a);
    }
}
