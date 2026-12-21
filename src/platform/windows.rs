use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex};

use windows::core::{implement, w, GUID, PCWSTR};
use windows::Win32::Foundation::{
    COLORREF, ERROR_ALREADY_EXISTS, GetLastError, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT,
    SIZE, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, GetMonitorInfoW,
    MonitorFromWindow, ReleaseDC, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, MONITORINFO,
    MONITOR_DEFAULTTONEAREST, SRCCOPY,
};
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
};
use windows::Win32::Media::Audio::{
    eMultimedia, eRender, EDataFlow, ERole, IMMDeviceEnumerator, IMMNotificationClient,
    IMMNotificationClient_Impl, MMDeviceEnumerator, AUDIO_VOLUME_NOTIFICATION_DATA, DEVICE_STATE,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
    COINIT_MULTITHREADED,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
    KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, ReleaseCapture, SetCapture, VK_LBUTTON, VK_RBUTTON,
};
use windows::Win32::UI::Shell::{
    SHQueryUserNotificationState, Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD,
    NIM_DELETE, NOTIFYICONDATAW, QUNS_BUSY, QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DispatchMessageW,
    FindWindowExW, FindWindowW, GetClassNameW, GetCursorPos, GetForegroundWindow, GetMessageW,
    GetSystemMetrics, GetWindowRect, GetWindowThreadProcessId, IsWindow, IsWindowVisible,
    KillTimer, LoadCursorW, LoadIconW,
    LoadImageW, PeekMessageW, PostMessageW, PostQuitMessage, RegisterClassExW, SendMessageW,
    SetCursor, SetForegroundWindow, SetProcessDPIAware, SetTimer, SetWindowDisplayAffinity,
    ShowWindow, SystemParametersInfoW, TrackPopupMenu, TranslateMessage, UpdateLayeredWindow,
    CS_HREDRAW, CS_VREDRAW, HICON, ICON_BIG, ICON_SMALL, IDC_ARROW, IDI_INFORMATION, IMAGE_ICON,
    LR_DEFAULTCOLOR, MA_NOACTIVATE, MF_CHECKED, MF_STRING, MF_UNCHECKED, MSG, PM_NOREMOVE,
    SM_CXICON, SM_CXSCREEN, SM_CXSMICON, SM_CXVIRTUALSCREEN, SM_CYICON, SM_CYSCREEN, SM_CYSMICON,
    SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SPI_GETWORKAREA, SW_HIDE,
    SW_SHOWNOACTIVATE, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, TPM_BOTTOMALIGN,
    TPM_LEFTALIGN, ULW_ALPHA, WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WM_APP, WM_CAPTURECHANGED,
    WM_COMMAND, WM_DESTROY, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_RBUTTONUP, WM_SETCURSOR, WM_SETICON, WM_TIMER, WNDCLASSEXW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::config::{load_settings, save_settings};
use crate::core::gesture::CircleGestureDetector;
use crate::core::mixer_ui::{
    hit_test_mixer, is_over_scrollbar, mixer_expanded_height_for_apps, render_mixer_frame_cached,
    scroll_index_for_mixer_y, volume_for_mixer_x, AppAudioItem, MixerBlurCache, MixerHit,
    MAX_VISIBLE_APPS, MIXER_MAX_CANVAS_H, MIXER_OX, MIXER_OY, MIXER_W,
};
use crate::core::{
    OsdEngine, BAR_H, BAR_W, BAR_X, BAR_Y, BG_H, BG_PAD, BG_W, CANVAS_H, CANVAS_W, PILL_H, PILL_W,
};
use super::windows_mixer::WindowsMixer;

const OSD_CLASS: PCWSTR = w!("RustyVolumeMeterCrossOsdWnd");
const WM_APP_AUDIO: u32 = WM_APP + 1;
const WM_APP_DEVICE_CHANGED: u32 = WM_APP + 2;
const WM_APP_TRAY: u32 = WM_APP + 3;
const WM_APP_SETTINGS_CHANGED: u32 = WM_APP + 10;
const WM_APP_TEST_OSD: u32 = WM_APP + 11;

const TIMER_ANIM_ID: usize = 1;
const TIMER_GESTURE_ID: usize = 2;
const TIMER_HIDE_OSD_ID: usize = 3;
const GESTURE_POLL_MS: u32 = 30;
const HIDE_OSD_POLL_MS: u32 = 80;
const HIDE_OSD_BURST_MS: u64 = 1200;
const CMD_EXIT: usize = 1001;
const CMD_TOGGLE_BLUR: usize = 1002;
const CMD_SETTINGS: usize = 1003;

const SELF_EVENT_CONTEXT: GUID = GUID::from_u128(0x9E2450E8_4F92_4867_8F59_81A746368F12);

unsafe fn is_game_or_fullscreen_active() -> bool {
    if let Ok(state) = SHQueryUserNotificationState() {
        if state == QUNS_RUNNING_D3D_FULL_SCREEN || state == QUNS_BUSY {
            return true;
        }
    }
    let fg = GetForegroundWindow();
    if fg.0.is_null() {
        return false;
    }
    let mut cls_buf = [0u16; 64];
    let len = GetClassNameW(fg, &mut cls_buf) as usize;
    if len > 0 {
        let cls = &cls_buf[..len];
        let eq = |name: &str| {
            cls.len() == name.len()
                && cls.iter().zip(name.bytes()).all(|(&u, b)| u == b as u16)
        };
        if eq("Progman") || eq("WorkerW") || eq("Shell_TrayWnd") || eq("Shell_SecondaryTrayWnd") {
            return false;
        }
    }
    let mut wr = RECT::default();
    if GetWindowRect(fg, &mut wr).is_err() {
        return false;
    }
    let mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
    if mon.0.is_null() {
        return false;
    }
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if !GetMonitorInfoW(mon, &mut mi).as_bool() {
        return false;
    }
    let mr = mi.rcMonitor;
    wr.left <= mr.left && wr.top <= mr.top && wr.right >= mr.right && wr.bottom >= mr.bottom
}

pub fn find_osd_window() -> Option<HWND> {
    unsafe { FindWindowW(OSD_CLASS, None).ok().filter(|h| !h.0.is_null()) }
}

pub fn notify_osd_settings_changed() -> bool {
    if let Some(hwnd) = find_osd_window() {
        unsafe {
            let _ = PostMessageW(hwnd, WM_APP_SETTINGS_CHANGED, WPARAM(0), LPARAM(0));
        }
        true
    } else {
        false
    }
}

pub fn trigger_osd_test() -> bool {
    if let Some(hwnd) = find_osd_window() {
        unsafe {
            let _ = PostMessageW(hwnd, WM_APP_TEST_OSD, WPARAM(0), LPARAM(0));
        }
        true
    } else {
        false
    }
}

/// Registers or removes `RustyVolumeMeter.exe` under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
/// Version-adaptive Microsoft volume OSD hider (same Win32 window-class approach
/// as HideVolumeOSD: Win10 `NativeHWNDHost`/`DirectUIHWND` and Win11 22H2-26H2
/// `XamlExplorerHostIslandWindow` filtered strictly to compact flyout dimensions).
struct WindowsOsdHider {
    hidden_hwnds: Vec<isize>,
}

impl WindowsOsdHider {
    const fn new() -> Self {
        Self {
            hidden_hwnds: Vec::new(),
        }
    }

    unsafe fn hide_hwnd(&mut self, hwnd: HWND) {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == std::process::id() {
            return;
        }
        if !IsWindowVisible(hwnd).as_bool() {
            return;
        }
        let _ = ShowWindow(hwnd, SW_HIDE);
        let raw = hwnd.0 as isize;
        if !self.hidden_hwnds.contains(&raw) {
            self.hidden_hwnds.push(raw);
        }
    }

    unsafe fn hide_if_found(&mut self) {
        // 1. Windows 10 / legacy shell flyout: NativeHWNDHost -> DirectUIHWND
        let mut prev = HWND::default();
        while let Ok(hwnd) = FindWindowExW(HWND::default(), prev, w!("NativeHWNDHost"), None) {
            if hwnd.0.is_null() {
                break;
            }
            prev = hwnd;
            let has_dui = FindWindowExW(hwnd, HWND::default(), w!("DirectUIHWND"), None)
                .map(|h| !h.0.is_null())
                .unwrap_or(false);
            if has_dui {
                let mut rc = RECT::default();
                if GetWindowRect(hwnd, &mut rc).is_ok() {
                    let w = rc.right - rc.left;
                    let h = rc.bottom - rc.top;
                    if w > 0 && w <= 420 && h > 0 && h <= 260 {
                        self.hide_hwnd(hwnd);
                    }
                }
            }
        }

        // 2. Windows 11 (22H2-26H2) XAML island flyout: strictly capped to compact OSD size
        let mut prev = HWND::default();
        while let Ok(hwnd) =
            FindWindowExW(HWND::default(), prev, w!("XamlExplorerHostIslandWindow"), None)
        {
            if hwnd.0.is_null() {
                break;
            }
            prev = hwnd;
            let has_bridge = FindWindowExW(
                hwnd,
                HWND::default(),
                w!("Windows.UI.Composition.DesktopWindowContentBridge"),
                None,
            )
            .map(|h| !h.0.is_null())
            .unwrap_or(false)
                || FindWindowExW(hwnd, HWND::default(), w!("DesktopWindowXamlSource"), None)
                    .map(|h| !h.0.is_null())
                    .unwrap_or(false);
            if has_bridge {
                let mut rc = RECT::default();
                if GetWindowRect(hwnd, &mut rc).is_ok() {
                    let w = rc.right - rc.left;
                    let h = rc.bottom - rc.top;
                    if w > 0 && w <= 440 && h > 0 && h <= 180 {
                        self.hide_hwnd(hwnd);
                    }
                }
            }
        }
    }

    unsafe fn restore_all(&mut self) {
        for raw in self.hidden_hwnds.drain(..) {
            let hwnd = HWND(raw as *mut c_void);
            if IsWindow(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            }
        }
    }
}

unsafe fn sync_hide_osd_timer(hwnd: HWND, enabled: bool) {
    if enabled {
        let _ = SetTimer(hwnd, TIMER_HIDE_OSD_ID, HIDE_OSD_POLL_MS, None);
    } else {
        let _ = KillTimer(hwnd, TIMER_HIDE_OSD_ID);
    }
}

pub fn apply_start_with_windows(enabled: bool) {
    let run_key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    let value_name = w!("RustyVolumeMeter");
    unsafe {
        let mut hkey = HKEY::default();
        let status = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            run_key,
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut hkey,
            None,
        );
        if status.is_err() || hkey.is_invalid() {
            return;
        }
        if enabled {
            if let Ok(cur_exe) = std::env::current_exe() {
                let target_exe = cur_exe
                    .parent()
                    .map(|dir| dir.join("RustyVolumeMeter.exe"))
                    .filter(|p| p.exists())
                    .unwrap_or(cur_exe);
                let cmd = format!("\"{}\"", target_exe.display());
                let wide: Vec<u16> = cmd.encode_utf16().chain(std::iter::once(0)).collect();
                let bytes = std::slice::from_raw_parts(
                    wide.as_ptr() as *const u8,
                    wide.len() * std::mem::size_of::<u16>(),
                );
                let _ = RegSetValueExW(hkey, value_name, 0, REG_SZ, Some(bytes));
            }
        } else {
            let _ = RegDeleteValueW(hkey, value_name);
        }
        let _ = RegCloseKey(hkey);
    }
}

