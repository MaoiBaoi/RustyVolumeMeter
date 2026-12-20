#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use rustyvolumemeter_core::{config, core, platform};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() >= 3 && args[1] == "--preview" {
        if let Err(err) = core::render_preview_to_file(&args[2], config::load_settings()) {
            eprintln!("Failed to render preview: {err}");
            std::process::exit(1);
        }
        return;
    }

    platform::run_osd_app();
}
