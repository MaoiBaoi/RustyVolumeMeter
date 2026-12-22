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
    BitBlt, CreateCompatibleDC, CreateDIBSection, CreateRectRgn, DeleteDC, DeleteObject, GetDC,
    GetMonitorInfoW, MonitorFromWindow, ReleaseDC, SelectObject, SetStretchBltMode, SetWindowRgn,
    StretchBlt, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION,
    DIB_RGB_COLORS, HALFTONE, HBITMAP, HDC, HGDIOBJ, HRGN, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    SRCCOPY,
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
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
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
    FindWindowExW, FindWindowW, GetClassNameW, GetCursorPos, GetForegroundWindow,
    GetLayeredWindowAttributes, GetMessageW, GetSystemMetrics, GetWindowLongPtrW, GetWindowRect,
    GetWindowThreadProcessId, IsWindow, IsWindowVisible, KillTimer, LoadCursorW, LoadIconW,
    LoadImageW, PeekMessageW, PostMessageW, PostQuitMessage, RegisterClassExW,
    RegisterWindowMessageW, SendMessageW, SetCursor, SetForegroundWindow,
    SetLayeredWindowAttributes, SetProcessDPIAware, SetTimer, SetWindowDisplayAffinity,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, SystemParametersInfoW, TrackPopupMenu,
    TranslateMessage, UpdateLayeredWindow, CS_HREDRAW, CS_VREDRAW, EVENT_OBJECT_SHOW, GWL_EXSTYLE,
    HICON, ICON_BIG, ICON_SMALL, IDC_ARROW, IDC_SIZEALL, IDI_INFORMATION, IMAGE_ICON,
    LAYERED_WINDOW_ATTRIBUTES_FLAGS, LR_DEFAULTCOLOR, LWA_ALPHA, MA_NOACTIVATE, MF_CHECKED,
    MF_STRING, MF_UNCHECKED, MSG, OBJID_WINDOW, PM_NOREMOVE, SM_CXICON, SM_CXSCREEN, SM_CXSMICON,
    SM_CXVIRTUALSCREEN, SM_CYICON, SM_CYSCREEN, SM_CYSMICON, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
    SM_YVIRTUALSCREEN, SPI_GETWORKAREA, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE,
    SW_SHOWNOACTIVATE, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
    ULW_ALPHA, WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS,
    WM_APP, WM_CAPTURECHANGED, WM_COMMAND, WM_DESTROY, WM_DISPLAYCHANGE, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_POWERBROADCAST, WM_RBUTTONUP,
    WM_SETCURSOR, WM_SETICON, WM_TIMER, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::config::{
    install_panic_hook, load_settings, log_line, save_settings, set_debug_logging_enabled,
};
use crate::core::gesture::CircleGestureDetector;
use crate::core::mixer_ui::{
    hit_test_mixer, is_over_scrollbar, mixer_expanded_height_for_apps, render_mixer_frame_cached,
    scroll_index_for_mixer_y, volume_for_mixer_x, AppAudioItem, MixerBlurCache, MixerHit,
    MAX_VISIBLE_APPS, MIXER_APPS_TOP, MIXER_MAX_CANVAS_H, MIXER_OX, MIXER_OY, MIXER_ROW_H, MIXER_W,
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
const WM_APP_QUIT: u32 = WM_APP + 12;
const WM_APP_PLACE_OSD: u32 = WM_APP + 13;
const WM_APP_PLACE_QUERY: u32 = WM_APP + 14;

const TIMER_ANIM_ID: usize = 1;
const TIMER_GESTURE_ID: usize = 2;
const TIMER_HIDE_OSD_ID: usize = 3;
const TIMER_AUDIO_RETRY_ID: usize = 4;

#[link(name = "winmm")]
extern "system" {
    fn timeBeginPeriod(u_period: u32) -> u32;
    fn timeEndPeriod(u_period: u32) -> u32;
}

static HIGH_RES_TIMER_ACTIVE: AtomicBool = AtomicBool::new(false);

unsafe fn start_anim_timer(hwnd: HWND, ms: u32) {
    if !HIGH_RES_TIMER_ACTIVE.swap(true, Ordering::AcqRel) {
        let _ = timeBeginPeriod(1);
    }
    let _ = SetTimer(hwnd, TIMER_ANIM_ID, ms, None);
}

unsafe fn stop_anim_timer(hwnd: HWND) {
    let _ = KillTimer(hwnd, TIMER_ANIM_ID);
    if HIGH_RES_TIMER_ACTIVE.swap(false, Ordering::AcqRel) {
        let _ = timeEndPeriod(1);
    }
}
const GESTURE_POLL_MS: u32 = 30;
const HIDE_OSD_POLL_MS: u32 = 80;
const HIDE_OSD_BURST_MS: u64 = 1200;
const AUDIO_RETRY_MS: u32 = 1500;
const PBT_APMRESUMESUSPEND: usize = 0x0007;
const PBT_APMRESUMEAUTOMATIC: usize = 0x0012;
const CMD_EXIT: usize = 1001;
const CMD_TOGGLE_BLUR: usize = 1002;
const CMD_SETTINGS: usize = 1003;

static TASKBAR_CREATED_MSG: AtomicU32 = AtomicU32::new(0);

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

pub fn quit_osd() -> bool {
    if let Some(hwnd) = find_osd_window() {
        unsafe {
            let _ = PostMessageW(hwnd, WM_APP_QUIT, WPARAM(0), LPARAM(0));
        }
        true
    } else {
        false
    }
}

pub fn toggle_osd_placement() -> bool {
    if let Some(hwnd) = find_osd_window() {
        unsafe {
            let _ = PostMessageW(hwnd, WM_APP_PLACE_OSD, WPARAM(0), LPARAM(0));
        }
        true
    } else {
        false
    }
}

pub fn is_osd_placement_active() -> bool {
    if let Some(hwnd) = find_osd_window() {
        unsafe { SendMessageW(hwnd, WM_APP_PLACE_QUERY, WPARAM(0), LPARAM(0)).0 != 0 }
    } else {
        false
    }
}

pub(super) unsafe fn on_placement_bar_slider_start(pct: u32) {
    HOST.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            if let Some(ref mut host) = *guard {
                if !host.placement_mode {
                    return;
                }
                host.placement_ui.set_slider_dragging(true);
                host.apply_placement_scale(pct);
            }
        }
    });
}

pub(super) unsafe fn on_placement_bar_move(_x: i32, _y: i32, pct: u32, over_done: bool) {
    HOST.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            if let Some(ref mut host) = *guard {
                if !host.placement_mode {
                    return;
                }
                if host.placement_ui.slider_dragging() {
                    host.apply_placement_scale(pct);
                } else if host.placement_ui.set_done_state(over_done, host.placement_ui.done_pressed()) {
                    host.placement_ui.redraw_bar();
                }
            }
        }
    });
}

pub(super) unsafe fn on_placement_badge_drag_start() {
    HOST.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            if let Some(ref mut host) = *guard {
                if !host.placement_mode {
                    return;
                }
                host.placement_dragging = true;
                let mut pt = POINT::default();
                let _ = GetCursorPos(&mut pt);
                host.placement_grab_offset = (pt.x - host.win_left, pt.y - host.win_top);
            }
        }
    });
}

pub(super) unsafe fn on_placement_badge_drag_move() {
    HOST.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            if let Some(ref mut host) = *guard {
                if !host.placement_mode || !host.placement_dragging {
                    return;
                }
                let mut pt = POINT::default();
                if GetCursorPos(&mut pt).is_ok() {
                    let (sw, sh) = host.scaled_pill_canvas();
                    let vs_left = GetSystemMetrics(SM_XVIRTUALSCREEN);
                    let vs_top = GetSystemMetrics(SM_YVIRTUALSCREEN);
                    let vs_w = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(GetSystemMetrics(SM_CXSCREEN));
                    let vs_h = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(GetSystemMetrics(SM_CYSCREEN));
                    let max_x = (vs_left + vs_w - sw).max(vs_left);
                    let max_y = (vs_top + vs_h - sh).max(vs_top);
                    host.win_left = (pt.x - host.placement_grab_offset.0).clamp(vs_left, max_x);
                    host.win_top = (pt.y - host.placement_grab_offset.1).clamp(vs_top, max_y);
                    if !host.engine.settings.gaming_mode && host.engine.settings.live_blur_mode {
                        host.capture_background(true);
                    }
                    host.engine.frame_dirty = true;
                    host.present_frame();
                    host.update_placement_ui();
                }
            }
        }
    });
}