struct SharedAudioState {
    hwnd: AtomicIsize,
    pending_notify: AtomicBool,
    latest_vol: AtomicU32,
    latest_muted: AtomicBool,
    worker_lock: Mutex<WorkerCmd>,
    worker_cv: Condvar,
    endpoint: Mutex<Option<EndpointHolder>>,
}

struct WorkerCmd {
    set_vol: Option<f32>,
    toggle_mute: bool,
    stop: bool,
}

struct EndpointHolder(IAudioEndpointVolume);
unsafe impl Send for EndpointHolder {}

#[implement(IAudioEndpointVolumeCallback)]
struct VolumeCallback {
    shared: Arc<SharedAudioState>,
}

impl IAudioEndpointVolumeCallback_Impl for VolumeCallback_Impl {
    fn OnNotify(&self, pnotify: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> windows::core::Result<()> {
        if pnotify.is_null() {
            return Ok(());
        }
        unsafe {
            let data = &*pnotify;
            if data.guidEventContext == SELF_EVENT_CONTEXT {
                return Ok(());
            }
            self.shared
                .latest_vol
                .store(data.fMasterVolume.to_bits(), Ordering::Release);
            self.shared
                .latest_muted
                .store(data.bMuted.as_bool(), Ordering::Release);
            if !self.shared.pending_notify.swap(true, Ordering::AcqRel) {
                let raw_hwnd = self.shared.hwnd.load(Ordering::Acquire);
                if raw_hwnd != 0 {
                    let _ = PostMessageW(
                        HWND(raw_hwnd as *mut c_void),
                        WM_APP_AUDIO,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
        }
        Ok(())
    }
}

#[implement(IMMNotificationClient)]
struct DeviceNotificationClient {
    shared: Arc<SharedAudioState>,
}

impl IMMNotificationClient_Impl for DeviceNotificationClient_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnDefaultDeviceChanged(
        &self,
        flow: EDataFlow,
        role: ERole,
        _: &PCWSTR,
    ) -> windows::core::Result<()> {
        if flow == eRender && role == eMultimedia {
            let raw_hwnd = self.shared.hwnd.load(Ordering::Acquire);
            if raw_hwnd != 0 {
                unsafe {
                    let _ = PostMessageW(
                        HWND(raw_hwnd as *mut c_void),
                        WM_APP_DEVICE_CHANGED,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
        }
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> windows::core::Result<()> {
        Ok(())
    }
}

struct AudioController {
    shared: Arc<SharedAudioState>,
    enumerator: IMMDeviceEnumerator,
    endpoint_cb: IAudioEndpointVolumeCallback,
    notify_client: IMMNotificationClient,
    registered_endpoint: Option<IAudioEndpointVolume>,
}

impl AudioController {
    unsafe fn new(hwnd: HWND) -> windows::core::Result<Self> {
        let shared = Arc::new(SharedAudioState {
            hwnd: AtomicIsize::new(hwnd.0 as isize),
            pending_notify: AtomicBool::new(false),
            latest_vol: AtomicU32::new(0.5f32.to_bits()),
            latest_muted: AtomicBool::new(false),
            worker_lock: Mutex::new(WorkerCmd {
                set_vol: None,
                toggle_mute: false,
                stop: false,
            }),
            worker_cv: Condvar::new(),
            endpoint: Mutex::new(None),
        });

        let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let notify_client: IMMNotificationClient = DeviceNotificationClient {
            shared: Arc::clone(&shared),
        }
        .into();
        enumerator.RegisterEndpointNotificationCallback(&notify_client)?;

        let endpoint_cb: IAudioEndpointVolumeCallback = VolumeCallback {
            shared: Arc::clone(&shared),
        }
        .into();

        let worker_shared = Arc::clone(&shared);
        std::thread::spawn(move || {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            loop {
                let (vol_req, mute_req) = {
                    let mut guard = worker_shared.worker_lock.lock().unwrap();
                    while !guard.stop && guard.set_vol.is_none() && !guard.toggle_mute {
                        guard = worker_shared.worker_cv.wait(guard).unwrap();
                    }
                    if guard.stop {
                        break;
                    }
                    let v = guard.set_vol.take();
                    let m = guard.toggle_mute;
                    guard.toggle_mute = false;
                    (v, m)
                };

                if let Some(v) = vol_req {
                    let guard = worker_shared.endpoint.lock().unwrap();
                    if let Some(ref ep) = *guard {
                        let _ = ep.0.SetMute(false, &SELF_EVENT_CONTEXT);
                        let _ = ep.0.SetMasterVolumeLevelScalar(v, &SELF_EVENT_CONTEXT);
                    }
                }
                if mute_req {
                    let guard = worker_shared.endpoint.lock().unwrap();
                    if let Some(ref ep) = *guard {
                        if let Ok(muted) = ep.0.GetMute() {
                            let _ = ep.0.SetMute(!muted.as_bool(), &GUID::zeroed());
                        }
                    }
                }
            }
            CoUninitialize();
        });

        let mut ctrl = Self {
            shared,
            enumerator,
            endpoint_cb,
            notify_client,
            registered_endpoint: None,
        };
        ctrl.attach_default_endpoint();
        Ok(ctrl)
    }

    unsafe fn attach_default_endpoint(&mut self) -> Option<(f32, bool)> {
        if let Some(old) = self.registered_endpoint.take() {
            let _ = old.UnregisterControlChangeNotify(&self.endpoint_cb);
        }
        *self.shared.endpoint.lock().unwrap() = None;

        let device = self.enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia).ok()?;
        let ep: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None).ok()?;
        let _ = ep.RegisterControlChangeNotify(&self.endpoint_cb);

        let level = ep.GetMasterVolumeLevelScalar().unwrap_or(0.5);
        let muted = ep.GetMute().map(|b| b.as_bool()).unwrap_or(false);

        self.registered_endpoint = Some(ep.clone());
        *self.shared.endpoint.lock().unwrap() = Some(EndpointHolder(ep));
        Some((level, muted))
    }

    fn request_set_volume(&self, vol: f32) {
        let mut g = self.shared.worker_lock.lock().unwrap();
        g.set_vol = Some(vol.clamp(0.0, 1.0));
        self.shared.worker_cv.notify_one();
    }

    fn request_toggle_mute(&self) {
        let mut g = self.shared.worker_lock.lock().unwrap();
        g.toggle_mute = true;
        self.shared.worker_cv.notify_one();
    }
}

impl super::AudioBackend for AudioController {
    fn name(&self) -> &'static str {
        "Windows CoreAudio (WASAPI)"
    }

    fn current(&self) -> super::AudioSnapshot {
        super::AudioSnapshot {
            volume: f32::from_bits(self.shared.latest_vol.load(Ordering::Acquire)),
            muted: self.shared.latest_muted.load(Ordering::Acquire),
        }
    }

    fn set_volume(&self, volume: f32) {
        self.request_set_volume(volume);
    }

    fn toggle_mute(&self) {
        self.request_toggle_mute();
    }
}

impl Drop for AudioController {
    fn drop(&mut self) {
        {
            let mut g = self.shared.worker_lock.lock().unwrap();
            g.stop = true;
            self.shared.worker_cv.notify_one();
        }
        unsafe {
            if let Some(ep) = self.registered_endpoint.take() {
                let _ = ep.UnregisterControlChangeNotify(&self.endpoint_cb);
            }
            let _ = self
                .enumerator
                .UnregisterEndpointNotificationCallback(&self.notify_client);
        }
    }
}

struct Win32Host {
    hwnd: HWND,
    win_left: i32,
    win_top: i32,
    engine: OsdEngine,
    gesture: CircleGestureDetector,
    pending_spawn: bool,
    pending_since_ms: u64,
    pending_dir: f32,
    pending_extra_rad: f32,
    pending_prev_x: f32,
    pending_prev_y: f32,
    pending_prev_vx: f32,
    pending_prev_vy: f32,
    pending_has_vec: bool,
    settle_prev_tick_ms: u64,
    settle_still_ms: u64,
    settle_last_x: i32,
    settle_last_y: i32,
    spawned_by_gesture: bool,
    gesture_released: bool,
    mixer: WindowsMixer,
    mixer_open: bool,
    mixer_expand_t: f32,
    mixer_apps: Vec<AppAudioItem>,
    mixer_scroll: usize,
    mixer_drag_row: Option<usize>,
    mixer_sb_dragging: bool,
    mixer_sb_hover: f32,
    mixer_sb_hover_target: f32,
    mixer_saved_top: Option<i32>,
    mixer_last_pill_h: i32,
    mixer_last_refresh_ms: u64,
    mixer_last_tick_ms: u64,
    mixer_last_bg_capture_ms: u64,
    mixer_prev_bg_src: Vec<u32>,
    mixer_blur_cache: MixerBlurCache,
    mixer_dirty: bool,
    mixer_capture_wait_ticks: u8,
    mixer_mouse_nx: f32,
    mixer_mouse_ny: f32,
    mixer_target_nx: f32,
    mixer_target_ny: f32,
    mixer_anchor_mouse_pos: Option<(i32, i32)>,
    mixer_orbit_anchor_xy: Option<(i32, i32)>,
    mixer_cursor_entered: bool,
    mixer_leave_pending: bool,
    pill_cursor_entered: bool,
    pill_leave_pending: bool,
    outside_lbtn_was_down: bool,
    outside_rbtn_was_down: bool,
    last_auto_game_check_ms: u64,
    cached_fullscreen_active: bool,
    hide_osd_burst_until_ms: u64,
    osd_hider: WindowsOsdHider,
    mixer_bg_w: i32,
    mixer_bg_h: i32,
    mixer_pixels: Vec<u32>,
    mixer_dib_dc: HDC,
    mixer_dib_bmp: HBITMAP,
    mixer_dib_old: HGDIOBJ,
    mixer_dib_bits: *mut u32,
    mixer_bg_dc: HDC,
    mixer_bg_bmp: HBITMAP,
    mixer_bg_old: HGDIOBJ,
    mixer_bg_bits: *mut u32,
    audio: Option<AudioController>,
    dib_dc: HDC,
    dib_bmp: HBITMAP,
    dib_old: HGDIOBJ,
    dib_bits: *mut u32,
    bg_dc: HDC,
    bg_bmp: HBITMAP,
    bg_old: HGDIOBJ,
    bg_bits: *mut u32,
}

impl Win32Host {
    fn new() -> Self {
        let settings = load_settings();
        let mut gesture = CircleGestureDetector::new();
        gesture.apply_config(
            settings.gesture_min_turns,
            settings.gesture_max_turns,
            settings.gesture_strict_turns,
            settings.gesture_direction,
            settings.gesture_min_size_px,
            settings.gesture_max_size_px,
            settings.gesture_min_speed_px_s,
        );
        Self {
            hwnd: HWND::default(),
            win_left: 0,
            win_top: 0,
            engine: OsdEngine::new(settings),
            gesture,
            pending_spawn: false,
            pending_since_ms: 0,
            pending_dir: 1.0,
            pending_extra_rad: 0.0,
            pending_prev_x: 0.0,
            pending_prev_y: 0.0,
            pending_prev_vx: 0.0,
            pending_prev_vy: 0.0,
            pending_has_vec: false,
            settle_prev_tick_ms: 0,
            settle_still_ms: 0,
            settle_last_x: 0,
            settle_last_y: 0,
            spawned_by_gesture: false,
            gesture_released: false,
            mixer: WindowsMixer::new(),
            mixer_open: false,
            mixer_expand_t: 0.0,
            mixer_apps: Vec::new(),
            mixer_scroll: 0,
            mixer_drag_row: None,
            mixer_sb_dragging: false,
            mixer_sb_hover: 0.0,
            mixer_sb_hover_target: 0.0,
            mixer_saved_top: None,
            mixer_last_pill_h: PILL_H,
            mixer_last_refresh_ms: 0,
            mixer_last_tick_ms: 0,
            mixer_last_bg_capture_ms: 0,
            mixer_prev_bg_src: Vec::new(),
            mixer_blur_cache: MixerBlurCache::default(),
            mixer_dirty: false,
            mixer_capture_wait_ticks: 0,
            mixer_mouse_nx: 0.0,
            mixer_mouse_ny: 0.0,
            mixer_target_nx: 0.0,
            mixer_target_ny: 0.0,
            mixer_anchor_mouse_pos: None,
            mixer_orbit_anchor_xy: None,
            mixer_cursor_entered: false,
            mixer_leave_pending: false,
            pill_cursor_entered: false,
            pill_leave_pending: false,
            outside_lbtn_was_down: false,
            outside_rbtn_was_down: false,
            last_auto_game_check_ms: 0,
            cached_fullscreen_active: false,
            hide_osd_burst_until_ms: 0,
            osd_hider: WindowsOsdHider::new(),
            mixer_bg_w: MIXER_W + BG_PAD * 2,
            mixer_bg_h: MIXER_MAX_CANVAS_H + BG_PAD * 2,
            mixer_pixels: Vec::new(),
            mixer_dib_dc: HDC::default(),
            mixer_dib_bmp: HBITMAP::default(),
            mixer_dib_old: HGDIOBJ::default(),
            mixer_dib_bits: std::ptr::null_mut(),
            mixer_bg_dc: HDC::default(),
            mixer_bg_bmp: HBITMAP::default(),
            mixer_bg_old: HGDIOBJ::default(),
            mixer_bg_bits: std::ptr::null_mut(),
            audio: None,
            dib_dc: HDC::default(),
            dib_bmp: HBITMAP::default(),
            dib_old: HGDIOBJ::default(),
            dib_bits: std::ptr::null_mut(),
            bg_dc: HDC::default(),
            bg_bmp: HBITMAP::default(),
            bg_old: HGDIOBJ::default(),
            bg_bits: std::ptr::null_mut(),
        }
    }

    unsafe fn init_dib(&mut self) {
        let screen_dc = GetDC(HWND::default());
        let mem_dc = CreateCompatibleDC(screen_dc);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: CANVAS_W,
                biHeight: -CANVAS_H,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        if let Ok(bmp) = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
            self.dib_old = SelectObject(mem_dc, bmp);
            self.dib_dc = mem_dc;
            self.dib_bmp = bmp;
            self.dib_bits = bits as *mut u32;
        }

        let bg_mem_dc = CreateCompatibleDC(screen_dc);
        let bg_bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: BG_W,
                biHeight: -BG_H,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bg_bits: *mut c_void = std::ptr::null_mut();
        if let Ok(bmp) = CreateDIBSection(bg_mem_dc, &bg_bmi, DIB_RGB_COLORS, &mut bg_bits, None, 0) {
            self.bg_old = SelectObject(bg_mem_dc, bmp);
            self.bg_dc = bg_mem_dc;
            self.bg_bmp = bmp;
            self.bg_bits = bg_bits as *mut u32;
        }
        ReleaseDC(HWND::default(), screen_dc);
    }

    unsafe fn destroy_dib(&mut self) {
        if !self.dib_dc.is_invalid() {
            if !self.dib_bmp.is_invalid() {
                SelectObject(self.dib_dc, self.dib_old);
                let _ = DeleteObject(self.dib_bmp);
            }
            let _ = DeleteDC(self.dib_dc);
            self.dib_dc = HDC::default();
            self.dib_bmp = HBITMAP::default();
            self.dib_bits = std::ptr::null_mut();
        }
        if !self.bg_dc.is_invalid() {
            if !self.bg_bmp.is_invalid() {
                SelectObject(self.bg_dc, self.bg_old);
                let _ = DeleteObject(self.bg_bmp);
            }
            let _ = DeleteDC(self.bg_dc);
            self.bg_dc = HDC::default();
            self.bg_bmp = HBITMAP::default();
            self.bg_bits = std::ptr::null_mut();
        }
        if !self.mixer_dib_dc.is_invalid() {
            if !self.mixer_dib_bmp.is_invalid() {
                SelectObject(self.mixer_dib_dc, self.mixer_dib_old);
                let _ = DeleteObject(self.mixer_dib_bmp);
            }
            let _ = DeleteDC(self.mixer_dib_dc);
            self.mixer_dib_dc = HDC::default();
            self.mixer_dib_bmp = HBITMAP::default();
            self.mixer_dib_bits = std::ptr::null_mut();
        }
        if !self.mixer_bg_dc.is_invalid() {
            if !self.mixer_bg_bmp.is_invalid() {
                SelectObject(self.mixer_bg_dc, self.mixer_bg_old);
                let _ = DeleteObject(self.mixer_bg_bmp);
            }
            let _ = DeleteDC(self.mixer_bg_dc);
            self.mixer_bg_dc = HDC::default();
            self.mixer_bg_bmp = HBITMAP::default();
            self.mixer_bg_bits = std::ptr::null_mut();
        }
    }

    unsafe fn ensure_mixer_dib(&mut self) {
        if !self.mixer_dib_bits.is_null() {
            return;
        }
        let screen_dc = GetDC(HWND::default());
        let mem_dc = CreateCompatibleDC(screen_dc);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: MIXER_W,
                biHeight: -MIXER_MAX_CANVAS_H,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        if let Ok(bmp) = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
            self.mixer_dib_old = SelectObject(mem_dc, bmp);
            self.mixer_dib_dc = mem_dc;
            self.mixer_dib_bmp = bmp;
            self.mixer_dib_bits = bits as *mut u32;
        }

        let bg_mem_dc = CreateCompatibleDC(screen_dc);
        let bg_bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: self.mixer_bg_w,
                biHeight: -self.mixer_bg_h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bg_bits: *mut c_void = std::ptr::null_mut();
        if let Ok(bmp) = CreateDIBSection(bg_mem_dc, &bg_bmi, DIB_RGB_COLORS, &mut bg_bits, None, 0) {
            self.mixer_bg_old = SelectObject(bg_mem_dc, bmp);
            self.mixer_bg_dc = bg_mem_dc;
            self.mixer_bg_bmp = bmp;
            self.mixer_bg_bits = bg_bits as *mut u32;
        }
        ReleaseDC(HWND::default(), screen_dc);
        self.mixer_pixels = vec![0u32; (MIXER_W * MIXER_MAX_CANVAS_H) as usize];
    }

    unsafe fn capture_mixer_background(&mut self) -> bool {
        if self.engine.settings.gaming_mode || self.mixer_bg_dc.is_invalid() || self.mixer_bg_bits.is_null() {
            return false;
        }
        let target_h = mixer_expanded_height_for_apps(self.mixer_apps.len());
        let cap_h = (MIXER_OY + target_h + 18 + BG_PAD * 2).min(self.mixer_bg_h);
        let screen_dc = GetDC(HWND::default());
        let _ = BitBlt(
            self.mixer_bg_dc,
            0,
            0,
            self.mixer_bg_w,
            cap_h,
            screen_dc,
            self.win_left - BG_PAD,
            self.win_top - BG_PAD,
            SRCCOPY,
        );
        ReleaseDC(HWND::default(), screen_dc);
        self.mixer_last_bg_capture_ms = self.engine.elapsed_ms();

        let cap_count = (self.mixer_bg_w * cap_h) as usize;
        let slice = std::slice::from_raw_parts(self.mixer_bg_bits as *const u32, cap_count);
        if self.mixer_prev_bg_src.len() != cap_count || self.mixer_prev_bg_src.as_slice() != slice {
            if self.mixer_prev_bg_src.len() != cap_count {
                self.mixer_prev_bg_src.resize(cap_count, 0);
            }
            self.mixer_prev_bg_src.copy_from_slice(slice);
            true
        } else {
            false
        }
    }

    unsafe fn present_mixer_frame(&mut self) {
        if self.hwnd.0.is_null() {
            return;
        }
        self.ensure_mixer_dib();
        if self.mixer_dib_bits.is_null() {
            return;
        }
        let bg_slice = if !self.engine.settings.gaming_mode && !self.mixer_bg_bits.is_null() {
            std::slice::from_raw_parts(
                self.mixer_bg_bits as *const u32,
                (self.mixer_bg_w * self.mixer_bg_h) as usize,
            )
        } else {
            &[]
        };

        let pill_h = render_mixer_frame_cached(
            &mut self.mixer_blur_cache,
            &mut self.mixer_pixels,
            bg_slice,
            self.mixer_bg_w,
            self.mixer_bg_h,
            self.mixer_expand_t,
            self.engine.display_vol,
            self.engine.muted,
            self.engine.pulse,
            self.mixer_mouse_nx,
            self.mixer_mouse_ny,
            self.engine.orbit_angle,
            self.engine.settings.gaming_mode,
            self.engine.settings.disable_refraction,
            self.engine.settings.live_blur_mode,
            &self.mixer_apps,
            self.mixer_scroll,
            self.mixer_drag_row,
            self.mixer_sb_hover,
        );
        self.mixer_last_pill_h = pill_h;
        self.mixer_dirty = false;

        let count = (MIXER_W * MIXER_MAX_CANVAS_H) as usize;
        let dst = std::slice::from_raw_parts_mut(self.mixer_dib_bits, count);
        for (d, &c) in dst.iter_mut().zip(self.mixer_pixels.iter()) {
            let a = (c >> 24) & 0xFF;
            if a == 0 {
                *d = 0;
            } else if a == 255 {
                *d = c;
            } else {
                let r = (((c >> 16) & 0xFF) * a + 127) / 255;
                let g = (((c >> 8) & 0xFF) * a + 127) / 255;
                let b = ((c & 0xFF) * a + 127) / 255;
                *d = (a << 24) | (r << 16) | (g << 8) | b;
            }
        }

        let opacity = self.engine.current_opacity();
        self.engine.last_opacity = opacity as i16;
        let screen_dc = GetDC(HWND::default());
        let top_pos = POINT { x: self.win_left, y: self.win_top };
        let size = SIZE { cx: MIXER_W, cy: MIXER_MAX_CANVAS_H };
        let pt_src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: opacity,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let _ = UpdateLayeredWindow(
            self.hwnd,
            screen_dc,
            Some(&top_pos),
            Some(&size),
            self.mixer_dib_dc,
            Some(&pt_src),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        );
        ReleaseDC(HWND::default(), screen_dc);
    }

    unsafe fn toggle_mixer(&mut self) {
        if !self.mixer_open {
            self.mixer_open = true;
            self.gesture_released = false;
            self.mixer_drag_row = None;
            self.mixer_sb_dragging = false;
            self.mixer_sb_hover = 0.0;
            self.mixer_sb_hover_target = 0.0;
            self.mixer_apps = self.mixer.refresh_sessions();
            self.mixer_last_refresh_ms = self.engine.elapsed_ms();
            let max_scroll = self.mixer_apps.len().saturating_sub(MAX_VISIBLE_APPS);
            self.mixer_scroll = self.mixer_scroll.min(max_scroll);

            let mut work = RECT::default();
            let ok = SystemParametersInfoW(
                SPI_GETWORKAREA,
                0,
                Some(&mut work as *mut RECT as *mut c_void),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            );
            if ok.is_err() {
                work.bottom = GetSystemMetrics(SM_CYSCREEN);
            }
            if self.mixer_saved_top.is_none() {
                self.mixer_saved_top = Some(self.win_top);
            }
            let max_top = (work.bottom - MIXER_MAX_CANVAS_H - 8).max(work.top + 8);
            if self.win_top > max_top {
                self.win_top = max_top;
            }

            self.engine.fading_out = false;
            self.engine.fade_linear = 1.0;
            self.engine.hold_remaining_ms = 1500.0;
            self.mixer_anchor_mouse_pos = None;
            self.mixer_cursor_entered = false;
            self.mixer_leave_pending = false;
            self.pill_cursor_entered = false;
            self.pill_leave_pending = false;
            self.mixer_blur_cache.set_locked_light_bg(Some(self.engine.bg_luma > 0.52));
            self.mixer_last_tick_ms = self.engine.elapsed_ms();
            self.mixer_mouse_nx = 0.0;
            self.mixer_mouse_ny = 0.0;
            self.mixer_target_nx = 0.0;
            self.mixer_target_ny = 0.0;
            self.mixer_orbit_anchor_xy = None;
            self.ensure_mixer_dib();

            if !self.engine.settings.live_blur_mode && !self.engine.settings.gaming_mode {
                // When Live Blur is off (no WDA_EXCLUDEFROMCAPTURE), hide for a few ticks
                // so DWM removes the old collapsed pill before capturing the clean backdrop.
                let _ = ShowWindow(self.hwnd, SW_HIDE);
                self.mixer_capture_wait_ticks = 3;
                self.mixer_dirty = true;
            } else {
                self.mixer_capture_wait_ticks = 0;
                self.capture_mixer_background();
                self.mixer_dirty = true;
                self.present_mixer_frame();
            }
        } else {
            // Smoothly fade out the entire expanded card directly (no collapse step needed).
            self.mixer_drag_row = None;
            self.mixer_sb_dragging = false;
            self.engine.hold_remaining_ms = 0.0;
            self.mixer_anchor_mouse_pos = None;
            self.mixer_cursor_entered = false;
            self.mixer_leave_pending = false;
            self.engine.fading_out = true;
            self.mixer_last_tick_ms = self.engine.elapsed_ms();
            self.mixer_dirty = true;
        }
    }

    unsafe fn position_window(&mut self) {
        let mut work = RECT::default();
        let ok = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut work as *mut RECT as *mut c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        if ok.is_err() {
            work.right = GetSystemMetrics(SM_CXSCREEN);
            work.bottom = GetSystemMetrics(SM_CYSCREEN);
        }
        self.win_left = work.left + (work.right - work.left - CANVAS_W) / 2;
        self.win_top = work.bottom - CANVAS_H - 16;
    }

    unsafe fn position_window_at_cursor(&mut self, cursor_x: i32, cursor_y: i32, vol: f32, muted: bool) {
        let fill_ratio = if muted { 0.0 } else { vol.clamp(0.0, 1.0) };
        let cap_w = 25.0f32;
        let half_cap = cap_w * 0.5;
        let cap_cx = BAR_X as f32 + half_cap + (BAR_W as f32 - cap_w) * fill_ratio;
        let cap_cy = BAR_Y as f32 + BAR_H as f32 * 0.5;
        let pill_ox = (CANVAS_W - PILL_W) as f32 * 0.5;
        let pill_oy = (CANVAS_H - PILL_H) as f32 * 0.5;
        let knob_client_x = (pill_ox + cap_cx).round() as i32;
        let knob_client_y = (pill_oy + cap_cy).round() as i32;

        let vs_left = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vs_top = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let vs_w = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(GetSystemMetrics(SM_CXSCREEN));
        let vs_h = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(GetSystemMetrics(SM_CYSCREEN));

        let min_x = vs_left + 4;
        let max_x = (vs_left + vs_w - CANVAS_W - 4).max(min_x);
        let min_y = vs_top + 4;
        let max_y = (vs_top + vs_h - CANVAS_H - 4).max(min_y);

        self.win_left = (cursor_x - knob_client_x).clamp(min_x, max_x);
        self.win_top = (cursor_y - knob_client_y).clamp(min_y, max_y);
    }

    unsafe fn apply_display_affinity(&self) {
        if self.hwnd.0.is_null() {
            return;
        }
        let exclude = self.engine.settings.live_blur_mode && !self.engine.settings.gaming_mode;
        let _ = SetWindowDisplayAffinity(
            self.hwnd,
            if exclude { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE },
        );
    }

    unsafe fn capture_background(&mut self, force_rebuild: bool) {
        if self.engine.settings.gaming_mode || self.bg_dc.is_invalid() || self.bg_bits.is_null() {
            return;
        }
        let screen_dc = GetDC(HWND::default());
        let _ = BitBlt(
            self.bg_dc,
            0,
            0,
            BG_W,
            BG_H,
            screen_dc,
            self.win_left - BG_PAD,
            self.win_top - BG_PAD,
            SRCCOPY,
        );
        ReleaseDC(HWND::default(), screen_dc);

        let count = (BG_W * BG_H) as usize;
        let slice = std::slice::from_raw_parts(self.bg_bits as *const u32, count);
        self.engine.update_background_if_changed(slice, force_rebuild);
    }

    unsafe fn present_frame(&mut self) {
        if self.hwnd.0.is_null() || self.dib_bits.is_null() {
            return;
        }
        if self.engine.frame_dirty {
            self.engine.compose_frame_pixels();
            let count = (CANVAS_W * CANVAS_H) as usize;
            let dst = std::slice::from_raw_parts_mut(self.dib_bits, count);
            for (d, &c) in dst.iter_mut().zip(self.engine.out_pixels.iter()) {
                let a = (c >> 24) & 0xFF;
                if a == 0 {
                    *d = 0;
                } else if a == 255 {
                    *d = c;
                } else {
                    let r = (((c >> 16) & 0xFF) * a + 127) / 255;
                    let g = (((c >> 8) & 0xFF) * a + 127) / 255;
                    let b = ((c & 0xFF) * a + 127) / 255;
                    *d = (a << 24) | (r << 16) | (g << 8) | b;
                }
            }
        }

        let opacity = self.engine.current_opacity();
        self.engine.last_opacity = opacity as i16;

        let screen_dc = GetDC(HWND::default());
        let top_pos = POINT {
            x: self.win_left,
            y: self.win_top,
        };
        let size = SIZE {
            cx: CANVAS_W,
            cy: CANVAS_H,
        };
        let pt_src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: opacity,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let _ = UpdateLayeredWindow(
            self.hwnd,
            screen_dc,
            Some(&top_pos),
            Some(&size),
            self.dib_dc,
            Some(&pt_src),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        );
        ReleaseDC(HWND::default(), screen_dc);
    }

    unsafe fn trigger_show(&mut self, vol: f32, muted: bool, dir: i32) -> (bool, bool) {
        let was_visible = self.engine.visible;
        let (need_show, need_timer) = self.engine.show_volume(vol, muted, dir);
        if need_show && !was_visible {
            self.spawned_by_gesture = false;
            self.gesture_released = false;
            self.pill_cursor_entered = false;
            self.pill_leave_pending = false;
            self.position_window();
            if !self.engine.settings.gaming_mode {
                self.capture_background(true);
            }
            self.present_frame();
        }
        (need_show, need_timer)
    }

    unsafe fn trigger_show_at_cursor(
        &mut self,
        cursor_x: i32,
        cursor_y: i32,
        vol: f32,
        muted: bool,
    ) -> (bool, bool) {
        self.position_window_at_cursor(cursor_x, cursor_y, vol, muted);
        // Fire the same single "hopser" tilt & pulse impulse as a physical volume wheel tick,
        // slowed down by 50% for the circle-gesture spawn.
        let (need_show, need_timer) = self.engine.show_volume(vol, muted, 1);
        self.engine.gesture_hop_active = !self.engine.settings.gaming_mode;
        // Hide after 1.5s if the user doesn't move or click.
        self.engine.hold_remaining_ms = 1500.0;
        self.spawned_by_gesture = true;
        self.gesture_released = false;
        self.pill_cursor_entered = false;
        self.pill_leave_pending = false;
        // Seed button states so a button held during the circle doesn't trigger immediate dismiss.
        self.outside_lbtn_was_down = (GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000) != 0;
        self.outside_rbtn_was_down = (GetAsyncKeyState(VK_RBUTTON.0 as i32) as u16 & 0x8000) != 0;
        self.engine.frame_dirty = true;
        if !self.engine.settings.gaming_mode {
            self.capture_background(true);
        }
        self.present_frame();
        (need_show, need_timer)
    }

    unsafe fn check_outside_click_dismiss(&mut self) {
        let l_down = (GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000) != 0;
        let r_down = (GetAsyncKeyState(VK_RBUTTON.0 as i32) as u16 & 0x8000) != 0;
        let l_edge = l_down && !self.outside_lbtn_was_down;
        let r_edge = r_down && !self.outside_rbtn_was_down;
        self.outside_lbtn_was_down = l_down;
        self.outside_rbtn_was_down = r_down;

        if !self.spawned_by_gesture || !self.engine.visible || self.engine.fading_out || self.mixer_sb_dragging {
            return;
        }
        if !l_edge && !r_edge {
            return;
        }
        let mut pt = POINT::default();
        let mut rc = RECT::default();
        if GetCursorPos(&mut pt).is_err() || GetWindowRect(self.hwnd, &mut rc).is_err() {
            return;
        }
        let lx = pt.x - rc.left;
        let ly = pt.y - rc.top;
        let inside = if self.mixer_open || self.mixer_expand_t > 0.01 {
            let visible_apps = self
                .mixer_apps
                .len()
                .saturating_sub(self.mixer_scroll)
                .min(MAX_VISIBLE_APPS);
            hit_test_mixer(lx, ly, self.mixer_last_pill_h, visible_apps) != MixerHit::Outside
        } else {
            let px = lx as f32 - (CANVAS_W - PILL_W) as f32 * 0.5;
            let py = ly as f32 - (CANVAS_H - PILL_H) as f32 * 0.5;
            px >= -4.0 && px <= PILL_W as f32 + 4.0 && py >= -4.0 && py <= PILL_H as f32 + 4.0
        };
        if !inside {
            self.mixer_drag_row = None;
            self.mixer_sb_dragging = false;
            self.engine.hold_remaining_ms = 0.0;
            self.engine.fading_out = true;
            self.gesture_released = true;
            self.mixer_anchor_mouse_pos = None;
        }
    }

    unsafe fn check_mixer_cursor_leave(&mut self) {
        if !self.mixer_open
            || self.mixer_drag_row.is_some()
            || self.mixer_sb_dragging
            || self.engine.fading_out
            || self.mixer_capture_wait_ticks > 0
        {
            return;
        }
        let mut pt = POINT::default();
        let mut rc = RECT::default();
        if GetCursorPos(&mut pt).is_err() || GetWindowRect(self.hwnd, &mut rc).is_err() {
            return;
        }
        let px = (pt.x - rc.left) as f32 - MIXER_OX as f32;
        let py = (pt.y - rc.top) as f32 - MIXER_OY as f32;
        let target_h = mixer_expanded_height_for_apps(self.mixer_apps.len()) as f32;
        let pad = 6.0;
        let inside = px >= -pad && px <= PILL_W as f32 + pad && py >= -pad && py <= target_h + pad;
        if inside {
            self.mixer_cursor_entered = true;
            if self.mixer_leave_pending {
                self.mixer_leave_pending = false;
                self.engine.hold_remaining_ms = 1000.0;
            }
        } else if self.mixer_cursor_entered && !self.mixer_leave_pending {
            self.mixer_leave_pending = true;
            self.engine.hold_remaining_ms = self.engine.hold_remaining_ms.min(250.0);
            self.mixer_anchor_mouse_pos = None;
        }
    }

    unsafe fn check_pill_cursor_leave(&mut self) {
        if self.mixer_open
            || self.mixer_expand_t > 0.01
            || self.engine.is_dragging
            || self.engine.fading_out
            || !self.engine.visible
        {
            return;
        }
        let mut pt = POINT::default();
        let mut rc = RECT::default();
        if GetCursorPos(&mut pt).is_err() || GetWindowRect(self.hwnd, &mut rc).is_err() {
            return;
        }
        let px = (pt.x - rc.left) as f32 - (CANVAS_W - PILL_W) as f32 * 0.5;
        let py = (pt.y - rc.top) as f32 - (CANVAS_H - PILL_H) as f32 * 0.5;
        let pad = 6.0;
        let inside = px >= -pad && px <= PILL_W as f32 + pad && py >= -pad && py <= PILL_H as f32 + pad;
        if inside {
            self.pill_cursor_entered = true;
            if self.pill_leave_pending {
                self.pill_leave_pending = false;
                self.engine.hold_remaining_ms = 1000.0;
            }
        } else if self.pill_cursor_entered && !self.pill_leave_pending {
            self.pill_leave_pending = true;
            self.engine.hold_remaining_ms = self.engine.hold_remaining_ms.min(250.0);
        }
    }
}

thread_local! {
    static HOST: RefCell<Option<Win32Host>> = const { RefCell::new(None) };
}

pub fn run_osd_app() {
    unsafe {
        let _ = SetProcessDPIAware();

        let mutex = CreateMutexW(None, true, w!("Local\\RustyVolumeMeterCross_SingleInstance_Mutex"));
        if mutex.is_err() || GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }

        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let hinstance: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        let res_id = PCWSTR(1 as *const u16);
        let hicon = LoadImageW(
            hinstance,
            res_id,
            IMAGE_ICON,
            GetSystemMetrics(SM_CXICON).max(32),
            GetSystemMetrics(SM_CYICON).max(32),
            LR_DEFAULTCOLOR,
        )
        .map(|h| HICON(h.0))
        .or_else(|_| LoadIconW(hinstance, res_id))
        .or_else(|_| LoadIconW(None, IDI_INFORMATION))
        .unwrap_or_default();
        let hicon_sm = LoadImageW(
            hinstance,
            res_id,
            IMAGE_ICON,
            GetSystemMetrics(SM_CXSMICON).max(16),
            GetSystemMetrics(SM_CYSMICON).max(16),
            LR_DEFAULTCOLOR,
        )
        .map(|h| HICON(h.0))
        .unwrap_or(hicon);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinstance,
            hIcon: hicon,
            hIconSm: hicon_sm,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: OSD_CLASS,
            ..Default::default()
        };
        RegisterClassExW(&wc);

        let mut host = Win32Host::new();
        if !crate::config::config_file_path().exists() {
            save_settings(&host.engine.settings);
        }
        apply_start_with_windows(host.engine.settings.start_with_windows);
        host.init_dib();

        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            OSD_CLASS,
            w!("RustyVolumeMeter Cross"),
            WS_POPUP,
            0,
            0,
            CANVAS_W,
            CANVAS_H,
            None,
            None,
            hinstance,
            None,
        )
        .unwrap_or_default();

