use std::collections::HashMap;
use std::ffi::c_void;

use windows::core::{Interface, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, S_OK};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
};
use windows::Win32::Media::Audio::{
    eMultimedia, eRender, AudioSessionStateActive, AudioSessionStateExpired, IAudioSessionControl2,
    IAudioSessionManager2, IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};

use crate::core::mixer_ui::AppAudioItem;

pub struct WindowsMixer {
    icon_cache: HashMap<u32, Option<(Vec<u32>, u32)>>,
}

impl Default for WindowsMixer {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowsMixer {
    pub fn new() -> Self {
        Self {
            icon_cache: HashMap::new(),
        }
    }

    pub unsafe fn refresh_sessions(&mut self) -> Vec<AppAudioItem> {
        let mut active_map: HashMap<u32, (f32, bool, bool)> = HashMap::new(); // pid -> (vol, muted, is_active)
        let my_pid = std::process::id();

        let Ok(enumerator): Result<IMMDeviceEnumerator, _> =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
        else {
            return Vec::new();
        };
        let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) else {
            return Vec::new();
        };
        let Ok(mgr): Result<IAudioSessionManager2, _> = device.Activate(CLSCTX_ALL, None) else {
            return Vec::new();
        };
        let Ok(session_enum) = mgr.GetSessionEnumerator() else {
            return Vec::new();
        };
        let Ok(count) = session_enum.GetCount() else {
            return Vec::new();
        };

        for i in 0..count {
            let Ok(ctrl) = session_enum.GetSession(i) else {
                continue;
            };
            let Ok(state) = ctrl.GetState() else {
                continue;
            };
            if state == AudioSessionStateExpired {
                continue;
            }
            let Ok(ctrl2): Result<IAudioSessionControl2, _> = ctrl.cast() else {
                continue;
            };
            let is_sys = ctrl2.IsSystemSoundsSession() == S_OK;
            let pid = if is_sys {
                0
            } else {
                ctrl2.GetProcessId().unwrap_or(0)
            };
            if !is_sys && (pid == 0 || pid == my_pid) {
                continue;
            }
            let Ok(simple): Result<ISimpleAudioVolume, _> = ctrl.cast() else {
                continue;
            };
            let vol = simple.GetMasterVolume().unwrap_or(1.0).clamp(0.0, 1.0);
            let muted = simple.GetMute().map(|b| b.as_bool()).unwrap_or(false);
            let is_active = state == AudioSessionStateActive;

            match active_map.get(&pid) {
                Some(&(_, _, prev_active)) if prev_active && !is_active => {}
                _ => {
                    active_map.insert(pid, (vol, muted, is_active));
                }
            }
        }

        // Collect items: currently active sessions first, then inactive, system sounds last.
        let mut entries: Vec<(u32, f32, bool, bool)> = active_map
            .into_iter()
            .map(|(pid, (vol, muted, active))| (pid, vol, muted, active))
            .collect();
        entries.sort_by(|a, b| {
            let a_sys = a.0 == 0;
            let b_sys = b.0 == 0;
            b.3.cmp(&a.3).then(a_sys.cmp(&b_sys)).then(a.0.cmp(&b.0))
        });

        let mut out = Vec::with_capacity(entries.len());
        for (pid, volume, muted, _) in entries {
            let cached = if pid == 0 {
                None
            } else {
                self.icon_cache
                    .entry(pid)
                    .or_insert_with(|| extract_process_icon_argb(pid))
                    .clone()
            };
            let (icon_argb, icon_size) = match cached {
                Some((px, sz)) => (Some(px), sz),
                None => (None, 0),
            };
            out.push(AppAudioItem {
                pid,
                volume,
                muted,
                icon_argb,
                icon_size,
            });
        }
        out
    }

    pub unsafe fn set_app_volume(&self, target_pid: u32, vol: f32) {
        let clamped = vol.clamp(0.0, 1.0);
        self.for_each_matching_session(target_pid, |simple| {
            let _ = simple.SetMasterVolume(clamped, std::ptr::null());
            if clamped > 0.005 {
                let _ = simple.SetMute(false, std::ptr::null());
            }
        });
    }

    pub unsafe fn toggle_app_mute(&self, target_pid: u32) -> Option<bool> {
        let mut new_state = None;
        self.for_each_matching_session(target_pid, |simple| {
            let state = match new_state {
                Some(s) => s,
                None => {
                    let cur = simple.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                    let next = !cur;
                    new_state = Some(next);
                    next
                }
            };
            let _ = simple.SetMute(state, std::ptr::null());
        });
        new_state
    }

