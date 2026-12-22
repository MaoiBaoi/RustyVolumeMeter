#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AudioSnapshot {
    pub volume: f32,
    pub muted: bool,
}

/// Pluggable audio source abstraction (WASAPI, CoreAudio, PipeWire/PulseAudio,
/// or optional adapters such as a VoiceMeeter Remote API backend).
#[allow(dead_code)]
pub trait AudioBackend {
    fn name(&self) -> &'static str;
    fn current(&self) -> AudioSnapshot;
    fn set_volume(&self, volume: f32);
    fn toggle_mute(&self);
}

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
mod windows_mixer;
#[cfg(target_os = "windows")]
mod windows_placement;
#[cfg(target_os = "windows")]
mod windows_settings;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
mod macos_settings;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
mod linux_settings;

pub fn run_osd_app() {
    #[cfg(target_os = "windows")]
    windows::run_osd_app();

    #[cfg(target_os = "macos")]
    macos::run_osd_app();

    #[cfg(target_os = "linux")]
    linux::run_osd_app();
}

pub fn run_settings_app() {
    #[cfg(target_os = "windows")]
    windows_settings::run_settings_app();

    #[cfg(target_os = "macos")]
    macos_settings::run_settings_app();

    #[cfg(target_os = "linux")]
    linux_settings::run_settings_app();
}

pub fn notify_osd_settings_changed() -> bool {
    #[cfg(target_os = "windows")]
    {
        return windows::notify_osd_settings_changed();
    }
    #[cfg(not(target_os = "windows"))]
    {
        // Config file timestamp change is picked up live by macOS/Linux event loops.
        true
    }
}

pub fn trigger_osd_test() -> bool {
    crate::config::touch_test_trigger();
    #[cfg(target_os = "windows")]
    {
        return windows::trigger_osd_test();
    }
    #[cfg(not(target_os = "windows"))]
    {
        true
    }
}

pub fn quit_osd() -> bool {
    #[cfg(target_os = "windows")]
    {
        return windows::quit_osd();
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

pub fn toggle_osd_placement() -> bool {
    #[cfg(target_os = "windows")]
    {
        return windows::toggle_osd_placement();
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

pub fn is_osd_placement_active() -> bool {
    #[cfg(target_os = "windows")]
    {
        return windows::is_osd_placement_active();
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}
