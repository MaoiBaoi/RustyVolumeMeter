use std::io::{self, Write};
use std::process::Command;

use crate::config::{load_settings, log_file_path, save_settings, AppSettings, GestureDirection};
use super::linux::{apply_hide_kde_osd, apply_start_at_login};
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

    // Try desktop zenity checklist first if available on Linux desktop
    if let Ok(output) = Command::new("zenity")
        .args([
            "--list",
            "--checklist",
            "--title=RustyVolumeMeter Settings",
            "--text=Select active options:",
            "--column=Enabled",
            "--column=Option",
            "--column=Description",
            if settings.disable_refraction { "TRUE" } else { "FALSE" },
            "no-refraction",
            "Remove edge refraction effect",
            if settings.gaming_mode { "TRUE" } else { "FALSE" },
            "gaming-mode",
            "Ultra Lightweight / Gaming Mode",
            if settings.auto_gaming_mode { "TRUE" } else { "FALSE" },
            "auto-gaming",
            "Auto Gaming Mode (detect fullscreen X11)",
            if settings.live_blur_mode { "TRUE" } else { "FALSE" },
            "live-blur",
            "Live backdrop blur (X11)",
            if settings.start_with_windows { "TRUE" } else { "FALSE" },
            "autostart",
            "Start at login (XDG autostart)",
            if settings.hide_windows_osd { "TRUE" } else { "FALSE" },
            "hide-kde-osd",
            "Hide KDE Plasma volume OSD (KDE only)",
            if settings.gesture_enabled { "TRUE" } else { "FALSE" },
            "gesture-enabled",
            "Enable circle mouse gesture (X11)",
            if settings.debug_logging { "TRUE" } else { "FALSE" },
            "debug-log",
            "Enable debug logging (debug.log)",
        ])
        .output()
    {
        if output.status.success() {
            let selected = String::from_utf8_lossy(&output.stdout);
            settings.disable_refraction = selected.contains("no-refraction");
            settings.gaming_mode = selected.contains("gaming-mode");
            settings.auto_gaming_mode = selected.contains("auto-gaming");
            settings.live_blur_mode = selected.contains("live-blur");
            settings.start_with_windows = selected.contains("autostart");
            settings.hide_windows_osd = selected.contains("hide-kde-osd");
            settings.gesture_enabled = selected.contains("gesture-enabled");
            settings.debug_logging = selected.contains("debug-log");
            save_settings(&settings);
            apply_start_at_login(settings.start_with_windows);
            apply_hide_kde_osd(settings.hide_windows_osd);
            notify_osd_settings_changed();
            trigger_osd_test();
            return;
        }
    }

    // Fallback interactive terminal settings menu
    loop {
        println!("\n=== RustyVolumeMeter Settings (Linux) ===");
        println!("1) Remove edge refraction effect: {}", settings.disable_refraction);
        println!("2) Ultra Lightweight / Gaming Mode: {}", settings.gaming_mode);
        println!("3) Auto Gaming Mode (detect fullscreen X11): {}", settings.auto_gaming_mode);
        println!("4) Live-Blur backdrop (X11): {}", settings.live_blur_mode);
        println!("5) Start at login (XDG autostart): {}", settings.start_with_windows);
        println!("6) Hide KDE Plasma volume OSD (KDE only): {}", settings.hide_windows_osd);
        println!("7) Debug logging ({}): {}", log_file_path().display(), settings.debug_logging);
        println!("8) Enable circle mouse gesture (X11): {}", settings.gesture_enabled);
        println!("9) Cycle gesture direction: {}", settings.gesture_direction.as_str());
        println!("s) Cycle OSD scale (75-200%): {}%", settings.osd_scale_pct);
        println!("p) Reset OSD position & size (bottom-center, 100%)");
        println!("t) Test OSD");
        println!("r) Reset Defaults");
        println!("Note: Set exact osd_pos_x / osd_pos_y / osd_scale_pct in config.toml. Wayland blocks global gesture polling.");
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
            "6" => settings.hide_windows_osd = !settings.hide_windows_osd,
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
        apply_hide_kde_osd(settings.hide_windows_osd);
        notify_osd_settings_changed();
    }
}