        let _ = SendMessageW(hwnd, WM_SETICON, WPARAM(ICON_BIG as usize), LPARAM(hicon.0 as isize));
        let _ = SendMessageW(hwnd, WM_SETICON, WPARAM(ICON_SMALL as usize), LPARAM(hicon_sm.0 as isize));
        host.hwnd = hwnd;
        let mut init_msg = MSG::default();
        let _ = PeekMessageW(&mut init_msg, None, 0, 0, PM_NOREMOVE);
        host.apply_display_affinity();
        host.engine.ensure_gpu_state();

        if let Ok(audio) = AudioController::new(hwnd) {
            if let Some(ep) = audio.registered_endpoint.as_ref() {
                let vol = ep.GetMasterVolumeLevelScalar().unwrap_or(0.5);
                let muted = ep.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                let _ = host.engine.on_external_volume(vol, muted);
            }
            host.audio = Some(audio);
        }

        HOST.with(|cell| {
            *cell.borrow_mut() = Some(host);
        });

        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_APP_TRAY,
            hIcon: hicon_sm,
            ..Default::default()
        };
        let tip: Vec<u16> = "RustyVolumeMeter (active)".encode_utf16().collect();
        let copy_len = tip.len().min(nid.szTip.len() - 1);
        nid.szTip[..copy_len].copy_from_slice(&tip[..copy_len]);
        let _ = Shell_NotifyIconW(NIM_ADD, &nid);
        let _ = SetTimer(hwnd, TIMER_GESTURE_ID, GESTURE_POLL_MS, None);
        let hide_win_osd = HOST.with(|cell| {
            cell.borrow()
                .as_ref()
                .map(|h| h.engine.settings.hide_windows_osd)
                .unwrap_or(false)
        });
        sync_hide_osd_timer(hwnd, false);
        if hide_win_osd {
            HOST.with(|cell| {
                if let Some(ref mut h) = *cell.borrow_mut() {
                    h.osd_hider.hide_if_found();
                }
            });
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let _ = KillTimer(hwnd, TIMER_HIDE_OSD_ID);
        let _ = KillTimer(hwnd, TIMER_GESTURE_ID);
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
        HOST.with(|cell| {
            if let Some(mut h) = cell.borrow_mut().take() {
                h.osd_hider.restore_all();
                h.audio = None;
                h.destroy_dib();
            }
        });
        CoUninitialize();
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_APP_AUDIO => {
            let mut need_show = false;
            let mut need_timer = false;
            let mut need_hide_osd_burst = false;
            let mut timer_ms = 8u32;
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(ref mut host) = *guard {
                        let (vol, muted) = if let Some(ref audio) = host.audio {
                            audio.shared.pending_notify.store(false, Ordering::Release);
                            (
                                f32::from_bits(audio.shared.latest_vol.load(Ordering::Acquire)),
                                audio.shared.latest_muted.load(Ordering::Acquire),
                            )
                        } else {
                            return;
                        };
                        let was_visible = host.engine.visible;
                        if host.engine.settings.auto_gaming_mode {
                            let active = is_game_or_fullscreen_active();
                            host.cached_fullscreen_active = active;
                            host.last_auto_game_check_ms = host.engine.elapsed_ms();
                            let changed = host.engine.set_auto_gaming_active(active);
                            if changed {
                                host.apply_display_affinity();
                            }
                        }
                        if host.engine.settings.hide_windows_osd {
                            host.osd_hider.hide_if_found();
                            host.hide_osd_burst_until_ms =
                                host.engine.elapsed_ms().saturating_add(HIDE_OSD_BURST_MS);
                            need_hide_osd_burst = true;
                        }
                        let (s, t) = host.engine.on_external_volume(vol, muted);
                        if s && !was_visible {
                            host.spawned_by_gesture = false;
                            host.gesture_released = false;
                            host.pill_cursor_entered = false;
                            host.pill_leave_pending = false;
                            host.position_window();
                            if !host.engine.settings.gaming_mode {
                                host.capture_background(true);
                            }
                            host.present_frame();
                        } else if host.gesture_released {
                            host.engine.hold_remaining_ms = host.engine.hold_remaining_ms.min(720.0);
                        }
                        need_show = s;
                        need_timer = t;
                        if host.engine.settings.gaming_mode {
                            timer_ms = 33;
                        }
                    }
                }
            });
            if need_show {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            }
            if need_timer {
                let _ = SetTimer(hwnd, TIMER_ANIM_ID, timer_ms, None);
            }
            if need_hide_osd_burst {
                sync_hide_osd_timer(hwnd, true);
            }
            LRESULT(0)
        }
        WM_APP_SETTINGS_CHANGED => {
            let new_settings = load_settings();
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(ref mut host) = *guard {
                        host.engine.apply_settings(new_settings);
                        if new_settings.auto_gaming_mode {
                            let active = is_game_or_fullscreen_active();
                            host.cached_fullscreen_active = active;
                            host.engine.set_auto_gaming_active(active);
                            host.last_auto_game_check_ms = host.engine.elapsed_ms();
                        }
                        apply_start_with_windows(new_settings.start_with_windows);
                        if new_settings.hide_windows_osd {
                            host.osd_hider.hide_if_found();
                            host.hide_osd_burst_until_ms =
                                host.engine.elapsed_ms().saturating_add(HIDE_OSD_BURST_MS);
                            sync_hide_osd_timer(hwnd, true);
                        } else {
                            host.hide_osd_burst_until_ms = 0;
                            sync_hide_osd_timer(hwnd, false);
                            host.osd_hider.restore_all();
                        }
                        host.gesture.apply_config(
                            new_settings.gesture_min_turns,
                            new_settings.gesture_max_turns,
                            new_settings.gesture_strict_turns,
                            new_settings.gesture_direction,
                            new_settings.gesture_min_size_px,
                            new_settings.gesture_max_size_px,
                            new_settings.gesture_min_speed_px_s,
                        );
                        host.apply_display_affinity();
                        if host.engine.visible {
                            if !host.engine.settings.gaming_mode {
                                host.capture_background(true);
                            }
                            host.present_frame();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_APP_TEST_OSD => {
            let mut need_show = false;
            let mut need_timer = false;
            let mut timer_ms = 8u32;
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(ref mut host) = *guard {
                        let (vol, muted) = if host.engine.initialized {
                            (host.engine.last_vol, host.engine.last_muted)
                        } else {
                            (0.64, false)
                        };
                        let (s, t) = host.trigger_show(vol, muted, 1);
                        need_show = s;
                        need_timer = t;
                        if host.engine.settings.gaming_mode {
                            timer_ms = 33;
                        }
                    }
                }
            });
            if need_show {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            }
            if need_timer {
                let _ = SetTimer(hwnd, TIMER_ANIM_ID, timer_ms, None);
            }
            LRESULT(0)
        }
        WM_APP_DEVICE_CHANGED => {
            let mut need_show = false;
            let mut need_timer = false;
            let mut need_hide_osd_burst = false;
            let mut timer_ms = 8u32;
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(ref mut host) = *guard {
                        host.mixer.clear_session_cache();
                        let res = host.audio.as_mut().and_then(|a| a.attach_default_endpoint());
                        if let Some((vol, muted)) = res {
                            host.engine.last_vol = vol;
                            host.engine.last_muted = muted;
                            if host.engine.settings.hide_windows_osd {
                                host.osd_hider.hide_if_found();
                                host.hide_osd_burst_until_ms =
                                    host.engine.elapsed_ms().saturating_add(HIDE_OSD_BURST_MS);
                                need_hide_osd_burst = true;
                            }
                            let (s, t) = host.trigger_show(vol, muted, 0);
                            need_show = s;
                            need_timer = t;
                            if host.engine.settings.gaming_mode {
                                timer_ms = 33;
                            }
                        }
                    }
                }
            });
            if need_show {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            }
            if need_timer {
                let _ = SetTimer(hwnd, TIMER_ANIM_ID, timer_ms, None);
            }
            if need_hide_osd_burst {
                sync_hide_osd_timer(hwnd, true);
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_ANIM_ID {
                let mut need_hide = false;
                HOST.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(ref mut host) = *guard {
                            host.check_outside_click_dismiss();
                            let mixer_active = host.mixer_open || host.mixer_expand_t > 0.01;
                            if mixer_active {
                                if host.mixer_capture_wait_ticks > 0 {
                                    host.mixer_capture_wait_ticks -= 1;
                                    if host.mixer_capture_wait_ticks == 0 {
                                        host.capture_mixer_background();
                                        host.mixer_dirty = true;
                                        host.present_mixer_frame();
                                        let _ = ShowWindow(host.hwnd, SW_SHOWNOACTIVATE);
                                    }
                                    return;
                                }

                                // Smooth parallax glass sheen tracking cursor inside expanded mixer
                                let pn_dx = host.mixer_target_nx - host.mixer_mouse_nx;
                                let pn_dy = host.mixer_target_ny - host.mixer_mouse_ny;
                                if pn_dx.abs() > 0.004 || pn_dy.abs() > 0.004 {
                                    host.mixer_mouse_nx += pn_dx * 0.22;
                                    host.mixer_mouse_ny += pn_dy * 0.22;
                                    host.mixer_dirty = true;
                                }

                                let now_ms = host.engine.elapsed_ms();
                                let dt_ms = if host.mixer_last_tick_ms == 0 {
                                    16.0f32
                                } else {
                                    (now_ms.saturating_sub(host.mixer_last_tick_ms) as f32).clamp(4.0, 50.0)
                                };
                                host.mixer_last_tick_ms = now_ms;
                                let dt_s = dt_ms / 1000.0;

                                // Keep live-blur backdrop continuously updated in the expanded mixer too.
                                if host.engine.settings.live_blur_mode
                                    && !host.engine.settings.gaming_mode
                                    && !host.engine.fading_out
                                    && now_ms.saturating_sub(host.mixer_last_bg_capture_ms) >= 16
                                {
                                    if host.capture_mixer_background() {
                                        host.mixer_dirty = true;
                                    }
                                }

                                // Smooth scrollbar hover/drag expansion (snappy, zero jump).
                                let sb_diff = host.mixer_sb_hover_target - host.mixer_sb_hover;
                                if sb_diff.abs() > 0.004 {
                                    let sb_lerp = 1.0 - (-18.0 * dt_s).exp();
                                    host.mixer_sb_hover += sb_diff * sb_lerp;
                                    if (host.mixer_sb_hover_target - host.mixer_sb_hover).abs() <= 0.004 {
                                        host.mixer_sb_hover = host.mixer_sb_hover_target;
                                    }
                                    host.mixer_dirty = true;
                                }

                                let target = if host.mixer_open { 1.0f32 } else { 0.0f32 };
                                let diff = target - host.mixer_expand_t;
                                if diff.abs() > 0.008 {
                                    host.mixer_expand_t += diff * 0.24;
                                    host.mixer_dirty = true;
                                } else if host.mixer_expand_t != target {
                                    host.mixer_expand_t = target;
                                    host.mixer_dirty = true;
                                }

                                // Continue any residual caustic orbit velocity smoothly from the pill.
                                if host.engine.orbit_velocity.abs() > 0.008 {
                                    host.engine.orbit_angle += host.engine.orbit_velocity * dt_s;
                                    host.engine.orbit_velocity *= (-1.9 * dt_s).exp();
                                    if host.engine.orbit_velocity.abs() < 0.008 {
                                        host.engine.orbit_velocity = 0.0;
                                    }
                                    host.mixer_dirty = true;
                                }

                                if host.mixer_open
                                    && host.mixer_drag_row.is_none()
                                    && !host.mixer_sb_dragging
                                    && !host.engine.fading_out
                                    && now_ms.saturating_sub(host.mixer_last_refresh_ms) >= 1500
                                {
                                    let next_apps = host.mixer.refresh_sessions();
                                    let changed = next_apps.len() != host.mixer_apps.len()
                                        || next_apps.iter().zip(host.mixer_apps.iter()).any(|(a, b)| {
                                            a.pid != b.pid
                                                || a.muted != b.muted
                                                || (a.volume * 100.0).round() as u32
                                                    != (b.volume * 100.0).round() as u32
                                        });
                                    host.mixer_apps = next_apps;
                                    let max_scroll =
                                        host.mixer_apps.len().saturating_sub(MAX_VISIBLE_APPS);
                                    host.mixer_scroll = host.mixer_scroll.min(max_scroll);
                                    host.mixer_last_refresh_ms = now_ms;
                                    if changed {
                                        host.mixer_dirty = true;
                                    }
                                }

                                let prev_v = host.engine.display_vol;
                                if host.mixer_drag_row != Some(0) {
                                    host.engine.display_vol +=
                                        (host.engine.target_vol - host.engine.display_vol) * 0.25;
                                    if (host.engine.display_vol - prev_v).abs() > 0.001 {
                                        host.mixer_dirty = true;
                                    }
                                }

                                // Fade out immediately once the cursor leaves the expanded mixer box.
                                host.check_mixer_cursor_leave();

                                // Auto-hide countdown: 1.5s on open, 1.0s after action or mouse move without click.
                                // Fades out the ENTIRE expanded card directly without needing a 2nd right-click.
                                if host.mixer_drag_row.is_none() && !host.mixer_sb_dragging {
                                    if !host.engine.fading_out {
                                        host.engine.hold_remaining_ms -= dt_ms;
                                        if host.engine.hold_remaining_ms <= 0.0 {
                                            host.engine.fading_out = true;
                                        }
                                    } else {
                                        host.engine.fade_linear =
                                            (host.engine.fade_linear - dt_s * 3.5).max(0.0);
                                        host.mixer_dirty = true;
                                        if host.engine.fade_linear <= 0.001 {
                                            host.mixer_open = false;
                                            host.mixer_expand_t = 0.0;
                                            host.mixer_drag_row = None;
                                            host.mixer_sb_dragging = false;
                                            host.mixer_cursor_entered = false;
                                            host.mixer_leave_pending = false;
                                            host.mixer_sb_hover = 0.0;
                                            host.mixer_sb_hover_target = 0.0;
                                            host.mixer_blur_cache.set_locked_light_bg(None);
                                            host.mixer.clear_session_cache();
                                            host.engine.fading_out = false;
                                            host.engine.visible = false;
                                            host.engine.timer_running = false;
                                            host.spawned_by_gesture = false;
                                            host.gesture_released = false;
                                            if let Some(old_top) = host.mixer_saved_top.take() {
                                                host.win_top = old_top;
                                            }
                                            need_hide = true;
                                            return;
                                        }
                                    }
                                }

                                if host.mixer_dirty {
                                    host.present_mixer_frame();
                                }
                                return;
                            }

                            host.check_pill_cursor_leave();
                            let step = host.engine.step_animation(false);
                            if step.hide_window {
                                host.spawned_by_gesture = false;
                                host.gesture_released = false;
                                host.pill_cursor_entered = false;
                                host.pill_leave_pending = false;
                                need_hide = true;
                            } else {
                                if step.need_bg_capture {
                                    host.capture_background(false);
                                }
                                if step.need_render {
                                    host.present_frame();
                                }
                            }
                        }
                    }
                });
                if need_hide {
                    let _ = KillTimer(hwnd, TIMER_ANIM_ID);
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
            } else if wparam.0 == TIMER_GESTURE_ID {
                let mut need_show = false;
                let mut need_timer = false;
                let mut timer_ms = 8u32;
                let mut enabled = true;
                let mut allow_gaming = false;
                let mut auto_gaming_check = false;
                let mut fullscreen_cached = false;
                let mut need_fullscreen_refresh = false;
                HOST.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(ref mut host) = *guard {
                            enabled = host.engine.settings.gesture_enabled;
                            allow_gaming = host.engine.settings.gesture_active_while_gaming;
                            fullscreen_cached = host.cached_fullscreen_active;
                            if host.engine.settings.auto_gaming_mode || (enabled && !allow_gaming) {
                                let now_ms = host.engine.elapsed_ms();
                                if now_ms.saturating_sub(host.last_auto_game_check_ms) >= 1000 {
                                    host.last_auto_game_check_ms = now_ms;
                                    need_fullscreen_refresh = true;
                                    auto_gaming_check = host.engine.settings.auto_gaming_mode;
                                }
                            }
                            let osd_active =
                                host.engine.visible || host.mixer_open || host.mixer_expand_t > 0.01;
                            if !enabled || host.engine.is_dragging || osd_active {
                                host.gesture.reset();
                                host.pending_spawn = false;
                            }
                        }
                    }
                });
                if need_fullscreen_refresh {
                    let active = is_game_or_fullscreen_active();
                    fullscreen_cached = active;
                    HOST.with(|cell| {
                        if let Ok(mut guard) = cell.try_borrow_mut() {
                            if let Some(ref mut host) = *guard {
                                host.cached_fullscreen_active = active;
                                if auto_gaming_check && host.engine.set_auto_gaming_active(active) {
                                    host.apply_display_affinity();
                                    if host.engine.visible {
                                        if !host.engine.settings.gaming_mode {
                                            host.capture_background(true);
                                        }
                                        host.present_frame();
                                    }
                                }
                            }
                        }
                    });
                }
                if !enabled {
                    return LRESULT(0);
                }
                if !allow_gaming && fullscreen_cached {
                    HOST.with(|cell| {
                        if let Ok(mut guard) = cell.try_borrow_mut() {
                            if let Some(ref mut host) = *guard {
                                host.gesture.reset();
                                host.pending_spawn = false;
                            }
                        }
                    });
                    return LRESULT(0);
                }
                let mut pt = POINT::default();
                if GetCursorPos(&mut pt).is_ok() {
                    HOST.with(|cell| {
                        if let Ok(mut guard) = cell.try_borrow_mut() {
                            if let Some(ref mut host) = *guard {
                                let osd_active = host.engine.visible
                                    || host.mixer_open
                                    || host.mixer_expand_t > 0.01;
                                if host.engine.is_dragging || osd_active {
                                    host.gesture.reset();
                                    host.pending_spawn = false;
                                    return;
                                }
                                let now_ms = host.engine.elapsed_ms();
                                if host.pending_spawn {
                                    let dt_ms = now_ms.saturating_sub(host.settle_prev_tick_ms);
                                    host.settle_prev_tick_ms = now_ms;
                                    let dx = (pt.x - host.settle_last_x) as f32;
                                    let dy = (pt.y - host.settle_last_y) as f32;

                                    // Track extra rotation while waiting to settle: if user keeps
                                    // spinning beyond allowed max turns, cancel!
                                    let vx = pt.x as f32 - host.pending_prev_x;
                                    let vy = pt.y as f32 - host.pending_prev_y;
                                    if vx.hypot(vy) >= 7.0 {
                                        if host.pending_has_vec {
                                            let cross =
                                                host.pending_prev_vx * vy - host.pending_prev_vy * vx;
                                            let dot =
                                                host.pending_prev_vx * vx + host.pending_prev_vy * vy;
                                            let dtheta = cross.atan2(dot);
                                            if dtheta.abs() < 2.8
                                                && dtheta * host.pending_dir > 0.0
                                            {
                                                host.pending_extra_rad += dtheta.abs();
                                            }
                                        }
                                        host.pending_prev_vx = vx;
                                        host.pending_prev_vy = vy;
                                        host.pending_has_vec = true;
                                        host.pending_prev_x = pt.x as f32;
                                        host.pending_prev_y = pt.y as f32;
                                    }
                                    if host.pending_extra_rad
                                        >= host.gesture.max_extra_rad_while_settling()
                                    {
                                        host.pending_spawn = false;
                                        host.gesture.cancel_with_cooldown(now_ms);
                                        return;
                                    }

                                    if dx.hypot(dy) <= 6.0 {
                                        host.settle_still_ms += dt_ms;
                                    } else {
                                        host.settle_still_ms = 0;
                                        host.settle_last_x = pt.x;
                                        host.settle_last_y = pt.y;
                                    }
                                    let timed_out =
                                        now_ms.saturating_sub(host.pending_since_ms) >= 850;
                                    if host.settle_still_ms >= 150 || timed_out {
                                        host.pending_spawn = false;
                                        host.gesture.reset();
                                        let (vol, muted) = if host.engine.initialized {
                                            (host.engine.last_vol, host.engine.last_muted)
                                        } else {
                                            (host.engine.display_vol, host.engine.muted)
                                        };
                                        let (s, t) =
                                            host.trigger_show_at_cursor(pt.x, pt.y, vol, muted);
                                        need_show = s;
                                        need_timer = t;
                                        if host.engine.settings.gaming_mode {
                                            timer_ms = 33;
                                        }
                                    }
                                } else if let Some(dir) =
                                    host.gesture.push(pt.x as f32, pt.y as f32, now_ms)
                                {
                                    // Gesture detected: wait until the user stops wobbling/moving
                                    // before popping the OSD directly under the resting cursor.
                                    host.pending_spawn = true;
                                    host.pending_since_ms = now_ms;
                                    host.pending_dir = dir;
                                    host.pending_extra_rad = 0.0;
                                    host.pending_prev_x = pt.x as f32;
                                    host.pending_prev_y = pt.y as f32;
                                    host.pending_has_vec = false;
                                    host.settle_prev_tick_ms = now_ms;
                                    host.settle_still_ms = 0;
                                    host.settle_last_x = pt.x;
                                    host.settle_last_y = pt.y;
                                }
                            }
                        }
                    });
                }
                if need_show {
                    let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                }
                if need_timer {
                    let _ = SetTimer(hwnd, TIMER_ANIM_ID, timer_ms, None);
                }
            } else if wparam.0 == TIMER_HIDE_OSD_ID {
                let mut stop_timer = false;
                HOST.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(ref mut host) = *guard {
                            if host.engine.settings.hide_windows_osd {
                                host.osd_hider.hide_if_found();
                                if host.engine.elapsed_ms() >= host.hide_osd_burst_until_ms {
                                    stop_timer = true;
                                }
                            } else {
                                stop_timer = true;
                            }
                        }
                    }
                });
                if stop_timer {
                    sync_hide_osd_timer(hwnd, false);
                }
            }
            LRESULT(0)
        }
        WM_SETCURSOR => {
            if (lparam.0 & 0xFFFF) == 1 {
                let _ = SetCursor(LoadCursorW(None, IDC_ARROW).unwrap_or_default());
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_RBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut ensure_timer = false;
            let mut timer_ms = 12u32;
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(ref mut host) = *guard {
                        let px = x as f32 - (CANVAS_W - PILL_W) as f32 * 0.5;
                        let py = y as f32 - (CANVAS_H - PILL_H) as f32 * 0.5;
                        let inside_pill = if host.mixer_open || host.mixer_expand_t > 0.01 {
                            hit_test_mixer(
                                x,
                                y,
                                host.mixer_last_pill_h,
                                host.mixer_apps.len().saturating_sub(host.mixer_scroll).min(MAX_VISIBLE_APPS),
                            ) != MixerHit::Outside
                        } else {
                            px >= -4.0 && px <= PILL_W as f32 + 4.0 && py >= -4.0 && py <= PILL_H as f32 + 4.0
                        };
                        if inside_pill {
                            host.toggle_mixer();
                            ensure_timer = true;
                            if host.engine.settings.gaming_mode {
                                timer_ms = 24;
                            }
                        }
                    }
                }
            });
            if ensure_timer {
                let _ = SetTimer(hwnd, TIMER_ANIM_ID, timer_ms, None);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut start_capture = false;
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(ref mut host) = *guard {
                        if host.mixer_open || host.mixer_expand_t > 0.05 {
                            if is_over_scrollbar(x, y, host.mixer_last_pill_h, host.mixer_apps.len()) {
                                host.mixer_sb_dragging = true;
                                host.mixer_sb_hover_target = 1.0;
                                host.engine.fading_out = false;
                                host.engine.fade_linear = 1.0;
                                host.engine.hold_remaining_ms = 1000.0;
                                host.mixer_anchor_mouse_pos = Some((x, y));
                                let next_scroll = scroll_index_for_mixer_y(y, host.mixer_apps.len());
                                host.mixer_scroll = next_scroll;
                                host.mixer_dirty = true;
                                host.present_mixer_frame();
                                start_capture = true;
                                return;
                            }
                            let visible_apps = host
                                .mixer_apps
                                .len()
                                .saturating_sub(host.mixer_scroll)
                                .min(MAX_VISIBLE_APPS);
                            match hit_test_mixer(x, y, host.mixer_last_pill_h, visible_apps) {
                                MixerHit::Outside => {
                                    host.engine.hold_remaining_ms = 0.0;
                                    host.engine.fading_out = true;
                                }
                                MixerHit::RowIcon(0) => {
                                    host.engine.fading_out = false;
                                    host.engine.fade_linear = 1.0;
                                    host.engine.hold_remaining_ms = 1000.0;
                                    host.mixer_anchor_mouse_pos = Some((x, y));
                                    if let Some(ref audio) = host.audio {
                                        audio.request_toggle_mute();
                                    }
                                    host.mixer_dirty = true;
                                    host.present_mixer_frame();
                                }
                                MixerHit::RowIcon(slot) => {
                                    host.engine.fading_out = false;
                                    host.engine.fade_linear = 1.0;
                                    host.engine.hold_remaining_ms = 1000.0;
                                    host.mixer_anchor_mouse_pos = Some((x, y));
                                    let idx = host.mixer_scroll + (slot - 1);
                                    if let Some(app) = host.mixer_apps.get_mut(idx) {
                                        if let Some(next_muted) = host.mixer.toggle_app_mute(app.pid) {
                                            app.muted = next_muted;
                                            host.mixer_dirty = true;
                                            host.present_mixer_frame();
                                        }
                                    }
                                }
                                MixerHit::RowBar(0) => {
                                    host.engine.fading_out = false;
                                    host.engine.fade_linear = 1.0;
                                    host.engine.hold_remaining_ms = 1000.0;
                                    host.mixer_anchor_mouse_pos = Some((x, y));
                                    host.mixer_drag_row = Some(0);
                                    host.engine.is_dragging = true;
                                    let vol = volume_for_mixer_x(x, true);
                                    host.engine.target_vol = vol;
                                    host.engine.display_vol = vol;
                                    host.engine.muted = false;
                                    if let Some(ref audio) = host.audio {
                                        audio.request_set_volume(vol);
                                    }
                                    host.mixer_dirty = true;
                                    host.present_mixer_frame();
                                    start_capture = true;
                                }
                                MixerHit::RowBar(slot) => {
                                    let idx = host.mixer_scroll + (slot - 1);
                                    if let Some(app) = host.mixer_apps.get_mut(idx) {
                                        host.engine.fading_out = false;
                                        host.engine.fade_linear = 1.0;
                                        host.engine.hold_remaining_ms = 1000.0;
                                        host.mixer_anchor_mouse_pos = Some((x, y));
                                        host.mixer_drag_row = Some(slot);
                                        host.engine.is_dragging = true;
                                        let vol = volume_for_mixer_x(x, false);
                                        app.volume = vol;
                                        if vol > 0.005 {
                                            app.muted = false;
                                        }
                                        host.mixer.set_app_volume(app.pid, vol);
                                        host.mixer_dirty = true;
                                        host.present_mixer_frame();
                                        start_capture = true;
                                    }
                                }
                                MixerHit::Body => {}
                            }
                            return;
                        }

                        let px = x as f32 - (CANVAS_W - PILL_W) as f32 * 0.5;
                        let py = y as f32 - (CANVAS_H - PILL_H) as f32 * 0.5;
                        if px < -4.0 || px > PILL_W as f32 + 4.0 || py < -4.0 || py > PILL_H as f32 + 4.0 {
                            return;
                        }
                        host.engine.fading_out = false;
                        host.engine.hold_remaining_ms = 1250.0;

                        if px < BAR_X as f32 - 6.0 {
                            if let Some(ref audio) = host.audio {
                                audio.request_toggle_mute();
                            }
                            return;
                        }
                        if px <= (BAR_X + BAR_W) as f32 + 14.0 {
                            host.engine.is_dragging = true;
                            let vol = host.engine.apply_drag_at_client_x(x);
                            if let Some(ref audio) = host.audio {
                                audio.request_set_volume(vol);
                            }
                            let step = host.engine.step_animation(true);
                            if step.need_render {
                                host.present_frame();
                            }
                            start_capture = true;
                        }
                    }
                }
            });
            if start_capture {
                SetCapture(hwnd);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(ref mut host) = *guard {
                        if host.mixer_open || host.mixer_expand_t > 0.05 {
                            // Relative parallax from the cursor spot where the mixer opened so the
                            // reflection angle never jumps when switching from pill to box.
                            let half_w = (PILL_W as f32 * 0.5).max(1.0);
                            let half_h = (host.mixer_last_pill_h as f32 * 0.5).max(1.0);
                            let (ax, ay) = match host.mixer_orbit_anchor_xy {
                                Some(pos) => pos,
                                None => {
                                    host.mixer_orbit_anchor_xy = Some((x, y));
                                    (x, y)
                                }
                            };
                            host.mixer_target_nx = ((x - ax) as f32 / half_w * 0.65).clamp(-0.9, 0.9);
                            host.mixer_target_ny = ((y - ay) as f32 / half_h * 0.65).clamp(-0.9, 0.9);

                            if host.mixer_sb_dragging {
                                host.mixer_sb_hover_target = 1.0;
                                host.engine.fading_out = false;
                                host.engine.fade_linear = 1.0;
                                host.engine.hold_remaining_ms = 1000.0;
                                host.mixer_anchor_mouse_pos = Some((x, y));
                                let next_scroll = scroll_index_for_mixer_y(y, host.mixer_apps.len());
                                if next_scroll != host.mixer_scroll {
                                    host.mixer_scroll = next_scroll;
                                    host.mixer_dirty = true;
                                    host.present_mixer_frame();
                                }
                            } else if let Some(slot) = host.mixer_drag_row {
                                host.engine.fading_out = false;
                                host.engine.fade_linear = 1.0;
                                host.engine.hold_remaining_ms = 1000.0;
                                host.mixer_anchor_mouse_pos = Some((x, y));
                                if slot == 0 {
                                    let vol = volume_for_mixer_x(x, true);
                                    host.engine.target_vol = vol;
                                    host.engine.display_vol = vol;
                                    host.engine.muted = false;
                                    if let Some(ref audio) = host.audio {
                                        audio.request_set_volume(vol);
                                    }
                                } else {
                                    let idx = host.mixer_scroll + (slot - 1);
                                    if let Some(app) = host.mixer_apps.get_mut(idx) {
                                        let vol = volume_for_mixer_x(x, false);
                                        app.volume = vol;
                                        if vol > 0.005 {
                                            app.muted = false;
                                        }
                                        host.mixer.set_app_volume(app.pid, vol);
                                    }
                                }
                                host.mixer_dirty = true;
                                host.present_mixer_frame();
                            } else if host.mixer_open && !host.engine.fading_out {
                                host.mixer_sb_hover_target = if is_over_scrollbar(
                                    x,
                                    y,
                                    host.mixer_last_pill_h,
                                    host.mixer_apps.len(),
                                ) {
                                    1.0
                                } else {
                                    0.0
                                };
                                // Moving the mouse without clicking resets the auto-hide timer to 1.0s.
                                let moved_dist = match host.mixer_anchor_mouse_pos {
                                    Some((ax, ay)) => (x - ax).abs() + (y - ay).abs(),
                                    None => {
                                        host.mixer_anchor_mouse_pos = Some((x, y));
                                        0
                                    }
                                };
                                if moved_dist > 4 {
                                    host.mixer_anchor_mouse_pos = Some((x, y));
                                    host.engine.hold_remaining_ms = 1000.0;
                                }
                            }
                            return;
                        }

                        if host.engine.is_dragging {
                            let vol = host.engine.apply_drag_at_client_x(x);
                            if let Some(ref audio) = host.audio {
                                audio.request_set_volume(vol);
                            }
                            let step = host.engine.step_animation(true);
                            if step.need_render {
                                host.present_frame();
                            }
                        } else if !host.gesture_released {
                            let px = x as f32 - (CANVAS_W - PILL_W) as f32 * 0.5;
                            let py = y as f32 - (CANVAS_H - PILL_H) as f32 * 0.5;
                            if px >= 0.0 && px <= PILL_W as f32 && py >= 0.0 && py <= PILL_H as f32 {
                                host.engine.fading_out = false;
                                host.engine.hold_remaining_ms =
                                    host.engine.hold_remaining_ms.max(1000.0);
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut stop_capture = false;
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(ref mut host) = *guard {
                        if host.engine.is_dragging || host.mixer_drag_row.is_some() || host.mixer_sb_dragging {
                            host.engine.is_dragging = false;
                            let was_mixer_drag = host.mixer_drag_row.take().is_some();
                            let was_sb_drag = host.mixer_sb_dragging;
                            host.mixer_sb_dragging = false;
                            if was_mixer_drag || was_sb_drag {
                                host.engine.fading_out = false;
                                host.engine.fade_linear = 1.0;
                                host.engine.hold_remaining_ms = 1000.0;
                                host.mixer_anchor_mouse_pos = Some((x, y));
                                host.mixer_sb_hover_target = if is_over_scrollbar(
                                    x,
                                    y,
                                    host.mixer_last_pill_h,
                                    host.mixer_apps.len(),
                                ) {
                                    1.0
                                } else {
                                    0.0
                                };
                                host.mixer_dirty = true;
                                host.present_mixer_frame();
                            } else if host.spawned_by_gesture {
                                // ~0.72s hold + ~0.28s fade-out = ~1.0s total after releasing.
                                host.engine.hold_remaining_ms = 720.0;
                                host.gesture_released = true;
                            } else {
                                host.engine.hold_remaining_ms = 1250.0;
                            }
                            stop_capture = true;
                        }
                    }
                }
            });
            if stop_capture {
                let _ = ReleaseCapture();
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(ref mut host) = *guard {
                        host.engine.is_dragging = false;
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let wheel_delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(ref mut host) = *guard {
                        if host.mixer_open || host.mixer_expand_t > 0.05 {
                            let max_scroll = host.mixer_apps.len().saturating_sub(MAX_VISIBLE_APPS);
                            if max_scroll > 0 {
                                if wheel_delta > 0 {
                                    host.mixer_scroll = host.mixer_scroll.saturating_sub(1);
                                } else {
                                    host.mixer_scroll = (host.mixer_scroll + 1).min(max_scroll);
                                }
                                host.mixer_dirty = true;
                                host.present_mixer_frame();
                            }
                            host.engine.fading_out = false;
                            host.engine.fade_linear = 1.0;
                            host.engine.hold_remaining_ms = 1000.0;
                            host.mixer_anchor_mouse_pos = None;
                            return;
                        }

                        let vol = host.engine.apply_wheel_delta(wheel_delta > 0);
                        if let Some(ref audio) = host.audio {
                            audio.request_set_volume(vol);
                        }
                        let step = host.engine.step_animation(true);
                        if step.need_render {
                            host.present_frame();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_APP_TRAY => {
            if lparam.0 as u32 == WM_RBUTTONUP {
                let mut pt = POINT::default();
                let _ = GetCursorPos(&mut pt);
                let mut blur_on = false;
                HOST.with(|cell| {
                    if let Ok(guard) = cell.try_borrow() {
                        if let Some(ref host) = *guard {
                            blur_on = host.engine.settings.live_blur_mode;
                        }
                    }
                });
                if let Ok(menu) = CreatePopupMenu() {
                    let _ = AppendMenuW(menu, MF_STRING, CMD_SETTINGS, w!("Settings..."));
                    let blur_flag = MF_STRING | if blur_on { MF_CHECKED } else { MF_UNCHECKED };
                    let _ = AppendMenuW(
                        menu,
                        blur_flag,
                        CMD_TOGGLE_BLUR,
                        w!("Live Blur (exclude from capture)"),
                    );
                    let _ = AppendMenuW(menu, MF_STRING, CMD_EXIT, w!("Quit"));
                    let _ = SetForegroundWindow(hwnd);
                    let _ = TrackPopupMenu(menu, TPM_LEFTALIGN | TPM_BOTTOMALIGN, pt.x, pt.y, 0, hwnd, None);
                    let _ = DestroyMenu(menu);
                }
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let cmd = wparam.0 & 0xFFFF;
            if cmd == CMD_EXIT {
                PostQuitMessage(0);
            } else if cmd == CMD_SETTINGS {
                if let Ok(exe) = std::env::current_exe() {
                    if let Some(dir) = exe.parent() {
                        let settings_exe = dir.join("RustyVolumeMeterSettings.exe");
                        let _ = std::process::Command::new(settings_exe).spawn();
                    }
                }
            } else if cmd == CMD_TOGGLE_BLUR {
                HOST.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(ref mut host) = *guard {
                            let mut s = host.engine.settings;
                            s.live_blur_mode = !s.live_blur_mode;
                            save_settings(&s);
                            host.engine.apply_settings(s);
                            host.apply_display_affinity();
                            if host.engine.visible {
                                if s.live_blur_mode {
                                    host.capture_background(true);
                                } else {
                                    host.engine.build_pill_base_cache();
                                }
                                host.present_frame();
                            }
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
