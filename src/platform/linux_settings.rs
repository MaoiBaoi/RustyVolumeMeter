use std::io::{self, Write};
use std::process::Command;

use crate::config::{load_settings, save_settings, AppSettings};
use super::linux::{apply_hide_kde_osd, apply_start_at_login};
use super::{notify_osd_settings_changed, trigger_osd_test};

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
            if settings.live_blur_mode { "TRUE" } else { "FALSE" },
            "live-blur",
            "Live backdrop blur (X11)",
            if settings.start_with_windows { "TRUE" } else { "FALSE" },
            "autostart",
            "Start at login (XDG autostart)",
            if settings.hide_windows_osd { "TRUE" } else { "FALSE" },
            "hide-kde-osd",
            "Hide KDE Plasma volume OSD (KDE only)",
        ])
        .output()
    {
        if output.status.success() {
            let selected = String::from_utf8_lossy(&output.stdout);
            settings.disable_refraction = selected.contains("no-refraction");
            settings.gaming_mode = selected.contains("gaming-mode");
            settings.live_blur_mode = selected.contains("live-blur");
            settings.start_with_windows = selected.contains("autostart");
            settings.hide_windows_osd = selected.contains("hide-kde-osd");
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
        println!("3) Live-Blur backdrop (X11): {}", settings.live_blur_mode);
        println!("4) Start at login (XDG autostart): {}", settings.start_with_windows);
        println!("5) Hide KDE Plasma volume OSD (KDE only): {}", settings.hide_windows_osd);
        println!("6) Test OSD");
        println!("7) Reset Defaults");
        println!("Note: GNOME uses extensions for OSD hiding; Sway/Hyprland/i3 have no built-in OSD.");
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
            "4" => settings.start_with_windows = !settings.start_with_windows,
            "5" => settings.hide_windows_osd = !settings.hide_windows_osd,
            "6" => {
                trigger_osd_test();
                continue;
            }
            "7" => settings = AppSettings::default(),
            "q" | "Q" | "" => break,
            _ => continue,
        }
        save_settings(&settings);
        apply_start_at_login(settings.start_with_windows);
        apply_hide_kde_osd(settings.hide_windows_osd);
        notify_osd_settings_changed();
    }
}