pub(super) unsafe fn on_placement_badge_drag_end() {
    HOST.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            if let Some(ref mut host) = *guard {
                if !host.placement_mode || !host.placement_dragging {
                    return;
                }
                host.placement_dragging = false;
                let mut s = host.engine.settings;
                s.osd_pos_x = Some(host.win_left);
                s.osd_pos_y = Some(host.win_top);
                save_settings(&s);
                host.engine.settings = s;
                if !host.engine.settings.gaming_mode {
                    host.capture_background(true);
                }
                host.engine.frame_dirty = true;
                host.present_frame();
                host.update_placement_ui();
                log_line("Place", &format!("Saved OSD position via badge ({}, {})", host.win_left, host.win_top));
            }
        }
    });
}

pub(super) unsafe fn on_placement_badge_capture_lost() {
    HOST.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            if let Some(ref mut host) = *guard {
                host.placement_dragging = false;
            }
        }
    });
}

pub(super) unsafe fn on_placement_badge_right_click() {
    let mut main_hwnd = HWND::default();
    HOST.with(|cell| {
        if let Ok(guard) = cell.try_borrow() {
            if let Some(ref host) = *guard {
                if host.placement_mode {
                    main_hwnd = host.hwnd;
                }
            }
        }
    });
    if !main_hwnd.0.is_null() {
        let _ = PostMessageW(main_hwnd, WM_APP_PLACE_OSD, WPARAM(0), LPARAM(0));
    }
}

pub(super) unsafe fn on_placement_bar_up(released_done: bool) {
    let mut exit_now = false;
    let mut main_hwnd = HWND::default();
    HOST.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            if let Some(ref mut host) = *guard {
                if !host.placement_mode {
                    return;
                }
                let was_slider = host.placement_ui.slider_dragging();
                let was_done = host.placement_ui.done_pressed();
                host.placement_ui.set_slider_dragging(false);
                host.placement_ui.set_done_state(released_done, false);
                if was_slider {
                    let mut s = host.engine.settings;
                    s.osd_pos_x = Some(host.win_left);
                    s.osd_pos_y = Some(host.win_top);
                    save_settings(&s);
                    host.engine.settings = s;
                    host.placement_ui.redraw_bar();
                    log_line(
                        "Place",
                        &format!(
                            "Saved scale={}% pos=({}, {})",
                            s.osd_scale_pct, host.win_left, host.win_top
                        ),
                    );
                } else if was_done && released_done {
                    let mut s = host.engine.settings;
                    s.osd_pos_x = Some(host.win_left);
                    s.osd_pos_y = Some(host.win_top);
                    save_settings(&s);
                    host.engine.settings = s;
                    main_hwnd = host.hwnd;
                    exit_now = true;
                    log_line(
                        "Place",
                        &format!(
                            "Confirmed via Done: scale={}% pos=({}, {})",
                            s.osd_scale_pct, host.win_left, host.win_top
                        ),
                    );
                } else {
                    host.placement_ui.redraw_bar();
                }
            }
        }
    });
    if exit_now && !main_hwnd.0.is_null() {
        let _ = PostMessageW(main_hwnd, WM_APP_PLACE_OSD, WPARAM(0), LPARAM(0));
    }
}

pub(super) unsafe fn on_placement_bar_done_pressed(pressed: bool) {
    HOST.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            if let Some(ref mut host) = *guard {
                if host.placement_ui.set_done_state(true, pressed) {
                    host.placement_ui.redraw_bar();
                }
            }
        }
    });
}

pub(super) unsafe fn on_placement_bar_capture_lost() {
    HOST.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            if let Some(ref mut host) = *guard {
                host.placement_ui.set_slider_dragging(false);
                host.placement_ui.set_done_state(false, false);
                if host.placement_mode {
                    host.placement_ui.redraw_bar();
                }
            }
        }
    });
}

#[inline]
fn premul_argb(c: u32) -> u32 {
    let a = (c >> 24) & 0xFF;
    if a == 0 {
        0
    } else if a == 255 {
        c
    } else {
        let r = (((c >> 16) & 0xFF) * a + 127) / 255;
        let g = (((c >> 8) & 0xFF) * a + 127) / 255;
        let b = ((c & 0xFF) * a + 127) / 255;
        (a << 24) | (r << 16) | (g << 8) | b
    }
}

/// Blits a 2x-supersampled straight-alpha ARGB region placed at `(off_x2, off_y2)` inside
/// a `(logical_w * 2) x (logical_h * 2)` canvas directly into a premultiplied BGRA DIB of
/// size `dst_w x dst_h`. Never upscales below 200%, so every scale 70%-200% stays razor-sharp.
#[allow(clippy::too_many_arguments)]
fn blit_2x_region_to_dib(
    src: &[u32],
    src_w2: i32,
    src_h2: i32,
    off_x2: i32,
    off_y2: i32,
    logical_w: i32,
    logical_h: i32,
    dst: &mut [u32],
    dst_w: i32,
    dst_h: i32,
) {
    dst.fill(0);
    if src.is_empty() || src_w2 <= 0 || src_h2 <= 0 || dst_w <= 0 || dst_h <= 0 {
        return;
    }

    let full_w2 = logical_w * crate::core::SS;
    let full_h2 = logical_h * crate::core::SS;

    // Exact 200% scale: direct 1:1 native copy from the 2x supersampled buffer.
    if dst_w == full_w2 && dst_h == full_h2 {
        let copy_h = src_h2.min(dst_h - off_y2).max(0);
        let copy_w = src_w2.min(dst_w - off_x2).max(0);
        for sy in 0..copy_h {
            let dy = off_y2 + sy;
            if dy < 0 || dy >= dst_h {
                continue;
            }
            let srow = (sy * src_w2) as usize;
            let drow = (dy * dst_w + off_x2) as usize;
            for sx in 0..copy_w {
                let dx = off_x2 + sx;
                if dx < 0 || dx >= dst_w {
                    continue;
                }
                dst[drow + sx as usize] = premul_argb(src[srow + sx as usize]);
            }
        }
        return;
    }

    // Exact 100% scale: fast exact 2x2 box downsample.
    if dst_w == logical_w && dst_h == logical_h && (off_x2 & 1) == 0 && (off_y2 & 1) == 0 {
        let ox = off_x2 / 2;
        let oy = off_y2 / 2;
        let lh = (src_h2 / 2).min(dst_h - oy).max(0);
        let lw = (src_w2 / 2).min(dst_w - ox).max(0);
        for y in 0..lh {
            let dy = oy + y;
            if dy < 0 || dy >= dst_h {
                continue;
            }
            let sy = (y * 2) as usize;
            let drow = (dy * dst_w + ox) as usize;
            for x in 0..lw {
                let dx = ox + x;
                if dx < 0 || dx >= dst_w {
                    continue;
                }
                let sx = (x * 2) as usize;
                let c00 = src[sy * src_w2 as usize + sx];
                let c10 = src[sy * src_w2 as usize + sx + 1];
                let c01 = src[(sy + 1) * src_w2 as usize + sx];
                let c11 = src[(sy + 1) * src_w2 as usize + sx + 1];
                let a = (((c00 >> 24) & 0xFF) + ((c10 >> 24) & 0xFF) + ((c01 >> 24) & 0xFF) + ((c11 >> 24) & 0xFF) + 2) >> 2;
                let r = (((c00 >> 16) & 0xFF) + ((c10 >> 16) & 0xFF) + ((c01 >> 16) & 0xFF) + ((c11 >> 16) & 0xFF) + 2) >> 2;
                let g = (((c00 >> 8) & 0xFF) + ((c10 >> 8) & 0xFF) + ((c01 >> 8) & 0xFF) + ((c11 >> 8) & 0xFF) + 2) >> 2;
                let b = ((c00 & 0xFF) + (c10 & 0xFF) + (c01 & 0xFF) + (c11 & 0xFF) + 2) >> 2;
                dst[drow + x as usize] = premul_argb((a << 24) | (r << 16) | (g << 8) | b);
            }
        }
        return;
    }

    // General scale (70%-199%): crisp premultiplied box/bilinear resampling from 2x source.
    let inv_sx = full_w2 as f32 / dst_w as f32;
    let inv_sy = full_h2 as f32 / dst_h as f32;
    let max_x = src_w2 - 1;
    let max_y = src_h2 - 1;
    let sample_pm = |ix: i32, iy: i32| -> (f32, f32, f32, f32) {
        if ix < 0 || ix > max_x || iy < 0 || iy > max_y {
            return (0.0, 0.0, 0.0, 0.0);
        }
        let c = src[(iy * src_w2 + ix) as usize];
        let a = ((c >> 24) & 0xFF) as f32;
        if a <= 0.0 {
            return (0.0, 0.0, 0.0, 0.0);
        }
        let af = a / 255.0;
        (
            ((c >> 16) & 0xFF) as f32 * af,
            ((c >> 8) & 0xFF) as f32 * af,
            (c & 0xFF) as f32 * af,
            a,
        )
    };

    for dy in 0..dst_h {
        let sy_f = (dy as f32 + 0.5) * inv_sy - 0.5 - off_y2 as f32;
        if sy_f < -1.0 || sy_f > src_h2 as f32 {
            continue;
        }
        let drow = (dy * dst_w) as usize;
        let y0 = sy_f.floor() as i32;
        let y1 = y0 + 1;
        let fy = sy_f - y0 as f32;
        let one_fy = 1.0 - fy;
        for dx in 0..dst_w {
            let sx_f = (dx as f32 + 0.5) * inv_sx - 0.5 - off_x2 as f32;
            if sx_f < -1.0 || sx_f > src_w2 as f32 {
                continue;
            }
            let x0 = sx_f.floor() as i32;
            let x1 = x0 + 1;
            let fx = sx_f - x0 as f32;
            let one_fx = 1.0 - fx;
            let w00 = one_fx * one_fy;
            let w10 = fx * one_fy;
            let w01 = one_fx * fy;
            let w11 = fx * fy;
            let p00 = sample_pm(x0, y0);
            let p10 = sample_pm(x1, y0);
            let p01 = sample_pm(x0, y1);
            let p11 = sample_pm(x1, y1);
            let a = (p00.3 * w00 + p10.3 * w10 + p01.3 * w01 + p11.3 * w11).round().clamp(0.0, 255.0) as u32;
            if a > 0 {
                let r = (p00.0 * w00 + p10.0 * w10 + p01.0 * w01 + p11.0 * w11).round().clamp(0.0, a as f32) as u32;
                let g = (p00.1 * w00 + p10.1 * w10 + p01.1 * w01 + p11.1 * w11).round().clamp(0.0, a as f32) as u32;
                let b = (p00.2 * w00 + p10.2 * w10 + p01.2 * w01 + p11.2 * w11).round().clamp(0.0, a as f32) as u32;
                dst[drow + dx as usize] = (a << 24) | (r << 16) | (g << 8) | b;
            }
        }
    }
}

