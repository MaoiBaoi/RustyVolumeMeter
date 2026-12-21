use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GestureDirection {
    Both,
    LeftOnly,
    RightOnly,
}

impl GestureDirection {
    pub fn as_str(self) -> &'static str {
        match self {
            GestureDirection::Both => "both",
            GestureDirection::LeftOnly => "left",
            GestureDirection::RightOnly => "right",
        }
    }

    pub fn parse(val: &str, default: Self) -> Self {
        match val.trim().trim_matches('"').trim_matches('\'').to_ascii_lowercase().as_str() {
            "both" | "all" | "left_right" => GestureDirection::Both,
            "left" | "ccw" => GestureDirection::LeftOnly,
            "right" | "cw" => GestureDirection::RightOnly,
            _ => default,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AppSettings {
    pub use_gpu: bool,
    pub disable_refraction: bool,
    pub gaming_mode: bool,
    pub auto_gaming_mode: bool,
    pub live_blur_mode: bool,
    pub start_with_windows: bool,
    pub hide_windows_osd: bool,
    pub gesture_enabled: bool,
    pub gesture_active_while_gaming: bool,
    pub gesture_strict_turns: bool,
    pub gesture_direction: GestureDirection,
    pub gesture_min_turns: u32,
    pub gesture_max_turns: u32,
    pub gesture_min_size_px: u32,
    pub gesture_max_size_px: u32,
    pub gesture_min_speed_px_s: u32,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            use_gpu: false,
            disable_refraction: false,
            gaming_mode: false,
            auto_gaming_mode: false,
            live_blur_mode: true,
            start_with_windows: true,
            hide_windows_osd: true,
            gesture_enabled: true,
            gesture_active_while_gaming: false,
            gesture_strict_turns: false,
            gesture_direction: GestureDirection::Both,
            gesture_min_turns: 2,
            gesture_max_turns: 3,
            gesture_min_size_px: 42,
            gesture_max_size_px: 520,
            gesture_min_speed_px_s: 220,
        }
    }
}

pub fn config_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            return PathBuf::from(appdata).join("RustyVolumeMeterCross");
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("RustyVolumeMeterCross");
        }
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
            if !xdg.is_empty() {
                return PathBuf::from(xdg).join("RustyVolumeMeterCross");
            }
        }
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join(".config").join("RustyVolumeMeterCross");
        }
    }
    std::env::temp_dir().join("RustyVolumeMeterCross")
}

pub fn config_file_path() -> PathBuf {
    config_dir().join("config.toml")
}

pub fn test_trigger_path() -> PathBuf {
    config_dir().join(".test_trigger")
}

pub fn config_modified_stamp() -> Option<SystemTime> {
    fs::metadata(config_file_path())
        .ok()
        .and_then(|m| m.modified().ok())
}

pub fn test_trigger_stamp() -> Option<SystemTime> {
    fs::metadata(test_trigger_path())
        .ok()
        .and_then(|m| m.modified().ok())
}

fn parse_bool(val: &str, default: bool) -> bool {
    match val.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" => true,
        "false" | "0" | "no" => false,
        _ => default,
    }
}

fn parse_u32(val: &str, default: u32, min: u32, max: u32) -> u32 {
    val.trim()
        .parse::<u32>()
        .map(|n| n.clamp(min, max))
        .unwrap_or(default)
}

