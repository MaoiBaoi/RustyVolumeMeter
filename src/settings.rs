#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use rustyvolumemeter_core::config::{load_settings, save_settings, AppSettings};
use rustyvolumemeter_core::platform::{notify_osd_settings_changed, run_settings_app, trigger_osd_test};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        let mut settings = load_settings();
        let mut changed = false;
        let mut test = false;

        for arg in &args {
            match arg.as_str() {
                "--gpu" => {
                    settings.use_gpu = true;
                    changed = true;
                }
                "--cpu" => {
                    settings.use_gpu = false;
                    changed = true;
                }
                "--no-refraction" => {
                    settings.disable_refraction = true;
                    changed = true;
                }
                "--refraction" => {
                    settings.disable_refraction = false;
                    changed = true;
                }
                "--gaming" => {
                    settings.gaming_mode = true;
                    changed = true;
                }
                "--no-gaming" => {
                    settings.gaming_mode = false;
                    changed = true;
                }
                "--live-blur" => {
                    settings.live_blur_mode = true;
                    changed = true;
                }
                "--no-live-blur" => {
                    settings.live_blur_mode = false;
                    changed = true;
                }
                "--reset" => {
                    settings = AppSettings::default();
                    changed = true;
                }
                "--test" => {
                    test = true;
                }
                "--show" => {
                    println!("{settings:?}");
                    return;
                }
                _ => {}
            }
        }

        if changed {
            save_settings(&settings);
            notify_osd_settings_changed();
        }
        if test {
            trigger_osd_test();
        }
        return;
    }

    run_settings_app();
}
