use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

#[derive(Clone, Copy, Debug)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub fn from_hex(s: &str) -> Option<Self> {
        let hex = s.trim().trim_matches('"').trim_start_matches('#');
        if hex.len() != 6 {
            return None;
        }
        let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
        let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
        let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
        Some(Self { r, g, b })
    }

    pub fn mix(self, other: Rgb, t: f32) -> Rgb {
        let t = t.clamp(0.0, 1.0);
        let lerp = |a: u8, b: u8| -> u8 { ((a as f32) * (1.0 - t) + (b as f32) * t).round() as u8 };
        Rgb {
            r: lerp(self.r, other.r),
            g: lerp(self.g, other.g),
            b: lerp(self.b, other.b),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Theme {
    pub name: String,
    pub dark: bool,
    pub surface_alpha: u8,
    pub corners: f32,
    pub font_name: String,
    pub panel: Rgb,
    pub ground: Rgb,
    pub soft: Rgb,
    pub line: Rgb,
    pub text: Rgb,
    pub muted: Rgb,
    pub accent: Rgb,
    pub on_accent: Rgb,
}

impl Theme {
    pub fn default_nami(dark: bool) -> Self {
        if dark {
            Self {
                name: "nami".to_string(),
                dark: true,
                surface_alpha: 230,
                corners: 1.0,
                font_name: "Geist".to_string(),
                panel: Rgb::new(26, 28, 34),
                ground: Rgb::new(17, 19, 24),
                soft: Rgb::new(40, 44, 54),
                line: Rgb::new(56, 62, 74),
                text: Rgb::new(240, 243, 248),
                muted: Rgb::new(152, 160, 174),
                accent: Rgb::new(94, 164, 248),
                on_accent: Rgb::new(10, 18, 28),
            }
        } else {
            Self {
                name: "nami".to_string(),
                dark: false,
                surface_alpha: 234,
                corners: 1.0,
                font_name: "Geist".to_string(),
                panel: Rgb::new(248, 249, 252),
                ground: Rgb::new(236, 239, 244),
                soft: Rgb::new(224, 229, 237),
                line: Rgb::new(204, 211, 222),
                text: Rgb::new(20, 24, 32),
                muted: Rgb::new(88, 96, 110),
                accent: Rgb::new(24, 108, 212),
                on_accent: Rgb::new(255, 255, 255),
            }
        }
    }

    pub fn load(dark_override: Option<bool>) -> Self {
        let dark = dark_override.unwrap_or_else(detect_dark_mode);
        let mut theme = Self::default_nami(dark);

        let Some(design_id) = read_active_design_id() else {
            return theme;
        };
        if let Some(home) = env::var_os("HOME").map(PathBuf::from) {
            let path = home
                .join(".local/share/nami/designs")
                .join(format!("{design_id}.nami"));
            if let Ok(content) = fs::read_to_string(&path) {
                apply_design_file(&mut theme, &design_id, &content);
                return theme;
            }
        }
        if design_id == "crystal" {
            apply_crystal_builtin(&mut theme);
        }
        theme
    }
}

fn detect_dark_mode() -> bool {
    if let Ok(out) = Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "color-scheme"])
        .output()
    {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout).to_lowercase();
            if s.contains("dark") {
                return true;
            }
            if s.contains("light") || s.contains("default") {
                return false;
            }
        }
    }
    true
}

fn read_active_design_id() -> Option<String> {
    let home = env::var_os("HOME").map(PathBuf::from)?;
    let user_nami = home.join(".config/nami/user.nami");
    let text = fs::read_to_string(user_nami).ok()?;
    for line in text.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("design") {
            let rest = rest.trim();
            if rest.starts_with('"') {
                let val = rest.trim_matches('"');
                if !val.is_empty() {
                    return Some(val.to_string());
                }
            }
        }
    }
    None
}