    unsafe fn for_each_matching_session(&self, target_pid: u32, mut f: impl FnMut(&ISimpleAudioVolume)) {
        let Ok(enumerator): Result<IMMDeviceEnumerator, _> =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
        else {
            return;
        };
        let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) else {
            return;
        };
        let Ok(mgr): Result<IAudioSessionManager2, _> = device.Activate(CLSCTX_ALL, None) else {
            return;
        };
        let Ok(session_enum) = mgr.GetSessionEnumerator() else {
            return;
        };
        let Ok(count) = session_enum.GetCount() else {
            return;
        };
        for i in 0..count {
            let Ok(ctrl) = session_enum.GetSession(i) else {
                continue;
            };
            let Ok(ctrl2): Result<IAudioSessionControl2, _> = ctrl.cast() else {
                continue;
            };
            let is_sys = ctrl2.IsSystemSoundsSession() == S_OK;
            let pid = if is_sys {
                0
            } else {
                ctrl2.GetProcessId().unwrap_or(0)
            };
            if pid == target_pid {
                if let Ok(simple) = ctrl.cast::<ISimpleAudioVolume>() {
                    f(&simple);
                }
            }
        }
    }
}

unsafe fn extract_process_icon_argb(pid: u32) -> Option<(Vec<u32>, u32)> {
    let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
    let mut path_buf = vec![0u16; 512];
    let mut len = path_buf.len() as u32;
    let ok = QueryFullProcessImageNameW(
        handle,
        PROCESS_NAME_WIN32,
        windows::core::PWSTR(path_buf.as_mut_ptr()),
        &mut len,
    );
    let _ = CloseHandle(handle);
    if ok.is_err() || len == 0 {
        return None;
    }
    path_buf.truncate(len as usize);
    path_buf.push(0);

    let mut shfi = SHFILEINFOW::default();
    let res = SHGetFileInfoW(
        PCWSTR(path_buf.as_ptr()),
        windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL,
        Some(&mut shfi),
        std::mem::size_of::<SHFILEINFOW>() as u32,
        SHGFI_ICON | SHGFI_LARGEICON,
    );
    if res == 0 || shfi.hIcon.0.is_null() {
        return None;
    }
    let px = hicon_to_argb(shfi.hIcon);
    let _ = DestroyIcon(shfi.hIcon);
    px
}

unsafe fn hicon_to_argb(hicon: HICON) -> Option<(Vec<u32>, u32)> {
    let mut ii = ICONINFO::default();
    if GetIconInfo(hicon, &mut ii).is_err() {
        return None;
    }
    let mut bmp = BITMAP::default();
    let got = GetObjectW(
        ii.hbmColor,
        std::mem::size_of::<BITMAP>() as i32,
        Some(&mut bmp as *mut BITMAP as *mut c_void),
    );
    if got == 0 || bmp.bmWidth <= 0 || bmp.bmHeight <= 0 {
        if !ii.hbmColor.is_invalid() {
            let _ = DeleteObject(ii.hbmColor);
        }
        if !ii.hbmMask.is_invalid() {
            let _ = DeleteObject(ii.hbmMask);
        }
        return None;
    }
    let w = bmp.bmWidth;
    let h = bmp.bmHeight;
    let screen_dc = GetDC(None);
    let mem_dc = CreateCompatibleDC(screen_dc);
    let mut bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let count = (w * h) as usize;
    let mut color_bits = vec![0u32; count];
    let rows = GetDIBits(
        mem_dc,
        ii.hbmColor,
        0,
        h as u32,
        Some(color_bits.as_mut_ptr() as *mut c_void),
        &mut bmi,
        DIB_RGB_COLORS,
    );

    let any_alpha = color_bits.iter().any(|&px| ((px >> 24) & 0xFF) != 0);
    if !any_alpha && !ii.hbmMask.is_invalid() {
        let mut mask_bits = vec![0u32; count];
        let _ = GetDIBits(
            mem_dc,
            ii.hbmMask,
            0,
            h as u32,
            Some(mask_bits.as_mut_ptr() as *mut c_void),
            &mut bmi,
            DIB_RGB_COLORS,
        );
        for (c, &m) in color_bits.iter_mut().zip(mask_bits.iter()) {
            let masked_out = (m & 0x00FF_FFFF) != 0;
            *c = if masked_out { 0 } else { (*c & 0x00FF_FFFF) | 0xFF00_0000 };
        }
    }

    let _ = DeleteDC(mem_dc);
    let _ = ReleaseDC(None, screen_dc);
    if !ii.hbmColor.is_invalid() {
        let _ = DeleteObject(ii.hbmColor);
    }
    if !ii.hbmMask.is_invalid() {
        let _ = DeleteObject(ii.hbmMask);
    }

    if rows == 0 || w != h {
        return None;
    }
    Some((color_bits, w as u32))
}