fn cls_eq_ascii(cls: &[u16], name: &str) -> bool {
    cls.len() == name.len() && cls.iter().zip(name.bytes()).all(|(&u, b)| u == b as u16)
}

#[derive(Clone, Copy)]
struct SavedOsdState {
    hwnd: isize,
    dui_child: isize,
    ex_style: isize,
    was_layered: bool,
    orig_alpha: u8,
    orig_color_key: COLORREF,
    orig_flags: LAYERED_WINDOW_ATTRIBUTES_FLAGS,
    orig_x: i32,
    orig_y: i32,
}

unsafe fn apply_empty_window_region(hwnd: HWND) -> i32 {
    let rgn = CreateRectRgn(0, 0, 0, 0);
    if rgn.0.is_null() {
        return 0;
    }
    let res = SetWindowRgn(hwnd, rgn, true);
    if res == 0 {
        // System only takes ownership on success; avoid leaking the HRGN on failure.
        let _ = DeleteObject(rgn);
    }
    res
}

/// Version-adaptive Microsoft volume OSD hider (Win10 `NativeHWNDHost`/`DirectUIHWND`
/// and Win11 22H2-26H2 `XamlExplorerHostIslandWindow`).
/// Combines instant `EVENT_OBJECT_SHOW` hook + `LWA_ALPHA = 0` + `SW_HIDE` so the native
/// flyout cannot flash for even a single frame on Windows 10/11.
struct WindowsOsdHider {
    saved: Vec<SavedOsdState>,
    hook: Option<HWINEVENTHOOK>,
}

impl WindowsOsdHider {
    const fn new() -> Self {
        Self {
            saved: Vec::new(),
            hook: None,
        }
    }

    unsafe fn set_hook_enabled(&mut self, enabled: bool) {
        if enabled {
            if self.hook.is_none() {
                let h = SetWinEventHook(
                    EVENT_OBJECT_SHOW,
                    EVENT_OBJECT_SHOW,
                    None,
                    Some(osd_win_event_proc),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                );
                if !h.is_invalid() {
                    self.hook = Some(h);
                    log_line("HideOSD", "Installed EVENT_OBJECT_SHOW WinEventHook");
                } else {
                    log_line("HideOSD", "SetWinEventHook returned invalid handle");
                }
            }
        } else if let Some(h) = self.hook.take() {
            let _ = UnhookWinEvent(h);
            log_line("HideOSD", "Removed EVENT_OBJECT_SHOW WinEventHook");
        }
    }

    unsafe fn dpi_scale(hwnd: HWND) -> f32 {
        let dpi = GetDpiForWindow(hwnd);
        if dpi == 0 {
            1.0
        } else {
            (dpi as f32 / 96.0).clamp(1.0, 3.0)
        }
    }

    unsafe fn hide_hwnd(&mut self, hwnd: HWND, cls_label: &str, dui_child: HWND) {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == std::process::id() {
            return;
        }
        let raw = hwnd.0 as isize;
        let already_saved = self.saved.iter().any(|s| s.hwnd == raw);
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let was_layered = (ex_style as u32 & WS_EX_LAYERED.0) != 0;
        let mut orig_alpha = 255u8;
        let mut orig_key = COLORREF(0);
        let mut orig_flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
        if was_layered {
            let _ = GetLayeredWindowAttributes(
                hwnd,
                Some(&mut orig_key),
                Some(&mut orig_alpha),
                Some(&mut orig_flags),
            );
        }
        let mut rc = RECT::default();
        let _ = GetWindowRect(hwnd, &mut rc);
        if !already_saved {
            self.saved.push(SavedOsdState {
                hwnd: raw,
                dui_child: dui_child.0 as isize,
                ex_style,
                was_layered,
                orig_alpha,
                orig_color_key: orig_key,
                orig_flags,
                orig_x: rc.left,
                orig_y: rc.top,
            });
        }
        let was_vis = IsWindowVisible(hwnd).as_bool();
        let want_ex = ex_style | WS_EX_LAYERED.0 as isize | WS_EX_TRANSPARENT.0 as isize;
        if want_ex != ex_style {
            let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, want_ex);
        }
        // Layer 1: force 0% opacity (blocks layered compositing).
        let lwa_ok = SetLayeredWindowAttributes(hwnd, COLORREF(0), 0, LWA_ALPHA).is_ok();
        // Layer 2: clip window & DirectUIHWND child to an empty 0x0 region so even if Explorer
        // calls SW_SHOW and resets alpha between hook ticks, zero pixels can be rendered.
        let rgn_res = apply_empty_window_region(hwnd);
        let mut dui_rgn_res = -1;
        if !dui_child.0.is_null() {
            dui_rgn_res = apply_empty_window_region(dui_child);
            if IsWindowVisible(dui_child).as_bool() {
                let _ = ShowWindow(dui_child, SW_HIDE);
            }
        }
        // Layer 3: park off-screen at (-32000, -32000) (restored on disable).
        let pos_ok = SetWindowPos(
            hwnd,
            HWND::default(),
            -32000,
            -32000,
            0,
            0,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOSIZE,
        )
        .is_ok();
        // Layer 4: hide the host window itself.
        if was_vis {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
        if !already_saved || was_vis {
            log_line(
                "HideOSD",
                &format!(
                    "Suppressed {cls_label} hwnd=0x{:X} pid={pid} rect=({},{}) size={}x{} was_vis={was_vis} layered={was_layered} orig_a={orig_alpha} lwa={lwa_ok} rgn={rgn_res} dui_rgn={dui_rgn_res} offscreen={pos_ok}",
                    raw as usize,
                    rc.left,
                    rc.top,
                    rc.right - rc.left,
                    rc.bottom - rc.top,
                ),
            );
        }
    }