fn apply_crystal_builtin(theme: &mut Theme) {
    theme.name = "crystal".to_string();
    theme.surface_alpha = if theme.dark { 222 } else { 228 };
    if theme.dark {
        theme.panel = Rgb::from_hex("#18222a").unwrap();
        theme.ground = Rgb::from_hex("#0f171d").unwrap();
        theme.soft = Rgb::from_hex("#24313b").unwrap();
        theme.line = Rgb::from_hex("#33434f").unwrap();
        theme.text = Rgb::from_hex("#eef6fa").unwrap();
        theme.muted = Rgb::from_hex("#a3b6c2").unwrap();
        theme.accent = Rgb::from_hex("#7fd3ea").unwrap();
        theme.on_accent = Rgb::from_hex("#062530").unwrap();
    } else {
        theme.panel = Rgb::from_hex("#fafcfe").unwrap();
        theme.ground = Rgb::from_hex("#eef3f7").unwrap();
        theme.soft = Rgb::from_hex("#e2eaf0").unwrap();
        theme.line = Rgb::from_hex("#cfdae2").unwrap();
        theme.text = Rgb::from_hex("#0e1a22").unwrap();
        theme.muted = Rgb::from_hex("#4d5f6b").unwrap();
        theme.accent = Rgb::from_hex("#0b6a86").unwrap();
        theme.on_accent = Rgb::from_hex("#ffffff").unwrap();
    }
}

fn apply_design_file(theme: &mut Theme, id: &str, text: &str) {
    theme.name = id.to_string();
    let mut section = "";
    let mut depth = 0i32;
    let mut colors_depth = -1i32;
    let mut mode_depth = -1i32;

    for raw in text.lines() {
        let line = raw.split("//").next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("surface ") {
            theme.surface_alpha = match rest.trim().trim_matches('"') {
                "clear" => if theme.dark { 222 } else { 228 },
                "solid" => 252,
                _ => if theme.dark { 232 } else { 236 },
            };
        } else if let Some(rest) = line.strip_prefix("corners ") {
            if let Ok(c) = rest.trim().parse::<f32>() {
                theme.corners = c.clamp(0.0, 2.0);
            }
        } else if let Some(rest) = line.strip_prefix("font ") {
            let f = rest.trim().trim_matches('"');
            if !f.is_empty() {
                theme.font_name = f.to_string();
            }
        }

        if line == "colors {" {
            colors_depth = depth;
        } else if colors_depth >= 0 && line == "light {" {
            section = "light";
            mode_depth = depth;
        } else if colors_depth >= 0 && line == "dark {" {
            section = "dark";
            mode_depth = depth;
        } else if (theme.dark && section == "dark") || (!theme.dark && section == "light") {
            let mut parts = line.split_whitespace();
            if let (Some(k), Some(v)) = (parts.next(), parts.next()) {
                if let Some(rgb) = Rgb::from_hex(v) {
                    match k {
                        "panel" => theme.panel = rgb,
                        "ground" => theme.ground = rgb,
                        "soft" => theme.soft = rgb,
                        "line" => theme.line = rgb,
                        "text" => theme.text = rgb,
                        "muted" => theme.muted = rgb,
                        "fill" => theme.accent = rgb,
                        "on-text" => theme.on_accent = rgb,
                        _ => {}
                    }
                }
            }
        }

        let opens = line.chars().filter(|c| *c == '{').count() as i32;
        let closes = line.chars().filter(|c| *c == '}').count() as i32;
        depth += opens - closes;
        if mode_depth >= 0 && depth <= mode_depth {
            section = "";
            mode_depth = -1;
        }
        if colors_depth >= 0 && depth <= colors_depth {
            colors_depth = -1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_crystal_design_dark_and_light() {
        let txt = r##"
design "My Crystal" {
	surface clear
	corners 1.2
	font "Geist"
	colors {
		light {
			panel "#fafcfe"
			fill "#0b6a86"
		}
		dark {
			panel "#18222a"
			fill "#7fd3ea"
		}
	}
}
"##;
        let mut dark = Theme::default_nami(true);
        apply_design_file(&mut dark, "my-crystal", txt);
        assert_eq!((dark.panel.r, dark.panel.g, dark.panel.b), (0x18, 0x22, 0x2a));
        assert_eq!((dark.accent.r, dark.accent.g, dark.accent.b), (0x7f, 0xd3, 0xea));
        assert_eq!(dark.corners, 1.2);
        assert_eq!(dark.surface_alpha, 222);

        let mut light = Theme::default_nami(false);
        apply_design_file(&mut light, "my-crystal", txt);
        assert_eq!((light.panel.r, light.panel.g, light.panel.b), (0xfa, 0xfc, 0xfe));
        assert_eq!((light.accent.r, light.accent.g, light.accent.b), (0x0b, 0x6a, 0x86));
    }
}
