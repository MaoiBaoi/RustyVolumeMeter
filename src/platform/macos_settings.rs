use std::io::{self, Write};
use std::process::Command;

use crate::config::{load_settings, log_file_path, save_settings, AppSettings, GestureDirection};
use super::macos::apply_start_at_login;
use super::{notify_osd_settings_changed, trigger_osd_test};

fn cycle_direction(dir: GestureDirection) -> GestureDirection {
    match dir {
        GestureDirection::RightOnly => GestureDirection::LeftOnly,
        GestureDirection::LeftOnly => GestureDirection::Both,
        GestureDirection::Both => GestureDirection::RightOnly,
    }
}

fn cycle_scale(pct: u32) -> u32 {
    match pct {
        0..=87 => 100,
        88..=112 => 125,
        113..=137 => 150,
        138..=162 => 175,
        163..=187 => 200,
        _ => 75,
    }
}

pub fn run_settings_app() {
    let mut settings = load_settings();

    // If invoked on macOS desktop without TTY, offer native macOS AppleScript chooser
    if let Ok(output) = Command::new("osascript")
        .args([
            "-e",
            &format!(
                "choose from list {{\
                \"Toggle Edge Refraction (currently {})\", \
                \"Toggle Gaming Mode (currently {})\", \
                \"Toggle Auto Gaming Mode (currently {})\", \
                \"Toggle Live Blur (currently {})\", \
                \"Toggle Start at Login (currently {})\", \
                \"Toggle Hide Tray Icon (currently {})\", \
                \"Toggle Debug Logging (currently {})\", \
                \"Toggle Circle Gesture (currently {})\", \
                \"Cycle Gesture Direction (currently {})\", \
                \"Cycle OSD Size (currently {}%)\", \
                \"Reset Position & Size (bottom-center, 100%)\", \
                \"Test OSD\", \
                \"Reset Defaults\"}} with title \"RustyVolumeMeter Settings\" with prompt \"Choose an action:\"",
                !settings.disable_refraction,
                settings.gaming_mode,
                settings.auto_gaming_mode,
                settings.live_blur_mode,
                settings.start_with_windows,
                settings.hide_tray_icon,
                settings.debug_logging,
                settings.gesture_enabled,
                settings.gesture_direction.as_str(),
                settings.osd_scale_pct
            ),
        ])
        .output()
    {
        if output.status.success() {
            let choice = String::from_utf8_lossy(&output.stdout);
            if choice.contains("Toggle Edge Refraction") {
                settings.disable_refraction = !settings.disable_refraction;
            } else if choice.contains("Toggle Gaming Mode") {
                settings.gaming_mode = !settings.gaming_mode;
            } else if choice.contains("Toggle Auto Gaming Mode") {
                settings.auto_gaming_mode = !settings.auto_gaming_mode;
            } else if choice.contains("Toggle Live Blur") {
                settings.live_blur_mode = !settings.live_blur_mode;
            } else if choice.contains("Toggle Start at Login") {
                settings.start_with_windows = !settings.start_with_windows;
                apply_start_at_login(settings.start_with_windows);
            } else if choice.contains("Toggle Hide Tray Icon") {
                settings.hide_tray_icon = !settings.hide_tray_icon;
            } else if choice.contains("Toggle Debug Logging") {
                settings.debug_logging = !settings.debug_logging;
            } else if choice.contains("Toggle Circle Gesture") {
                settings.gesture_enabled = !settings.gesture_enabled;
            } else if choice.contains("Cycle Gesture Direction") {
                settings.gesture_direction = cycle_direction(settings.gesture_direction);
            } else if choice.contains("Cycle OSD Size") {
                settings.osd_scale_pct = cycle_scale(settings.osd_scale_pct);
            } else if choice.contains("Reset Position & Size") {
                settings.osd_pos_x = None;
                settings.osd_pos_y = None;
                settings.osd_scale_pct = 100;
            } else if choice.contains("Test OSD") {
                trigger_osd_test();
                return;
            } else if choice.contains("Reset Defaults") {
                settings = AppSettings::default();
                apply_start_at_login(settings.start_with_windows);
            } else {
                return;
            }
            save_settings(&settings);
            notify_osd_settings_changed();
            trigger_osd_test();
            return;
        }
    }

    // Fallback interactive terminal menu
    loop {
        println!("\n=== RustyVolumeMeter Settings (macOS) ===");
        println!("1) Remove edge refraction effect: {}", settings.disable_refraction);
        println!("2) Ultra Lightweight / Gaming Mode: {}", settings.gaming_mode);
        println!("3) Auto Gaming Mode (WIP on macOS): {}", settings.auto_gaming_mode);
        println!("4) Live-Blur backdrop: {}", settings.live_blur_mode);
        println!("5) Start at login (LaunchAgent): {}", settings.start_with_windows);
        println!("6) Hide menu bar tray icon: {}", settings.hide_tray_icon);
        println!("7) Debug logging ({}): {}", log_file_path().display(), settings.debug_logging);
        println!("8) Enable circle mouse gesture: {}", settings.gesture_enabled);
        println!("9) Cycle gesture direction: {}", settings.gesture_direction.as_str());
        println!("s) Cycle OSD scale (75-200%): {}%", settings.osd_scale_pct);
        println!("p) Reset OSD position & size (bottom-center, 100%)");
        println!("t) Test OSD");
        println!("r) Reset Defaults");
        println!("Note: Set exact osd_pos_x / osd_pos_y / osd_scale_pct in config.toml. Per-app mixer & drag overlay are Windows-only for now.");
        println!("q) Quit");
        print!("Select: ");
        let _ = io::stdout().flush();

        let mut line = String::new();
        if io::stdin().read_line(&mut line).is_err() {
            break;
        }
        match line.trim() {
            "1" => settings.disable_refraction = !settings.disable_refraction,
            "2" => settings.gaming_mode = !settings.gaming_mode,
            "3" => settings.auto_gaming_mode = !settings.auto_gaming_mode,
            "4" => settings.live_blur_mode = !settings.live_blur_mode,
            "5" => settings.start_with_windows = !settings.start_with_windows,
            "6" => settings.hide_tray_icon = !settings.hide_tray_icon,
            "7" => settings.debug_logging = !settings.debug_logging,
            "8" => settings.gesture_enabled = !settings.gesture_enabled,
            "9" => settings.gesture_direction = cycle_direction(settings.gesture_direction),
            "s" | "S" => settings.osd_scale_pct = cycle_scale(settings.osd_scale_pct),
            "p" | "P" => {
                settings.osd_pos_x = None;
                settings.osd_pos_y = None;
                settings.osd_scale_pct = 100;
            }
            "t" | "T" => {
                trigger_osd_test();
                continue;
            }
            "r" | "R" => settings = AppSettings::default(),
            "q" | "Q" | "" => break,
            _ => continue,
        }
        save_settings(&settings);
        apply_start_at_login(settings.start_with_windows);
        notify_osd_settings_changed();
    }
}
