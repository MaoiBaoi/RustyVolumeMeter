use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static DEBUG_LOGGING_ENABLED: AtomicBool = AtomicBool::new(false);
const MAX_LOG_BYTES: u64 = 1024 * 1024; // 1 MB rotation cap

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
    pub hide_tray_icon: bool,
    pub debug_logging: bool,
    pub osd_pos_x: Option<i32>,
    pub osd_pos_y: Option<i32>,
    pub osd_scale_pct: u32,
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
            hide_tray_icon: false,
            debug_logging: false,
            osd_pos_x: None,
            osd_pos_y: None,
            osd_scale_pct: 100,
            gesture_enabled: true,
            gesture_active_while_gaming: false,
            gesture_strict_turns: false,
            gesture_direction: GestureDirection::RightOnly,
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

pub fn log_file_path() -> PathBuf {
    config_dir().join("debug.log")
}

pub fn set_debug_logging_enabled(enabled: bool) {
    DEBUG_LOGGING_ENABLED.store(enabled, Ordering::Release);
}

pub fn is_debug_logging_enabled() -> bool {
    DEBUG_LOGGING_ENABLED.load(Ordering::Acquire)
}

fn format_utc_timestamp() -> String {
    let dur = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let secs = dur.as_secs();
    let ms = dur.subsec_millis();
    // Howard Hinnant civil-from-days algorithm (zero external crates).
    let days = (secs / 86_400) as i64;
    let sod = secs % 86_400;
    let h = sod / 3600;
    let m = (sod % 3600) / 60;
    let s = sod % 60;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let yr = if mo <= 2 { y + 1 } else { y };
    format!("{yr:04}-{mo:02}-{d:02} {h:02}:{m:02}:{s:02}.{ms:03}Z")
}

fn append_log_to(path: &PathBuf, line: &str) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(meta) = fs::metadata(path) {
        if meta.len() >= MAX_LOG_BYTES {
            let old = path.with_extension("log.old");
            let _ = fs::remove_file(&old);
            let _ = fs::rename(path, &old);
        }
    }
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{line}");
    }
}

pub fn log_line(tag: &str, msg: &str) {
    if !is_debug_logging_enabled() {
        return;
    }
    let ts = format_utc_timestamp();
    append_log_to(&log_file_path(), &format!("[{ts}] [{tag}] {msg}"));
}

pub fn install_panic_hook() {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let ts = format_utc_timestamp();
        let target = if is_debug_logging_enabled() {
            log_file_path()
        } else {
            config_dir().join("crash.log")
        };
        append_log_to(&target, &format!("[{ts}] [PANIC] {info}"));
        prev(info);
    }));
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

fn parse_opt_i32(val: &str) -> Option<i32> {
    let t = val.trim().trim_matches('"').trim_matches('\'');
    if t.is_empty() || t.eq_ignore_ascii_case("auto") || t.eq_ignore_ascii_case("none") || t.eq_ignore_ascii_case("default") {
        None
    } else {
        t.parse::<i32>().ok()
    }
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
                "hide_tray_icon" => {
                    settings.hide_tray_icon = parse_bool(v, settings.hide_tray_icon)
                }
                "debug_logging" => {
                    settings.debug_logging = parse_bool(v, settings.debug_logging)
                }
                "osd_pos_x" => settings.osd_pos_x = parse_opt_i32(v),
                "osd_pos_y" => settings.osd_pos_y = parse_opt_i32(v),
                "osd_scale_pct" => {
                    settings.osd_scale_pct = parse_u32(v, settings.osd_scale_pct, 70, 200)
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
    let osd_x_str = s
        .osd_pos_x
        .map(|v| v.to_string())
        .unwrap_or_else(|| "auto".to_string());
    let osd_y_str = s
        .osd_pos_y
        .map(|v| v.to_string())
        .unwrap_or_else(|| "auto".to_string());
    let toml = format!(
        "# RustyVolumeMeter Cross-Platform Configuration\n\
         use_gpu = {}\n\
         disable_refraction = {}\n\
         gaming_mode = {}\n\
         auto_gaming_mode = {}\n\
         live_blur_mode = {}\n\
         start_with_windows = {}\n\
         hide_windows_osd = {}\n\
         hide_tray_icon = {}\n\
         debug_logging = {}\n\
         osd_pos_x = {}\n\
         osd_pos_y = {}\n\
         osd_scale_pct = {}\n\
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
        s.hide_tray_icon,
        s.debug_logging,
        osd_x_str,
        osd_y_str,
        s.osd_scale_pct.clamp(70, 200),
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