    unsafe fn try_hide_candidate(&mut self, hwnd: HWND) {
        if hwnd.0.is_null() {
            return;
        }
        let mut cls_buf = [0u16; 64];
        let len = GetClassNameW(hwnd, &mut cls_buf) as usize;
        if len == 0 {
            return;
        }
        let cls = &cls_buf[..len];
        if cls_eq_ascii(cls, "NativeHWNDHost") {
            let dui = FindWindowExW(hwnd, HWND::default(), w!("DirectUIHWND"), None)
                .unwrap_or_default();
            if !dui.0.is_null() {
                let mut rc = RECT::default();
                if GetWindowRect(hwnd, &mut rc).is_ok() {
                    let s = Self::dpi_scale(hwnd);
                    let w = rc.right - rc.left;
                    let h = rc.bottom - rc.top;
                    if w > 0 && w <= (540.0 * s) as i32 && h > 0 && h <= (360.0 * s) as i32 {
                        self.hide_hwnd(hwnd, "Win10 NativeHWNDHost", dui);
                    }
                }
            }
        } else if cls_eq_ascii(cls, "XamlExplorerHostIslandWindow") {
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
                    let s = Self::dpi_scale(hwnd);
                    let w = rc.right - rc.left;
                    let h = rc.bottom - rc.top;
                    if w > 0 && w <= (440.0 * s) as i32 && h > 0 && h <= (180.0 * s) as i32 {
                        self.hide_hwnd(hwnd, "Win11 XamlExplorerHostIslandWindow", HWND::default());
                    }
                }
            }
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
            self.try_hide_candidate(hwnd);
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
            self.try_hide_candidate(hwnd);
        }
    }

    unsafe fn restore_all(&mut self) {
        self.set_hook_enabled(false);
        for st in self.saved.drain(..) {
            let hwnd = HWND(st.hwnd as *mut c_void);
            if IsWindow(hwnd).as_bool() {
                let _ = SetWindowRgn(hwnd, HRGN::default(), true);
                let dui = HWND(st.dui_child as *mut c_void);
                if !dui.0.is_null() && IsWindow(dui).as_bool() {
                    let _ = SetWindowRgn(dui, HRGN::default(), true);
                    let _ = ShowWindow(dui, SW_SHOWNOACTIVATE);
                }
                if st.orig_x > -30000 && st.orig_y > -30000 {
                    let _ = SetWindowPos(
                        hwnd,
                        HWND::default(),
                        st.orig_x,
                        st.orig_y,
                        0,
                        0,
                        SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOSIZE,
                    );
                }
                if st.was_layered {
                    let flags = if st.orig_flags.0 == 0 { LWA_ALPHA } else { st.orig_flags };
                    let _ = SetLayeredWindowAttributes(hwnd, st.orig_color_key, st.orig_alpha, flags);
                }
                let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, st.ex_style);
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                log_line("HideOSD", &format!("Restored hwnd=0x{:X}", st.hwnd as usize));
            }
        }
    }
}

