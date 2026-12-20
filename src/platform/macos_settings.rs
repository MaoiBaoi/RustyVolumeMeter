use std::io::{self, Write};
use std::process::Command;

use crate::config::{load_settings, save_settings, AppSettings};
use super::{notify_osd_settings_changed, trigger_osd_test};

pub fn run_settings_app() {
    let mut settings = load_settings();

    // If invoked on macOS desktop without TTY, offer native macOS AppleScript chooser
    if let Ok(output) = Command::new("osascript")
        .args([
            "-e",
            &format!(
                "choose from list {{\"Toggle Edge Refraction (currently {})\", \"Toggle Gaming Mode (currently {})\", \"Toggle Live Blur (currently {})\", \"Test OSD\", \"Reset Defaults\"}} with title \"RustyVolumeMeter Settings\" with prompt \"Choose an action:\"",
                !settings.disable_refraction,
                settings.gaming_mode,
                settings.live_blur_mode
            ),
        ])
        .output()
    {
        if output.status.success() {
            let choice = String::from_utf8_lossy(&output.stdout);
            if choice.contains("Toggle Edge Refraction") {
                settings.disable_refraction = !settings.disable_refraction;
                save_settings(&settings);
                notify_osd_settings_changed();
            } else if choice.contains("Toggle Gaming Mode") {
                settings.gaming_mode = !settings.gaming_mode;
                save_settings(&settings);
                notify_osd_settings_changed();
            } else if choice.contains("Toggle Live Blur") {
                settings.live_blur_mode = !settings.live_blur_mode;
                save_settings(&settings);
                notify_osd_settings_changed();
            } else if choice.contains("Test OSD") {
                trigger_osd_test();
            } else if choice.contains("Reset Defaults") {
                save_settings(&AppSettings::default());
                notify_osd_settings_changed();
            }
            return;
        }
    }

    // Fallback interactive terminal menu
    loop {
        println!("\n=== RustyVolumeMeter Settings (macOS) ===");
        println!("1) Remove edge refraction effect: {}", settings.disable_refraction);
        println!("2) Ultra Lightweight / Gaming Mode: {}", settings.gaming_mode);
        println!("3) Live-Blur backdrop: {}", settings.live_blur_mode);
        println!("4) Test OSD");
        println!("5) Reset Defaults");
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
            "3" => settings.live_blur_mode = !settings.live_blur_mode,
            "4" => {
                trigger_osd_test();
                continue;
            }
            "5" => settings = AppSettings::default(),
            "q" | "Q" | "" => break,
            _ => continue,
        }
        save_settings(&settings);
        notify_osd_settings_changed();
    }
}
