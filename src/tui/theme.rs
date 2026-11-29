use ratatui::style::Color;
use serde::Deserialize;
use std::fs;
use std::path::PathBuf;

#[allow(dead_code)]
#[derive(Debug, Clone, Deserialize, Default)]
pub struct ColorsRaw {
    pub mode: Option<String>,
    pub accent: Option<String>,
    pub selection: Option<String>,
    pub selection_foreground: Option<String>,
    pub muted: Option<String>,
    pub background: Option<String>,
    pub dark_background: Option<String>,
    pub darker_background: Option<String>,
    pub lighter_background: Option<String>,
    pub foreground: Option<String>,
    pub dark_foreground: Option<String>,
    pub light_foreground: Option<String>,
    pub bright_foreground: Option<String>,
    pub red: Option<String>,
    pub yellow: Option<String>,
    pub orange: Option<String>,
    pub green: Option<String>,
    pub cyan: Option<String>,
    pub blue: Option<String>,
    pub magenta: Option<String>,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct Theme {
    pub accent: Color,
    pub selection_bg: Color,
    pub selection_fg: Color,
    pub muted: Color,
    pub background: Color,
    pub lighter_bg: Color,
    pub foreground: Color,
    pub dark_fg: Color,
    pub bright_fg: Color,
    pub red: Color,
    pub green: Color,
    pub yellow: Color,
    pub blue: Color,
    pub cyan: Color,
    pub magenta: Color,
    pub is_dark: bool,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            accent: Color::Cyan,
            selection_bg: Color::Rgb(26, 34, 41),
            selection_fg: Color::White,
            muted: Color::DarkGray,
            background: Color::Reset,
            lighter_bg: Color::Rgb(20, 26, 32),
            foreground: Color::Rgb(238, 224, 216),
            dark_fg: Color::Gray,
            bright_fg: Color::White,
            red: Color::Rgb(220, 90, 90),
            green: Color::Rgb(100, 200, 140),
            yellow: Color::Rgb(230, 200, 100),
            blue: Color::Rgb(110, 150, 220),
            cyan: Color::Rgb(130, 210, 240),
            magenta: Color::Rgb(180, 140, 220),
            is_dark: true,
        }
    }
}

impl Theme {
    pub fn load_system_theme() -> Self {
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/home/evcode"));
        let candidate_paths = [
            home.join(".config/appimgr/colors.toml"),
            home.join(".local/state/omarchy/current/theme/colors.toml"),
            home.join(".config/omarchy/themes/aether/colors.toml"),
            home.join(".config/aether/theme/colors.toml"),
        ];

        for path in &candidate_paths {
            if path.exists() {
                if let Ok(content) = fs::read_to_string(path) {
                    if let Ok(raw) = toml::from_str::<ColorsRaw>(&content) {
                        return Self::from_raw(raw);
                    }
                }
            }
        }

        Self::default()
    }

    fn from_raw(raw: ColorsRaw) -> Self {
        let default = Self::default();
        let is_dark = raw.mode.as_deref().unwrap_or("dark") != "light";

        Self {
            accent: raw
                .accent
                .as_deref()
                .and_then(parse_hex)
                .unwrap_or(default.accent),
            selection_bg: raw
                .selection
                .as_deref()
                .and_then(parse_hex)
                .unwrap_or(default.selection_bg),
            selection_fg: raw
                .selection_foreground
                .as_deref()
                .and_then(parse_hex)
                .unwrap_or(default.selection_fg),
            muted: raw
                .muted
                .as_deref()
                .and_then(parse_hex)
                .unwrap_or(default.muted),
            background: raw
                .background
                .as_deref()
                .and_then(parse_hex)
                .unwrap_or(default.background),
            lighter_bg: raw
                .lighter_background
                .as_deref()
                .and_then(parse_hex)
                .unwrap_or(default.lighter_bg),
            foreground: raw
                .foreground
                .as_deref()
                .and_then(parse_hex)
                .unwrap_or(default.foreground),
            dark_fg: raw
                .dark_foreground
                .as_deref()
                .and_then(parse_hex)
                .unwrap_or(default.dark_fg),
            bright_fg: raw
                .bright_foreground
                .as_deref()
                .and_then(parse_hex)
                .unwrap_or(default.bright_fg),
            red: raw
                .red
                .as_deref()
                .and_then(parse_hex)
                .unwrap_or(default.red),
            green: raw
                .green
                .as_deref()
                .and_then(parse_hex)
                .unwrap_or(default.green),
            yellow: raw
                .yellow
                .as_deref()
                .and_then(parse_hex)
                .unwrap_or(default.yellow),
            blue: raw
                .blue
                .as_deref()
                .and_then(parse_hex)
                .unwrap_or(default.blue),
            cyan: raw
                .cyan
                .as_deref()
                .and_then(parse_hex)
                .unwrap_or(default.cyan),
            magenta: raw
                .magenta
                .as_deref()
                .and_then(parse_hex)
                .unwrap_or(default.magenta),
            is_dark,
        }
    }
}

fn parse_hex(hex_str: &str) -> Option<Color> {
    let clean = hex_str.trim().trim_start_matches('#');
    if clean.len() == 6 {
        let r = u8::from_str_radix(&clean[0..2], 16).ok()?;
        let g = u8::from_str_radix(&clean[2..4], 16).ok()?;
        let b = u8::from_str_radix(&clean[4..6], 16).ok()?;
        Some(Color::Rgb(r, g, b))
    } else {
        None
    }
}