pub fn load_settings() -> AppSettings {
    let mut settings = AppSettings::default();
    let path = config_file_path();
    let Ok(contents) = fs::read_to_string(&path) else {
        return settings;
    };

    for raw_line in contents.lines() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() || line.starts_with('[') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            match k.trim() {
                "use_gpu" => settings.use_gpu = parse_bool(v, settings.use_gpu),
                "disable_refraction" => {
                    settings.disable_refraction = parse_bool(v, settings.disable_refraction)
                }
                "gaming_mode" => settings.gaming_mode = parse_bool(v, settings.gaming_mode),
                "auto_gaming_mode" => {
                    settings.auto_gaming_mode = parse_bool(v, settings.auto_gaming_mode)
                }
                "live_blur_mode" => settings.live_blur_mode = parse_bool(v, settings.live_blur_mode),
                "start_with_windows" => {
                    settings.start_with_windows = parse_bool(v, settings.start_with_windows)
                }
                "hide_windows_osd" => {
                    settings.hide_windows_osd = parse_bool(v, settings.hide_windows_osd)
                }
                "gesture_enabled" => {
                    settings.gesture_enabled = parse_bool(v, settings.gesture_enabled)
                }
                "gesture_active_while_gaming" => {
                    settings.gesture_active_while_gaming =
                        parse_bool(v, settings.gesture_active_while_gaming)
                }
                "gesture_strict_turns" => {
                    settings.gesture_strict_turns = parse_bool(v, settings.gesture_strict_turns)
                }
                "gesture_direction" => {
                    settings.gesture_direction =
                        GestureDirection::parse(v, settings.gesture_direction)
                }
                "gesture_min_turns" => {
                    settings.gesture_min_turns = parse_u32(v, settings.gesture_min_turns, 1, 10)
                }
                "gesture_max_turns" => {
                    settings.gesture_max_turns = parse_u32(v, settings.gesture_max_turns, 1, 10)
                }
                "gesture_min_size_px" => {
                    settings.gesture_min_size_px =
                        parse_u32(v, settings.gesture_min_size_px, 20, 300)
                }
                "gesture_max_size_px" => {
                    settings.gesture_max_size_px =
                        parse_u32(v, settings.gesture_max_size_px, 80, 1200)
                }
                "gesture_min_speed_px_s" => {
                    settings.gesture_min_speed_px_s =
                        parse_u32(v, settings.gesture_min_speed_px_s, 50, 2000)
                }
                _ => {}
            }
        }
    }
    if settings.gesture_max_turns < settings.gesture_min_turns {
        settings.gesture_max_turns = settings.gesture_min_turns;
    }
    if settings.gesture_max_size_px < settings.gesture_min_size_px + 20 {
        settings.gesture_max_size_px = (settings.gesture_min_size_px + 20).min(1200);
    }
    settings
}

pub fn save_settings(s: &AppSettings) {
    let dir = config_dir();
    let _ = fs::create_dir_all(&dir);
    let toml = format!(
        "# RustyVolumeMeter Cross-Platform Configuration\n\
         use_gpu = {}\n\
         disable_refraction = {}\n\
         gaming_mode = {}\n\
         auto_gaming_mode = {}\n\
         live_blur_mode = {}\n\
         start_with_windows = {}\n\
         hide_windows_osd = {}\n\
         gesture_enabled = {}\n\
         gesture_active_while_gaming = {}\n\
         gesture_strict_turns = {}\n\
         gesture_direction = \"{}\"\n\
         gesture_min_turns = {}\n\
         gesture_max_turns = {}\n\
         gesture_min_size_px = {}\n\
         gesture_max_size_px = {}\n\
         gesture_min_speed_px_s = {}\n",
        s.use_gpu,
        s.disable_refraction,
        s.gaming_mode,
        s.auto_gaming_mode,
        s.live_blur_mode,
        s.start_with_windows,
        s.hide_windows_osd,
        s.gesture_enabled,
        s.gesture_active_while_gaming,
        s.gesture_strict_turns,
        s.gesture_direction.as_str(),
        s.gesture_min_turns,
        s.gesture_max_turns,
        s.gesture_min_size_px,
        s.gesture_max_size_px,
        s.gesture_min_speed_px_s
    );
    let _ = fs::write(config_file_path(), toml);
}

pub fn touch_test_trigger() {
    let dir = config_dir();
    let _ = fs::create_dir_all(&dir);
    let now_ns = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let _ = fs::write(test_trigger_path(), format!("{now_ns}\n"));
}