unsafe extern "system" fn osd_win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _event_thread: u32,
    _event_time: u32,
) {
    if event != EVENT_OBJECT_SHOW || id_object != OBJID_WINDOW.0 || id_child != 0 || hwnd.0.is_null() {
        return;
    }
    HOST.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            if let Some(ref mut host) = *guard {
                if host.engine.settings.hide_windows_osd {
                    host.osd_hider.try_hide_candidate(hwnd);
                }
            }
        }
    });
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
                    if let Err(e) = PostMessageW(
                        HWND(raw_hwnd as *mut c_void),
                        WM_APP_AUDIO,
                        WPARAM(0),
                        LPARAM(0),
                    ) {
                        self.shared.pending_notify.store(false, Ordering::Release);
                        log_line("Audio", &format!("PostMessageW(WM_APP_AUDIO) failed: {e}"));
                    }
                } else {
                    self.shared.pending_notify.store(false, Ordering::Release);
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
            log_line("Audio", "OnDefaultDeviceChanged (eRender/eMultimedia)");
            if raw_hwnd != 0 {
                unsafe {
                    if let Err(e) = PostMessageW(
                        HWND(raw_hwnd as *mut c_void),
                        WM_APP_DEVICE_CHANGED,
                        WPARAM(0),
                        LPARAM(0),
                    ) {
                        log_line("Audio", &format!("PostMessageW(WM_APP_DEVICE_CHANGED) failed: {e}"));
                    }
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
    tray_nid: NOTIFYICONDATAW,
    tray_added: bool,
    placement_mode: bool,
    placement_dragging: bool,
    placement_grab_offset: (i32, i32),
    placement_ui: super::windows_placement::PlacementUi,
    dib_w: i32,
    dib_h: i32,
    mixer_dib_w: i32,
    mixer_dib_h: i32,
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
        let mut engine = OsdEngine::new(settings);
        engine.skip_flat_text = true;
        let mut mixer_blur_cache = MixerBlurCache::default();
        mixer_blur_cache.set_skip_text(true);
        Self {
            hwnd: HWND::default(),
            win_left: 0,
            win_top: 0,
            engine,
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
            mixer_blur_cache,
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
            tray_nid: NOTIFYICONDATAW::default(),
            tray_added: false,
            placement_mode: false,
            placement_dragging: false,
            placement_grab_offset: (0, 0),
            placement_ui: super::windows_placement::PlacementUi::default(),
            dib_w: CANVAS_W,
            dib_h: CANVAS_H,
            mixer_dib_w: MIXER_W,
            mixer_dib_h: MIXER_MAX_CANVAS_H,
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

    fn osd_scale(&self) -> f32 {
        (self.engine.settings.osd_scale_pct as f32 / 100.0).clamp(0.70, 2.00)
    }

    fn scaled_pill_canvas(&self) -> (i32, i32) {
        let s = self.osd_scale();
        (
            (CANVAS_W as f32 * s).round().max(64.0) as i32,
            (CANVAS_H as f32 * s).round().max(32.0) as i32,
        )
    }

    unsafe fn update_placement_ui(&mut self) {
        if !self.placement_mode {
            self.placement_ui.hide();
            return;
        }
        let s = self.osd_scale();
        let ox = ((CANVAS_W - PILL_W) as f32 * 0.5 * s).round() as i32;
        let oy = ((CANVAS_H - PILL_H) as f32 * 0.5 * s).round() as i32;
        let pw = (PILL_W as f32 * s).round() as i32;
        let ph = (PILL_H as f32 * s).round() as i32;
        self.placement_ui.show_or_update(
            self.hwnd,
            self.win_left + ox,
            self.win_top + oy,
            pw,
            ph,
            self.engine.settings.osd_scale_pct,
        );
    }

    unsafe fn apply_placement_scale(&mut self, pct: u32) {
        let clamped = pct.clamp(70, 200);
        if clamped == self.engine.settings.osd_scale_pct {
            return;
        }
        let (old_w, old_h) = self.scaled_pill_canvas();
        let cx = self.win_left + old_w / 2;
        let cy = self.win_top + old_h / 2;

        self.engine.settings.osd_scale_pct = clamped;
        let (new_w, new_h) = self.scaled_pill_canvas();

        let vs_left = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vs_top = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let vs_w = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(GetSystemMetrics(SM_CXSCREEN));
        let vs_h = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(GetSystemMetrics(SM_CYSCREEN));
        let max_x = (vs_left + vs_w - new_w).max(vs_left);
        let max_y = (vs_top + vs_h - new_h).max(vs_top);
        self.win_left = (cx - new_w / 2).clamp(vs_left, max_x);
        self.win_top = (cy - new_h / 2).clamp(vs_top, max_y);

        if !self.engine.settings.gaming_mode && self.engine.settings.live_blur_mode {
            self.capture_background(true);
        }
        self.engine.frame_dirty = true;
        self.present_frame();
        self.update_placement_ui();
    }

    fn scaled_mixer_canvas(&self) -> (i32, i32) {
        let s = self.osd_scale();
        (
            (MIXER_W as f32 * s).round().max(64.0) as i32,
            (MIXER_MAX_CANVAS_H as f32 * s).round().max(64.0) as i32,
        )
    }

    fn to_logical(&self, x: i32, y: i32) -> (i32, i32) {
        let inv = 1.0 / self.osd_scale();
        ((x as f32 * inv).round() as i32, (y as f32 * inv).round() as i32)
    }

    unsafe fn ensure_pill_dib_size(&mut self) {
        let (want_w, want_h) = self.scaled_pill_canvas();
        if !self.dib_bits.is_null() && self.dib_w == want_w && self.dib_h == want_h {
            return;
        }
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
        let screen_dc = GetDC(HWND::default());
        let mem_dc = CreateCompatibleDC(screen_dc);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: want_w,
                biHeight: -want_h,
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
            self.dib_w = want_w;
            self.dib_h = want_h;
        }
        ReleaseDC(HWND::default(), screen_dc);
    }

    unsafe fn ensure_mixer_dib(&mut self) {
        let (want_w, want_h) = self.scaled_mixer_canvas();
        if !self.mixer_dib_bits.is_null() && self.mixer_dib_w == want_w && self.mixer_dib_h == want_h {
            return;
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
        let screen_dc = GetDC(HWND::default());
        let mem_dc = CreateCompatibleDC(screen_dc);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: want_w,
                biHeight: -want_h,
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
            self.mixer_dib_w = want_w;
            self.mixer_dib_h = want_h;
        }

        if self.mixer_bg_bits.is_null() {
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
        }
        ReleaseDC(HWND::default(), screen_dc);
        if self.mixer_pixels.len() != (MIXER_W * MIXER_MAX_CANVAS_H) as usize {
            self.mixer_pixels = vec![0u32; (MIXER_W * MIXER_MAX_CANVAS_H) as usize];
        }
    }

    unsafe fn capture_mixer_background(&mut self) -> bool {
        if self.engine.settings.gaming_mode || self.mixer_bg_dc.is_invalid() || self.mixer_bg_bits.is_null() {
            return false;
        }
        let target_h = mixer_expanded_height_for_apps(self.mixer_apps.len());
        let cap_h = (MIXER_OY + target_h + 18 + BG_PAD * 2).min(self.mixer_bg_h);
        let s = self.osd_scale();
        let screen_dc = GetDC(HWND::default());
        if (s - 1.0).abs() < 0.005 {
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
        } else {
            let src_pad = (BG_PAD as f32 * s).round() as i32;
            let src_w = (self.mixer_bg_w as f32 * s).round() as i32;
            let src_h = (cap_h as f32 * s).round() as i32;
            let _ = SetStretchBltMode(self.mixer_bg_dc, HALFTONE);
            let _ = StretchBlt(
                self.mixer_bg_dc,
                0,
                0,
                self.mixer_bg_w,
                cap_h,
                screen_dc,
                self.win_left - src_pad,
                self.win_top - src_pad,
                src_w,
                src_h,
                SRCCOPY,
            );
        }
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

        let dst_w = self.mixer_dib_w;
        let dst_h = self.mixer_dib_h;
        let dst = std::slice::from_raw_parts_mut(self.mixer_dib_bits, (dst_w * dst_h) as usize);
        let ss = crate::core::SS;
        blit_2x_region_to_dib(
            self.mixer_blur_cache.pill_pixels(),
            PILL_W * ss,
            pill_h * ss,
            MIXER_OX * ss,
            MIXER_OY * ss,
            MIXER_W,
            MIXER_MAX_CANVAS_H,
            dst,
            dst_w,
            dst_h,
        );
        // Draw crisp native hinted Segoe UI digits directly at destination scale.
        {
            let s = self.osd_scale();
            let light_fg = self.mixer_blur_cache.last_light_bg();
            let (tr, tg, tb, ta) = if light_fg {
                (22.0, 24.0, 30.0, 0.90)
            } else {
                (246.0, 248.0, 255.0, 0.94)
            };
            let font_px = (14.5 * s).round().max(10.0) as i32;
            let text_w = (44.0 * s).round().max(24.0) as i32;
            let text_h = (22.0 * s).round().max(14.0) as i32;
            let right_edge = ((MIXER_OX + PILL_W - 18) as f32 * s).round() as i32;
            let rx = right_edge - text_w;
            let dt_flags = (windows::Win32::Graphics::Gdi::DT_RIGHT
                | windows::Win32::Graphics::Gdi::DT_VCENTER
                | windows::Win32::Graphics::Gdi::DT_SINGLELINE)
                .0;

            let m_label = if self.engine.muted {
                "Mute".to_string()
            } else {
                format!("{}", (self.engine.display_vol.clamp(0.0, 1.0) * 100.0).round() as i32)
            };
            let m_cy = ((MIXER_OY as f32 + PILL_H as f32 * 0.5) * s).round() as i32;
            super::windows_placement::draw_gdi_text_premul(
                dst,
                dst_w,
                dst_h,
                &m_label,
                rx,
                m_cy - text_h / 2,
                text_w,
                text_h,
                font_px,
                600,
                dt_flags,
                tr,
                tg,
                tb,
                ta,
            );

            let visible_count = self
                .mixer_apps
                .len()
                .saturating_sub(self.mixer_scroll)
                .min(MAX_VISIBLE_APPS);
            for slot in 0..visible_count {
                let row_cy_log = MIXER_APPS_TOP as f32 + (slot as f32 + 0.5) * MIXER_ROW_H as f32;
                if row_cy_log + 8.0 > pill_h as f32 {
                    break;
                }
                let app = &self.mixer_apps[self.mixer_scroll + slot];
                let label = if app.muted {
                    "Mute".to_string()
                } else {
                    format!("{}", (app.volume.clamp(0.0, 1.0) * 100.0).round() as i32)
                };
                let cy = ((MIXER_OY as f32 + row_cy_log) * s).round() as i32;
                super::windows_placement::draw_gdi_text_premul(
                    dst,
                    dst_w,
                    dst_h,
                    &label,
                    rx,
                    cy - text_h / 2,
                    text_w,
                    text_h,
                    font_px,
                    600,
                    dt_flags,
                    tr,
                    tg,
                    tb,
                    ta,
                );
            }
        }

        let opacity = self.engine.current_opacity();
        self.engine.last_opacity = opacity as i16;
        let screen_dc = GetDC(HWND::default());
        let top_pos = POINT { x: self.win_left, y: self.win_top };
        let size = SIZE { cx: dst_w, cy: dst_h };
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
            let (_, scaled_mixer_h) = self.scaled_mixer_canvas();
            let max_top = (work.bottom - scaled_mixer_h - 8).max(work.top + 8);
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
        let (sw, sh) = self.scaled_pill_canvas();
        if let (Some(cx), Some(cy)) = (self.engine.settings.osd_pos_x, self.engine.settings.osd_pos_y) {
            let vs_left = GetSystemMetrics(SM_XVIRTUALSCREEN);
            let vs_top = GetSystemMetrics(SM_YVIRTUALSCREEN);
            let vs_w = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(GetSystemMetrics(SM_CXSCREEN));
            let vs_h = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(GetSystemMetrics(SM_CYSCREEN));
            let min_x = vs_left;
            let max_x = (vs_left + vs_w - sw).max(min_x);
            let min_y = vs_top;
            let max_y = (vs_top + vs_h - sh).max(min_y);
            self.win_left = cx.clamp(min_x, max_x);
            self.win_top = cy.clamp(min_y, max_y);
            return;
        }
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
        self.win_left = work.left + (work.right - work.left - sw) / 2;
        self.win_top = work.bottom - sh - 16;
    }

    unsafe fn position_window_at_cursor(&mut self, cursor_x: i32, cursor_y: i32, vol: f32, muted: bool) {
        let s = self.osd_scale();
        let (sw, sh) = self.scaled_pill_canvas();
        let fill_ratio = if muted { 0.0 } else { vol.clamp(0.0, 1.0) };
        let cap_w = 25.0f32;
        let half_cap = cap_w * 0.5;
        let cap_cx = BAR_X as f32 + half_cap + (BAR_W as f32 - cap_w) * fill_ratio;
        let cap_cy = BAR_Y as f32 + BAR_H as f32 * 0.5;
        let pill_ox = (CANVAS_W - PILL_W) as f32 * 0.5;
        let pill_oy = (CANVAS_H - PILL_H) as f32 * 0.5;
        let knob_client_x = ((pill_ox + cap_cx) * s).round() as i32;
        let knob_client_y = ((pill_oy + cap_cy) * s).round() as i32;

        let vs_left = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vs_top = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let vs_w = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(GetSystemMetrics(SM_CXSCREEN));
        let vs_h = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(GetSystemMetrics(SM_CYSCREEN));

        let min_x = vs_left + 4;
        let max_x = (vs_left + vs_w - sw - 4).max(min_x);
        let min_y = vs_top + 4;
        let max_y = (vs_top + vs_h - sh - 4).max(min_y);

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
        let s = self.osd_scale();
        let screen_dc = GetDC(HWND::default());
        if (s - 1.0).abs() < 0.005 {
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
        } else {
            let src_pad = (BG_PAD as f32 * s).round() as i32;
            let src_w = (BG_W as f32 * s).round() as i32;
            let src_h = (BG_H as f32 * s).round() as i32;
            let _ = SetStretchBltMode(self.bg_dc, HALFTONE);
            let _ = StretchBlt(
                self.bg_dc,
                0,
                0,
                BG_W,
                BG_H,
                screen_dc,
                self.win_left - src_pad,
                self.win_top - src_pad,
                src_w,
                src_h,
                SRCCOPY,
            );
        }
        ReleaseDC(HWND::default(), screen_dc);

        let count = (BG_W * BG_H) as usize;
        let slice = std::slice::from_raw_parts(self.bg_bits as *const u32, count);
        self.engine.update_background_if_changed(slice, force_rebuild);
    }

    unsafe fn present_frame(&mut self) {
        if self.hwnd.0.is_null() {
            return;
        }
        self.ensure_pill_dib_size();
        if self.dib_bits.is_null() {
            return;
        }
        if self.engine.frame_dirty || self.placement_mode {
            if self.engine.frame_dirty {
                self.engine.compose_frame_pixels();
            }
            let dst_w = self.dib_w;
            let dst_h = self.dib_h;
            let dst = std::slice::from_raw_parts_mut(self.dib_bits, (dst_w * dst_h) as usize);
            let ss = crate::core::SS;
            if self.engine.last_frame_flat {
                blit_2x_region_to_dib(
                    &self.engine.pill_pixels,
                    PILL_W * ss,
                    PILL_H * ss,
                    ((CANVAS_W - PILL_W) / 2) * ss,
                    ((CANVAS_H - PILL_H) / 2) * ss,
                    CANVAS_W,
                    CANVAS_H,
                    dst,
                    dst_w,
                    dst_h,
                );
            } else {
                blit_2x_region_to_dib(
                    &self.engine.hi_pixels,
                    CANVAS_W * ss,
                    CANVAS_H * ss,
                    0,
                    0,
                    CANVAS_W,
                    CANVAS_H,
                    dst,
                    dst_w,
                    dst_h,
                );
            }
            // Always draw crisp native hinted Segoe UI digits directly at destination pixel size
            // (including during the subtle 3D micro-tilt so text never snaps from blurry to sharp).
            {
                let s = self.osd_scale();
                let light_bg = self.engine.bg_luma > 0.52 && !self.engine.settings.gaming_mode;
                let (tr, tg, tb, ta) = if light_bg {
                    (22.0, 24.0, 30.0, 0.90)
                } else {
                    (246.0, 248.0, 255.0, 0.94)
                };
                let label = if self.engine.muted {
                    "Mute".to_string()
                } else {
                    format!("{}", (self.engine.display_vol * 100.0).round() as i32)
                };
                let font_px = (14.5 * s).round().max(10.0) as i32;
                let text_w = (46.0 * s).round().max(26.0) as i32;
                let text_h = (22.0 * s).round().max(14.0) as i32;
                let off_x = (CANVAS_W - PILL_W) as f32 * 0.5;
                let off_y = (CANVAS_H - PILL_H) as f32 * 0.5;
                // Subtle micro-offset tracking the pill's 3D tilt (stays crisp & aligned).
                let tilt_dx = (self.engine.yaw_deg * 0.20 * 0.25 * s).round() as i32;
                let tilt_dy = (-self.engine.pitch_deg * 0.20 * 0.20 * s).round() as i32;
                let right_edge = ((off_x + (PILL_W - 16) as f32) * s).round() as i32 + tilt_dx;
                let cy = ((off_y + PILL_H as f32 * 0.5) * s).round() as i32 + tilt_dy;
                let dt_flags = (windows::Win32::Graphics::Gdi::DT_RIGHT
                    | windows::Win32::Graphics::Gdi::DT_VCENTER
                    | windows::Win32::Graphics::Gdi::DT_SINGLELINE)
                    .0;
                super::windows_placement::draw_gdi_text_premul(
                    dst,
                    dst_w,
                    dst_h,
                    &label,
                    right_edge - text_w,
                    cy - text_h / 2,
                    text_w,
                    text_h,
                    font_px,
                    600,
                    dt_flags,
                    tr,
                    tg,
                    tb,
                    ta,
                );
            }
            if self.placement_mode {
                let s = self.osd_scale();
                let ox = ((CANVAS_W - PILL_W) as f32 * 0.5) * s;
                let oy = ((CANVAS_H - PILL_H) as f32 * 0.5) * s;
                super::windows_placement::draw_placement_ring_premul(
                    dst,
                    dst_w,
                    dst_h,
                    ox,
                    oy,
                    PILL_W as f32 * s,
                    PILL_H as f32 * s,
                );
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
            cx: self.dib_w,
            cy: self.dib_h,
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
        let (lx, ly) = self.to_logical(pt.x - rc.left, pt.y - rc.top);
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
        let (lx, ly) = self.to_logical(pt.x - rc.left, pt.y - rc.top);
        let px = lx as f32 - MIXER_OX as f32;
        let py = ly as f32 - MIXER_OY as f32;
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
        if self.placement_mode
            || self.mixer_open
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
        let (lx, ly) = self.to_logical(pt.x - rc.left, pt.y - rc.top);
        let px = lx as f32 - (CANVAS_W - PILL_W) as f32 * 0.5;
        let py = ly as f32 - (CANVAS_H - PILL_H) as f32 * 0.5;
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
    unsafe fn sync_tray_icon(&mut self) {
        if self.hwnd.0.is_null() {
            return;
        }
        if self.engine.settings.hide_tray_icon {
            if self.tray_added {
                let _ = Shell_NotifyIconW(NIM_DELETE, &self.tray_nid);
                self.tray_added = false;
                log_line("Tray", "Removed tray icon (hide_tray_icon=true)");
            }
        } else if !self.tray_added {
            let ok = Shell_NotifyIconW(NIM_ADD, &self.tray_nid).as_bool();
            self.tray_added = ok;
            log_line("Tray", &format!("Added tray icon: ok={ok}"));
        }
    }

    unsafe fn attach_audio_or_schedule_retry(&mut self) {
        if let Some(ref mut audio) = self.audio {
            if let Some((vol, muted)) = audio.attach_default_endpoint() {
                self.engine.last_vol = vol;
                self.engine.last_muted = muted;
                let _ = KillTimer(self.hwnd, TIMER_AUDIO_RETRY_ID);
                log_line("Audio", &format!("Attached default endpoint (vol={:.2}, muted={muted})", vol));
                return;
            }
        }
        let _ = SetTimer(self.hwnd, TIMER_AUDIO_RETRY_ID, AUDIO_RETRY_MS, None);
        log_line("Audio", "Default endpoint unavailable, scheduled retry timer");
    }
}

thread_local! {
    static HOST: RefCell<Option<Win32Host>> = const { RefCell::new(None) };
}

pub fn run_osd_app() {
    unsafe {
        let _ = SetProcessDPIAware();
        install_panic_hook();

        let mutex = CreateMutexW(None, true, w!("Local\\RustyVolumeMeterCross_SingleInstance_Mutex"));
        if mutex.is_err() || GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }

        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        TASKBAR_CREATED_MSG.store(RegisterWindowMessageW(w!("TaskbarCreated")), Ordering::Release);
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
        set_debug_logging_enabled(host.engine.settings.debug_logging);
        if !crate::config::config_file_path().exists() {
            save_settings(&host.engine.settings);
        }
        log_line(
            "Startup",
            &format!(
                "v{} hide_win_osd={} hide_tray={} gaming={} auto_gaming={} live_blur={} gesture={} vs={}x{} ({},{})",
                env!("CARGO_PKG_VERSION"),
                host.engine.settings.hide_windows_osd,
                host.engine.settings.hide_tray_icon,
                host.engine.settings.gaming_mode,
                host.engine.settings.auto_gaming_mode,
                host.engine.settings.live_blur_mode,
                host.engine.settings.gesture_enabled,
                GetSystemMetrics(SM_CXVIRTUALSCREEN),
                GetSystemMetrics(SM_CYVIRTUALSCREEN),
                GetSystemMetrics(SM_XVIRTUALSCREEN),
                GetSystemMetrics(SM_YVIRTUALSCREEN),
            ),
        );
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

        let mut initial_audio_ok = false;
        if let Ok(audio) = AudioController::new(hwnd) {
            if let Some(ep) = audio.registered_endpoint.as_ref() {
                let vol = ep.GetMasterVolumeLevelScalar().unwrap_or(0.5);
                let muted = ep.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                let _ = host.engine.on_external_volume(vol, muted);
                initial_audio_ok = true;
                log_line("Audio", &format!("Initial endpoint attached (vol={vol:.2}, muted={muted})"));
            } else {
                log_line("Audio", "AudioController created without default endpoint, will retry");
            }
            host.audio = Some(audio);
        } else {
            log_line("Audio", "AudioController::new failed");
        }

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
        host.tray_nid = nid;
        host.sync_tray_icon();

        let hide_win_osd = host.engine.settings.hide_windows_osd;
        host.osd_hider.set_hook_enabled(hide_win_osd);
        if hide_win_osd {
            host.osd_hider.hide_if_found();
        }

        HOST.with(|cell| {
            *cell.borrow_mut() = Some(host);
        });

        let _ = SetTimer(hwnd, TIMER_GESTURE_ID, GESTURE_POLL_MS, None);
        sync_hide_osd_timer(hwnd, false);
        if !initial_audio_ok {
            let _ = SetTimer(hwnd, TIMER_AUDIO_RETRY_ID, AUDIO_RETRY_MS, None);
        }

        let mut msg = MSG::default();
        loop {
            let ret = GetMessageW(&mut msg, HWND::default(), 0, 0);
            if ret.0 <= 0 {
                if ret.0 < 0 {
                    log_line("Loop", &format!("GetMessageW returned -1 (err={:?})", GetLastError()));
                }
                break;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        log_line("Shutdown", "Exiting main message loop");
        let _ = KillTimer(hwnd, TIMER_AUDIO_RETRY_ID);
        let _ = KillTimer(hwnd, TIMER_HIDE_OSD_ID);
        let _ = KillTimer(hwnd, TIMER_GESTURE_ID);
        HOST.with(|cell| {
            if let Some(mut h) = cell.borrow_mut().take() {
                if h.tray_added {
                    let _ = Shell_NotifyIconW(NIM_DELETE, &h.tray_nid);
                    h.tray_added = false;
                }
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
            let mut borrow_failed = false;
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
                            log_line("OSD", &format!("Show via WM_APP_AUDIO (vol={vol:.2}, muted={muted})"));
                        } else if host.gesture_released {
                            host.engine.hold_remaining_ms = host.engine.hold_remaining_ms.min(720.0);
                        }
                        need_show = s;
                        need_timer = t;
                        if host.engine.settings.gaming_mode {
                            timer_ms = 33;
                        }
                    }
                } else {
                    borrow_failed = true;
                }
            });
            if borrow_failed {
                log_line("Audio", "WM_APP_AUDIO try_borrow_mut failed; re-posting");
                let _ = PostMessageW(hwnd, WM_APP_AUDIO, WPARAM(0), LPARAM(0));
                return LRESULT(0);
            }
            if need_show {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            }
            if need_timer {
                start_anim_timer(hwnd, timer_ms);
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
                        set_debug_logging_enabled(new_settings.debug_logging);
                        log_line(
                            "Settings",
                            &format!(
                                "Applied live: hide_win_osd={} hide_tray={} gaming={} auto_gaming={} live_blur={} debug_log={} pos=({:?},{:?}) scale={}%",
                                new_settings.hide_windows_osd,
                                new_settings.hide_tray_icon,
                                new_settings.gaming_mode,
                                new_settings.auto_gaming_mode,
                                new_settings.live_blur_mode,
                                new_settings.debug_logging,
                                new_settings.osd_pos_x,
                                new_settings.osd_pos_y,
                                new_settings.osd_scale_pct,
                            ),
                        );
                        let scale_changed = new_settings.osd_scale_pct != host.engine.settings.osd_scale_pct;
                        host.engine.apply_settings(new_settings);
                        host.sync_tray_icon();
                        if host
                            .audio
                            .as_ref()
                            .and_then(|a| a.registered_endpoint.as_ref())
                            .is_none()
                        {
                            host.attach_audio_or_schedule_retry();
                        }
                        if new_settings.auto_gaming_mode {
                            let active = is_game_or_fullscreen_active();
                            host.cached_fullscreen_active = active;
                            host.engine.set_auto_gaming_active(active);
                            host.last_auto_game_check_ms = host.engine.elapsed_ms();
                        }
                        apply_start_with_windows(new_settings.start_with_windows);
                        host.osd_hider.set_hook_enabled(new_settings.hide_windows_osd);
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
                            if scale_changed && !host.placement_mode {
                                host.engine.fading_out = false;
                                host.engine.fade_linear = 1.0;
                                host.engine.hold_remaining_ms =
                                    host.engine.hold_remaining_ms.max(1200.0);
                            }
                            if host.mixer_open || host.mixer_expand_t > 0.05 {
                                host.mixer_dirty = true;
                                host.present_mixer_frame();
                            } else {
                                if !host.spawned_by_gesture {
                                    host.position_window();
                                }
                                if !host.engine.settings.gaming_mode {
                                    host.capture_background(true);
                                }
                                host.engine.frame_dirty = true;
                                host.present_frame();
                                if host.placement_mode {
                                    host.update_placement_ui();
                                }
                            }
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
                        host.placement_mode = false;
                        host.placement_dragging = false;
                        host.placement_ui.hide();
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
                start_anim_timer(hwnd, timer_ms);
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
                            let _ = KillTimer(hwnd, TIMER_AUDIO_RETRY_ID);
                            log_line("Audio", &format!("Re-attached default endpoint (vol={vol:.2}, muted={muted})"));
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
                        } else {
                            let _ = SetTimer(hwnd, TIMER_AUDIO_RETRY_ID, AUDIO_RETRY_MS, None);
                            log_line("Audio", "Default device changed but endpoint unavailable; scheduled retry");
                        }
                    }
                }
            });
            if need_show {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            }
            if need_timer {
                start_anim_timer(hwnd, timer_ms);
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

                                // Keep live-blur backdrop updated once settled; pausing BitBlt/blur during the
                                // brief ~240ms expand keeps the opening animation locked & silky smooth.
                                if host.engine.settings.live_blur_mode
                                    && !host.engine.settings.gaming_mode
                                    && !host.engine.fading_out
                                    && host.mixer_expand_t >= 0.999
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
                                if host.mixer_expand_t != target {
                                    // Constant-velocity timeline fed into mixer_ui's cubic ease-out
                                    // (1 - (1 - t)^3): ~240ms of evenly paced, fluid expansion frames.
                                    let step = dt_s / 0.24;
                                    if target > host.mixer_expand_t {
                                        host.mixer_expand_t = (host.mixer_expand_t + step).min(target);
                                    } else {
                                        host.mixer_expand_t = (host.mixer_expand_t - step).max(target);
                                    }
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
                                        if !host.mixer_dirty {
                                            // Fast path during pure fade-out: update layered alpha only.
                                            let opacity = host.engine.current_opacity();
                                            if opacity as i16 != host.engine.last_opacity {
                                                host.engine.last_opacity = opacity as i16;
                                                let screen_dc = GetDC(HWND::default());
                                                let top_pos = POINT { x: host.win_left, y: host.win_top };
                                                let size = SIZE { cx: host.mixer_dib_w, cy: host.mixer_dib_h };
                                                let pt_src = POINT { x: 0, y: 0 };
                                                let blend = BLENDFUNCTION {
                                                    BlendOp: AC_SRC_OVER as u8,
                                                    BlendFlags: 0,
                                                    SourceConstantAlpha: opacity,
                                                    AlphaFormat: AC_SRC_ALPHA as u8,
                                                };
                                                let _ = UpdateLayeredWindow(
                                                    host.hwnd,
                                                    screen_dc,
                                                    Some(&top_pos),
                                                    Some(&size),
                                                    host.mixer_dib_dc,
                                                    Some(&pt_src),
                                                    COLORREF(0),
                                                    Some(&blend),
                                                    ULW_ALPHA,
                                                );
                                                ReleaseDC(HWND::default(), screen_dc);
                                            }
                                        }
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
                    stop_anim_timer(hwnd);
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
                            let osd_active = host.placement_mode
                                || host.engine.visible
                                || host.mixer_open
                                || host.mixer_expand_t > 0.01;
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
                    start_anim_timer(hwnd, timer_ms);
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
            } else if wparam.0 == TIMER_AUDIO_RETRY_ID {
                HOST.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(ref mut host) = *guard {
                            host.attach_audio_or_schedule_retry();
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_SETCURSOR => {
            if (lparam.0 & 0xFFFF) == 1 {
                let mut use_move = false;
                HOST.with(|cell| {
                    if let Ok(guard) = cell.try_borrow() {
                        if let Some(ref host) = *guard {
                            use_move = host.placement_mode;
                        }
                    }
                });
                let cur = if use_move { IDC_SIZEALL } else { IDC_ARROW };
                let _ = SetCursor(LoadCursorW(None, cur).unwrap_or_default());
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_RBUTTONUP => {
            let rx = (lparam.0 & 0xFFFF) as i16 as i32;
            let ry = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut ensure_timer = false;
            let mut timer_ms = 8u32;
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(ref mut host) = *guard {
                        if host.placement_mode {
                            let mut s = host.engine.settings;
                            s.osd_pos_x = Some(host.win_left);
                            s.osd_pos_y = Some(host.win_top);
                            save_settings(&s);
                            host.engine.settings = s;
                            host.placement_mode = false;
                            host.placement_dragging = false;
                            host.placement_ui.hide();
                            host.engine.frame_dirty = true;
                            host.engine.fading_out = true;
                            host.engine.hold_remaining_ms = 0.0;
                            ensure_timer = true;
                            log_line(
                                "Place",
                                &format!(
                                    "Confirmed via right-click: scale={}% pos=({}, {})",
                                    s.osd_scale_pct, host.win_left, host.win_top
                                ),
                            );
                            return;
                        }
                        let (x, y) = host.to_logical(rx, ry);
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
                start_anim_timer(hwnd, timer_ms);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let rx = (lparam.0 & 0xFFFF) as i16 as i32;
            let ry = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut start_capture = false;
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(ref mut host) = *guard {
                        if host.placement_mode {
                            host.placement_dragging = true;
                            let mut pt = POINT::default();
                            let _ = GetCursorPos(&mut pt);
                            host.placement_grab_offset = (pt.x - host.win_left, pt.y - host.win_top);
                            start_capture = true;
                            return;
                        }
                        let (x, y) = host.to_logical(rx, ry);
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
            let rx = (lparam.0 & 0xFFFF) as i16 as i32;
            let ry = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(ref mut host) = *guard {
                        if host.placement_mode && host.placement_dragging {
                            let mut pt = POINT::default();
                            if GetCursorPos(&mut pt).is_ok() {
                                let (sw, sh) = host.scaled_pill_canvas();
                                let vs_left = GetSystemMetrics(SM_XVIRTUALSCREEN);
                                let vs_top = GetSystemMetrics(SM_YVIRTUALSCREEN);
                                let vs_w = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(GetSystemMetrics(SM_CXSCREEN));
                                let vs_h = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(GetSystemMetrics(SM_CYSCREEN));
                                let max_x = (vs_left + vs_w - sw).max(vs_left);
                                let max_y = (vs_top + vs_h - sh).max(vs_top);
                                host.win_left = (pt.x - host.placement_grab_offset.0).clamp(vs_left, max_x);
                                host.win_top = (pt.y - host.placement_grab_offset.1).clamp(vs_top, max_y);
                                if !host.engine.settings.gaming_mode && host.engine.settings.live_blur_mode {
                                    host.capture_background(true);
                                }
                                host.engine.frame_dirty = true;
                                host.present_frame();
                                host.update_placement_ui();
                            }
                            return;
                        }
                        let (x, y) = host.to_logical(rx, ry);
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
            let rx = (lparam.0 & 0xFFFF) as i16 as i32;
            let ry = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut stop_capture = false;
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(ref mut host) = *guard {
                        if host.placement_mode && host.placement_dragging {
                            host.placement_dragging = false;
                            let mut s = host.engine.settings;
                            s.osd_pos_x = Some(host.win_left);
                            s.osd_pos_y = Some(host.win_top);
                            save_settings(&s);
                            host.engine.settings = s;
                            if !host.engine.settings.gaming_mode {
                                host.capture_background(true);
                            }
                            host.engine.frame_dirty = true;
                            host.present_frame();
                            log_line("Place", &format!("Saved OSD position ({}, {})", host.win_left, host.win_top));
                            stop_capture = true;
                            return;
                        }
                        let (x, y) = host.to_logical(rx, ry);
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
                        host.placement_dragging = false;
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
                            let mut pt = POINT::default();
                            let _ = GetCursorPos(&mut pt);
                            let (lx, ly) = host.to_logical(pt.x - host.win_left, pt.y - host.win_top);
                            let visible_apps = host
                                .mixer_apps
                                .len()
                                .saturating_sub(host.mixer_scroll)
                                .min(MAX_VISIBLE_APPS);
                            let hit = hit_test_mixer(lx, ly, host.mixer_last_pill_h, visible_apps);
                            let positive = wheel_delta > 0;
                            let step = if positive { 0.02f32 } else { -0.02f32 };

                            match hit {
                                MixerHit::RowIcon(0) | MixerHit::RowBar(0) => {
                                    let vol = host.engine.apply_wheel_delta(positive);
                                    host.engine.display_vol = vol;
                                    if let Some(ref audio) = host.audio {
                                        audio.request_set_volume(vol);
                                    }
                                    host.mixer_dirty = true;
                                    host.present_mixer_frame();
                                }
                                MixerHit::RowIcon(slot) | MixerHit::RowBar(slot) => {
                                    let idx = host.mixer_scroll + (slot - 1);
                                    if let Some(app) = host.mixer_apps.get_mut(idx) {
                                        let vol = (app.volume + step).clamp(0.0, 1.0);
                                        app.volume = vol;
                                        if vol > 0.005 {
                                            app.muted = false;
                                        }
                                        let pid = app.pid;
                                        host.mixer.set_app_volume(pid, vol);
                                        host.engine.orbit_velocity = (host.engine.orbit_velocity
                                            + if positive { 0.65 } else { -0.65 })
                                        .clamp(-2.75, 2.75);
                                        host.mixer_dirty = true;
                                        host.present_mixer_frame();
                                    }
                                }
                                MixerHit::Body | MixerHit::Outside => {
                                    let max_scroll = host.mixer_apps.len().saturating_sub(MAX_VISIBLE_APPS);
                                    if max_scroll > 0 {
                                        if positive {
                                            host.mixer_scroll = host.mixer_scroll.saturating_sub(1);
                                        } else {
                                            host.mixer_scroll = (host.mixer_scroll + 1).min(max_scroll);
                                        }
                                        host.mixer_dirty = true;
                                        host.present_mixer_frame();
                                    }
                                }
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
        WM_APP_PLACE_QUERY => {
            let mut active = 0isize;
            HOST.with(|cell| {
                if let Ok(guard) = cell.try_borrow() {
                    if let Some(ref host) = *guard {
                        if host.placement_mode {
                            active = 1;
                        }
                    }
                }
            });
            LRESULT(active)
        }
        WM_APP_PLACE_OSD => {
            let mut need_show = false;
            let mut need_hide = false;
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(ref mut host) = *guard {
                        host.placement_mode = !host.placement_mode;
                        host.placement_dragging = false;
                        if host.placement_mode {
                            host.mixer_open = false;
                            host.mixer_expand_t = 0.0;
                            host.spawned_by_gesture = false;
                            host.gesture_released = false;
                            host.engine.visible = true;
                            host.engine.fading_out = false;
                            host.engine.fade_linear = 1.0;
                            host.engine.hold_remaining_ms = 60_000.0;
                            host.engine.pitch_deg = 0.0;
                            host.engine.yaw_deg = 0.0;
                            host.engine.target_pitch_deg = 0.0;
                            host.engine.target_yaw_deg = 0.0;
                            host.position_window();
                            if !host.engine.settings.gaming_mode {
                                host.capture_background(true);
                            }
                            host.engine.frame_dirty = true;
                            host.present_frame();
                            host.update_placement_ui();
                            need_show = true;
                            log_line("Place", "Entered drag-to-place mode");
                        } else {
                            let mut s = host.engine.settings;
                            s.osd_pos_x = Some(host.win_left);
                            s.osd_pos_y = Some(host.win_top);
                            save_settings(&s);
                            host.engine.settings = s;
                            host.placement_ui.hide();
                            host.engine.frame_dirty = true;
                            host.present_frame();
                            host.engine.hold_remaining_ms = 500.0;
                            host.engine.fading_out = true;
                            need_hide = true;
                            log_line(
                                "Place",
                                &format!(
                                    "Exited drag-to-place mode: scale={}% pos=({}, {})",
                                    s.osd_scale_pct, host.win_left, host.win_top
                                ),
                            );
                        }
                    }
                }
            });
            if need_show {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                stop_anim_timer(hwnd);
            }
            if need_hide {
                start_anim_timer(hwnd, 8);
            }
            LRESULT(0)
        }
        WM_APP_QUIT => {
            log_line("Shutdown", "Received WM_APP_QUIT from Settings");
            PostQuitMessage(0);
            LRESULT(0)
        }
        WM_POWERBROADCAST => {
            if wparam.0 == PBT_APMRESUMEAUTOMATIC || wparam.0 == PBT_APMRESUMESUSPEND {
                log_line("System", &format!("WM_POWERBROADCAST resume wparam=0x{:X}", wparam.0));
                HOST.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(ref mut host) = *guard {
                            host.attach_audio_or_schedule_retry();
                            host.sync_tray_icon();
                            if host.engine.settings.hide_windows_osd {
                                host.osd_hider.set_hook_enabled(true);
                                host.osd_hider.hide_if_found();
                            }
                        }
                    }
                });
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_DISPLAYCHANGE => {
            log_line("System", "WM_DISPLAYCHANGE");
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(ref mut host) = *guard {
                        host.position_window();
                        host.sync_tray_icon();
                    }
                }
            });
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_DESTROY => {
            stop_anim_timer(hwnd);
            HOST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(ref mut host) = *guard {
                        host.placement_ui.destroy();
                    }
                }
            });
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => {
            let tb_msg = TASKBAR_CREATED_MSG.load(Ordering::Acquire);
            if tb_msg != 0 && msg == tb_msg {
                log_line("Tray", "TaskbarCreated received; restoring tray icon");
                HOST.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(ref mut host) = *guard {
                            host.tray_added = false;
                            host.sync_tray_icon();
                            if host.engine.settings.hide_windows_osd {
                                host.osd_hider.hide_if_found();
                            }
                        }
                    }
                });
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
    }
}
