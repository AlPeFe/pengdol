use serde::Deserialize;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgba {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}

impl Rgba {
    pub fn parse_hex(hex: &str, fallback: Self) -> Self {
        let s = hex.trim().trim_start_matches('#');
        match s.len() {
            6 => {
                let r = u8::from_str_radix(&s[0..2], 16).ok();
                let g = u8::from_str_radix(&s[2..4], 16).ok();
                let b = u8::from_str_radix(&s[4..6], 16).ok();
                if let (Some(r), Some(g), Some(b)) = (r, g, b) {
                    return Self {
                        r: r as f64 / 255.0,
                        g: g as f64 / 255.0,
                        b: b as f64 / 255.0,
                        a: 1.0,
                    };
                }
                fallback
            }
            8 => {
                let r = u8::from_str_radix(&s[0..2], 16).ok();
                let g = u8::from_str_radix(&s[2..4], 16).ok();
                let b = u8::from_str_radix(&s[4..6], 16).ok();
                let a = u8::from_str_radix(&s[6..8], 16).ok();
                if let (Some(r), Some(g), Some(b), Some(a)) = (r, g, b, a) {
                    return Self {
                        r: r as f64 / 255.0,
                        g: g as f64 / 255.0,
                        b: b as f64 / 255.0,
                        a: a as f64 / 255.0,
                    };
                }
                fallback
            }
            _ => fallback,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Appearance {
    pub scale: f64,
    pub radius: f64,
    pub inner_radius: f64,
    pub shape: String,
    pub palette: Vec<String>,
    pub background_color: String,
    pub hover_color: String,
    pub accent_color: String,
    pub border_color: String,
    pub glow_color: String,
    pub text_color: String,
    pub font: String,
    pub icon_font: String,
    pub show_mascot: bool,
    pub mascot_image: Option<String>,
    pub dim_screen: f64,
    pub show_orbit_ring: bool,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            scale: 1.0,
            radius: 92.0,
            inner_radius: 48.0,
            shape: "capsule".to_string(),
            palette: vec![
                "#f7dc6f".to_string(),
                "#9ab16c".to_string(),
                "#f7b7d2".to_string(),
                "#b9cef2".to_string(),
                "#f6b88e".to_string(),
                "#8fd3c8".to_string(),
                "#c5b3f6".to_string(),
                "#e8958f".to_string(),
            ],
            background_color: "#16181fed".to_string(),
            hover_color: "#f4f2ecfa".to_string(),
            accent_color: "#14161c".to_string(),
            border_color: "#ffffff26".to_string(),
            glow_color: "#f7dc6f".to_string(),
            text_color: "#f4f2ec".to_string(),
            font: "Sans Bold 10.5".to_string(),
            icon_font: "Sans 13".to_string(),
            show_mascot: false,
            mascot_image: None,
            dim_screen: 0.22,
            show_orbit_ring: false,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Exec(String),
    Url(String),
    Copy(String),
    #[serde(skip)]
    OpenConfig,
}

#[derive(Debug, Clone, Deserialize)]
pub struct MenuItem {
    pub label: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub action: Option<Action>,
    #[serde(default)]
    pub submenu: Vec<MenuItem>,
}

impl MenuItem {
    pub fn is_submenu(&self) -> bool {
        !self.submenu.is_empty()
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub appearance: Appearance,
    #[serde(default)]
    pub items: Vec<MenuItem>,
}

pub const DEFAULT_CONFIG_TOML: &str = r##"# 펭돌 (Pengdol) - Menú radial ligero para KDE Plasma Wayland
# Edita este archivo libremente; los cambios se aplican al instante en el siguiente click.

[appearance]
scale = 1.0
radius = 92.0
inner_radius = 48.0
shape = "capsule"
palette = ["#f7dc6f", "#9ab16c", "#f7b7d2", "#b9cef2", "#f6b88e", "#8fd3c8", "#c5b3f6", "#e8958f"]
background_color = "#16181fed"
hover_color = "#f4f2ecfa"
accent_color = "#14161c"
border_color = "#ffffff26"
glow_color = "#f7dc6f"
text_color = "#f4f2ec"
font = "Sans Bold 10.5"
icon_font = "Sans 13"
show_mascot = false
dim_screen = 0.22
show_orbit_ring = false

[[items]]
label = "Terminal"
icon = "⌘"
action = { exec = "konsole" }

[[items]]
label = "Navegador"
icon = "◎"
action = { exec = "firefox" }

[[items]]
label = "Archivos"
icon = "▤"
action = { exec = "dolphin" }

[[items]]
label = "Captura"
icon = "◫"
action = { exec = "spectacle -r" }

[[items]]
label = "Sistema"
icon = "◈"

  [[items.submenu]]
  label = "Bloquear"
  icon = "⊘"
  action = { exec = "loginctl lock-session" }

  [[items.submenu]]
  label = "Monitor"
  icon = "◩"
  action = { exec = "plasma-systemmonitor" }

  [[items.submenu]]
  label = "Config"
  icon = "✎"
  action = { exec = "xdg-open \"$HOME/.config/pengdol/config.toml\"" }

[[items]]
label = "Snippets"
icon = "✦"

  [[items.submenu]]
  label = "Fecha hoy"
  icon = "◷"
  action = { exec = "qdbus6 org.kde.klipper /klipper setClipboardContents \"$(date +%Y-%m-%d)\"" }

  [[items.submenu]]
  label = "GitHub"
  icon = "↗"
  action = { url = "https://github.com" }

  [[items.submenu]]
  label = "Saludo"
  icon = "◦"
  action = { copy = "Hola desde Pengdol" }
"##;

pub fn default_config_path() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME")
        && !xdg.trim().is_empty()
    {
        return PathBuf::from(xdg).join("pengdol").join("config.toml");
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home)
        .join(".config")
        .join("pengdol")
        .join("config.toml")
}

pub fn ensure_default_config(path: &Path) -> Result<bool, String> {
    if path.exists() {
        return Ok(false);
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("No se pudo crear {}: {e}", parent.display()))?;
    }
    fs::write(path, DEFAULT_CONFIG_TOML)
        .map_err(|e| format!("No se pudo escribir {}: {e}", path.display()))?;
    Ok(true)
}

pub fn load_config(custom_path: Option<&Path>) -> Result<Config, String> {
    let path = custom_path
        .map(PathBuf::from)
        .unwrap_or_else(default_config_path);

    if custom_path.is_none() && !path.exists() {
        ensure_default_config(&path)?;
    }

    let raw = fs::read_to_string(&path)
        .map_err(|e| format!("No se pudo leer {}: {e}", path.display()))?;
    let cfg: Config =
        toml::from_str(&raw).map_err(|e| format!("Error de sintaxis en {}: {e}", path.display()))?;

    if cfg.items.is_empty() {
        return Err(format!("{} no define ningún [[items]]", path.display()));
    }
    Ok(cfg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_toml_parses_cleanly() {
        let cfg: Config = toml::from_str(DEFAULT_CONFIG_TOML).expect("default config must parse");
        assert!(cfg.items.len() >= 5);
        assert!(!cfg.appearance.show_mascot);
        let sistema = cfg.items.iter().find(|i| i.label == "Sistema").unwrap();
        assert!(sistema.is_submenu());
    }

    #[test]
    fn hex_color_parsing_works() {
        let fallback = Rgba {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 1.0,
        };
        let c = Rgba::parse_hex("#ff800080", fallback);
        assert!((c.r - 1.0).abs() < 1e-3);
        assert!((c.g - 128.0 / 255.0).abs() < 1e-3);
        assert!((c.b - 0.0).abs() < 1e-3);
        assert!((c.a - 128.0 / 255.0).abs() < 1e-3);
    }
}
