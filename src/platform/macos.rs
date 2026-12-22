use std::ffi::{c_char, c_void, CString};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use crate::config::{
    config_modified_stamp, install_panic_hook, load_settings, log_line, set_debug_logging_enabled,
    test_trigger_stamp, AppSettings,
};
use crate::core::gesture::CircleGestureDetector;
use crate::core::{
    blit_2x_region_premul_alpha, OsdEngine, BAR_W, BAR_X, BG_H, BG_PAD, BG_W, CANVAS_H, CANVAS_W,
    PILL_H, PILL_W, SS,
};

// Apple CoreAudio / CoreGraphics / AppKit C-FFI bindings (zero external crate deps)
type AudioObjectID = u32;
type OSStatus = i32;
type CFTypeRef = *const c_void;
type CFDataRef = *const c_void;
type CGImageRef = *const c_void;
type CGContextRef = *const c_void;
type CGColorSpaceRef = *const c_void;
type CGDataProviderRef = *const c_void;

const K_AUDIO_OBJECT_SYSTEM_OBJECT: AudioObjectID = 1;
const K_AUDIO_HARDWARE_PROPERTY_DEFAULT_OUTPUT_DEVICE: u32 = u32::from_be_bytes(*b"dOut");
const K_AUDIO_OBJECT_PROPERTY_SCOPE_GLOBAL: u32 = u32::from_be_bytes(*b"glob");
const K_AUDIO_OBJECT_PROPERTY_SCOPE_OUTPUT: u32 = u32::from_be_bytes(*b"outp");
const K_AUDIO_OBJECT_PROPERTY_ELEMENT_MAIN: u32 = 0;
const K_AUDIO_DEVICE_PROPERTY_MUTE: u32 = u32::from_be_bytes(*b"mute");
const K_AUDIO_HARDWARE_SERVICE_VIRTUAL_MAIN_VOLUME: u32 = u32::from_be_bytes(*b"vmvc");

const K_CG_WINDOW_LIST_OPTION_ON_SCREEN_BELOW_WINDOW: u32 = 1 << 2;
const K_CG_IMAGE_ALPHA_PREMULTIPLIED_FIRST: u32 = 2;
const K_CG_BITMAP_BYTE_ORDER_32_LITTLE: u32 = 2 << 12;

#[repr(C)]
#[derive(Clone, Copy)]
struct AudioObjectPropertyAddress {
    selector: u32,
    scope: u32,
    element: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CGPoint {
    x: f64,
    y: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CGSize {
    width: f64,
    height: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CGRect {
    origin: CGPoint,
    size: CGSize,
}

#[link(name = "CoreAudio", kind = "framework")]
extern "C" {
    fn AudioObjectGetPropertyData(
        object_id: AudioObjectID,
        address: *const AudioObjectPropertyAddress,
        qualifier_size: u32,
        qualifier_data: *const c_void,
        data_size: *mut u32,
        out_data: *mut c_void,
    ) -> OSStatus;

    fn AudioObjectSetPropertyData(
        object_id: AudioObjectID,
        address: *const AudioObjectPropertyAddress,
        qualifier_size: u32,
        qualifier_data: *const c_void,
        data_size: u32,
        in_data: *const c_void,
    ) -> OSStatus;

    fn AudioObjectAddPropertyListener(
        object_id: AudioObjectID,
        address: *const AudioObjectPropertyAddress,
        listener: extern "C" fn(AudioObjectID, u32, *const AudioObjectPropertyAddress, *mut c_void) -> OSStatus,
        client_data: *mut c_void,
    ) -> OSStatus;
}

#[link(name = "AudioToolbox", kind = "framework")]
extern "C" {
    fn AudioHardwareServiceGetPropertyData(
        object_id: AudioObjectID,
        address: *const AudioObjectPropertyAddress,
        qualifier_size: u32,
        qualifier_data: *const c_void,
        data_size: *mut u32,
        out_data: *mut c_void,
    ) -> OSStatus;

    fn AudioHardwareServiceSetPropertyData(
        object_id: AudioObjectID,
        address: *const AudioObjectPropertyAddress,
        qualifier_size: u32,
        qualifier_data: *const c_void,
        data_size: u32,
        in_data: *const c_void,
    ) -> OSStatus;
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGMainDisplayID() -> u32;
    fn CGDisplayBounds(display: u32) -> CGRect;
    fn CGWindowListCreateImage(
        screen_bounds: CGRect,
        list_option: u32,
        window_id: u32,
        image_option: u32,
    ) -> CGImageRef;
    fn CGImageGetWidth(image: CGImageRef) -> usize;
    fn CGImageGetHeight(image: CGImageRef) -> usize;
    fn CGImageGetBytesPerRow(image: CGImageRef) -> usize;
    fn CGImageGetDataProvider(image: CGImageRef) -> CGDataProviderRef;
    fn CGDataProviderCopyData(provider: CGDataProviderRef) -> CFDataRef;
    fn CGImageRelease(image: CGImageRef);
    fn CGColorSpaceCreateDeviceRGB() -> CGColorSpaceRef;
    fn CGColorSpaceRelease(space: CGColorSpaceRef);
    fn CGBitmapContextCreate(
        data: *mut c_void,
        width: usize,
        height: usize,
        bits_per_component: usize,
        bytes_per_row: usize,
        space: CGColorSpaceRef,
        bitmap_info: u32,
    ) -> CGContextRef;
    fn CGBitmapContextCreateImage(ctx: CGContextRef) -> CGImageRef;
    fn CGContextRelease(ctx: CGContextRef);
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFDataGetBytePtr(the_data: CFDataRef) -> *const u8;
    fn CFDataGetLength(the_data: CFDataRef) -> isize;
    fn CFRelease(cf: CFTypeRef);
}

#[link(name = "objc")]
extern "C" {
    fn objc_getClass(name: *const c_char) -> *mut c_void;
    fn sel_registerName(name: *const c_char) -> *mut c_void;
    fn objc_msgSend();
}

#[inline]
unsafe fn cls(name: &str) -> *mut c_void {
    let c = CString::new(name).unwrap();
    objc_getClass(c.as_ptr())
}

#[inline]
unsafe fn sel(name: &str) -> *mut c_void {
    let c = CString::new(name).unwrap();
    sel_registerName(c.as_ptr())
}

unsafe fn ns_string(s: &str) -> *mut c_void {
    let c = CString::new(s).unwrap();
    let f: unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_char) -> *mut c_void =
        std::mem::transmute(objc_msgSend as *const c_void);
    f(cls("NSString"), sel("stringWithUTF8String:"), c.as_ptr())
}

struct SharedMacAudio {
    device_id: AtomicU32,
    latest_vol: AtomicU32,
    latest_muted: AtomicBool,
    dirty: AtomicBool,
    cmd_lock: Mutex<AudioCmd>,
    cmd_cv: Condvar,
}

struct AudioCmd {
    set_vol: Option<f32>,
    toggle_mute: bool,
    stop: bool,
}

extern "C" fn coreaudio_listener(
    _obj: AudioObjectID,
    _num_addrs: u32,
    _addrs: *const AudioObjectPropertyAddress,
    client_data: *mut c_void,
) -> OSStatus {
    if !client_data.is_null() {
        let shared = unsafe { &*(client_data as *const SharedMacAudio) };
        refresh_coreaudio_snapshot(shared);
        shared.dirty.store(true, Ordering::Release);
    }
    0
}

fn default_output_device() -> Option<AudioObjectID> {
    let mut dev: AudioObjectID = 0;
    let mut size = std::mem::size_of::<AudioObjectID>() as u32;
    let addr = AudioObjectPropertyAddress {
        selector: K_AUDIO_HARDWARE_PROPERTY_DEFAULT_OUTPUT_DEVICE,
        scope: K_AUDIO_OBJECT_PROPERTY_SCOPE_GLOBAL,
        element: K_AUDIO_OBJECT_PROPERTY_ELEMENT_MAIN,
    };
    let status = unsafe {
        AudioObjectGetPropertyData(
            K_AUDIO_OBJECT_SYSTEM_OBJECT,
            &addr,
            0,
            std::ptr::null(),
            &mut size,
            &mut dev as *mut u32 as *mut c_void,
        )
    };
    if status == 0 && dev != 0 {
        Some(dev)
    } else {
        None
    }
}

fn read_device_vol_mute(dev: AudioObjectID) -> (f32, bool) {
    let mut vol: f32 = 0.5;
    let mut vol_size = std::mem::size_of::<f32>() as u32;
    let vol_addr = AudioObjectPropertyAddress {
        selector: K_AUDIO_HARDWARE_SERVICE_VIRTUAL_MAIN_VOLUME,
        scope: K_AUDIO_OBJECT_PROPERTY_SCOPE_OUTPUT,
        element: K_AUDIO_OBJECT_PROPERTY_ELEMENT_MAIN,
    };
    unsafe {
        let _ = AudioHardwareServiceGetPropertyData(
            dev,
            &vol_addr,
            0,
            std::ptr::null(),
            &mut vol_size,
            &mut vol as *mut f32 as *mut c_void,
        );
    }

    let mut mute: u32 = 0;
    let mut mute_size = std::mem::size_of::<u32>() as u32;
    let mute_addr = AudioObjectPropertyAddress {
        selector: K_AUDIO_DEVICE_PROPERTY_MUTE,
        scope: K_AUDIO_OBJECT_PROPERTY_SCOPE_OUTPUT,
        element: K_AUDIO_OBJECT_PROPERTY_ELEMENT_MAIN,
    };
    unsafe {
        let _ = AudioObjectGetPropertyData(
            dev,
            &mute_addr,
            0,
            std::ptr::null(),
            &mut mute_size,
            &mut mute as *mut u32 as *mut c_void,
        );
    }
    (vol.clamp(0.0, 1.0), mute != 0)
}

fn refresh_coreaudio_snapshot(shared: &SharedMacAudio) {
    if let Some(dev) = default_output_device() {
        shared.device_id.store(dev, Ordering::Release);
        let (vol, muted) = read_device_vol_mute(dev);
        shared.latest_vol.store(vol.to_bits(), Ordering::Release);
        shared.latest_muted.store(muted, Ordering::Release);
    }
}

struct MacAudioController {
    shared: Arc<SharedMacAudio>,
}

impl MacAudioController {
    fn new() -> Self {
        let shared = Arc::new(SharedMacAudio {
            device_id: AtomicU32::new(0),
            latest_vol: AtomicU32::new(0.5f32.to_bits()),
            latest_muted: AtomicBool::new(false),
            dirty: AtomicBool::new(false),
            cmd_lock: Mutex::new(AudioCmd {
                set_vol: None,
                toggle_mute: false,
                stop: false,
            }),
            cmd_cv: Condvar::new(),
        });

        refresh_coreaudio_snapshot(&shared);
        let shared_ptr = Arc::as_ptr(&shared) as *mut c_void;
        let def_addr = AudioObjectPropertyAddress {
            selector: K_AUDIO_HARDWARE_PROPERTY_DEFAULT_OUTPUT_DEVICE,
            scope: K_AUDIO_OBJECT_PROPERTY_SCOPE_GLOBAL,
            element: K_AUDIO_OBJECT_PROPERTY_ELEMENT_MAIN,
        };
        unsafe {
            let _ = AudioObjectAddPropertyListener(
                K_AUDIO_OBJECT_SYSTEM_OBJECT,
                &def_addr,
                coreaudio_listener,
                shared_ptr,
            );
            if let Some(dev) = default_output_device() {
                let vol_addr = AudioObjectPropertyAddress {
                    selector: K_AUDIO_HARDWARE_SERVICE_VIRTUAL_MAIN_VOLUME,
                    scope: K_AUDIO_OBJECT_PROPERTY_SCOPE_OUTPUT,
                    element: K_AUDIO_OBJECT_PROPERTY_ELEMENT_MAIN,
                };
                let mute_addr = AudioObjectPropertyAddress {
                    selector: K_AUDIO_DEVICE_PROPERTY_MUTE,
                    scope: K_AUDIO_OBJECT_PROPERTY_SCOPE_OUTPUT,
                    element: K_AUDIO_OBJECT_PROPERTY_ELEMENT_MAIN,
                };
                let _ = AudioObjectAddPropertyListener(dev, &vol_addr, coreaudio_listener, shared_ptr);
                let _ = AudioObjectAddPropertyListener(dev, &mute_addr, coreaudio_listener, shared_ptr);
            }
        }

        let worker = Arc::clone(&shared);
        std::thread::spawn(move || loop {
            let (vol_req, mute_req) = {
                let mut g = worker.cmd_lock.lock().unwrap();
                while !g.stop && g.set_vol.is_none() && !g.toggle_mute {
                    g = worker.cmd_cv.wait(g).unwrap();
                }
                if g.stop {
                    break;
                }
                let v = g.set_vol.take();
                let m = g.toggle_mute;
                g.toggle_mute = false;
                (v, m)
            };

            let dev = worker.device_id.load(Ordering::Acquire);
            if dev == 0 {
                continue;
            }
            if let Some(v) = vol_req {
                let mut mute: u32 = 0;
                let mute_addr = AudioObjectPropertyAddress {
                    selector: K_AUDIO_DEVICE_PROPERTY_MUTE,
                    scope: K_AUDIO_OBJECT_PROPERTY_SCOPE_OUTPUT,
                    element: K_AUDIO_OBJECT_PROPERTY_ELEMENT_MAIN,
                };
                let vol_addr = AudioObjectPropertyAddress {
                    selector: K_AUDIO_HARDWARE_SERVICE_VIRTUAL_MAIN_VOLUME,
                    scope: K_AUDIO_OBJECT_PROPERTY_SCOPE_OUTPUT,
                    element: K_AUDIO_OBJECT_PROPERTY_ELEMENT_MAIN,
                };
                unsafe {
                    let _ = AudioObjectSetPropertyData(
                        dev,
                        &mute_addr,
                        0,
                        std::ptr::null(),
                        std::mem::size_of::<u32>() as u32,
                        &mut mute as *mut u32 as *const c_void,
                    );
                    let mut val = v.clamp(0.0, 1.0);
                    let _ = AudioHardwareServiceSetPropertyData(
                        dev,
                        &vol_addr,
                        0,
                        std::ptr::null(),
                        std::mem::size_of::<f32>() as u32,
                        &mut val as *mut f32 as *const c_void,
                    );
                }
            }
            if mute_req {
                let (_, muted) = read_device_vol_mute(dev);
                let mut new_mute: u32 = if muted { 0 } else { 1 };
                let mute_addr = AudioObjectPropertyAddress {
                    selector: K_AUDIO_DEVICE_PROPERTY_MUTE,
                    scope: K_AUDIO_OBJECT_PROPERTY_SCOPE_OUTPUT,
                    element: K_AUDIO_OBJECT_PROPERTY_ELEMENT_MAIN,
                };
                unsafe {
                    let _ = AudioObjectSetPropertyData(
                        dev,
                        &mute_addr,
                        0,
                        std::ptr::null(),
                        std::mem::size_of::<u32>() as u32,
                        &mut new_mute as *mut u32 as *const c_void,
                    );
                }
                refresh_coreaudio_snapshot(&worker);
                worker.dirty.store(true, Ordering::Release);
            }
        });

        Self { shared }
    }

    fn request_set_volume(&self, vol: f32) {
        let mut g = self.shared.cmd_lock.lock().unwrap();
        g.set_vol = Some(vol.clamp(0.0, 1.0));
        self.shared.cmd_cv.notify_one();
    }

    fn request_toggle_mute(&self) {
        let mut g = self.shared.cmd_lock.lock().unwrap();
        g.toggle_mute = true;
        self.shared.cmd_cv.notify_one();
    }
}

impl super::AudioBackend for MacAudioController {
    fn name(&self) -> &'static str {
        "macOS CoreAudio"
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

impl Drop for MacAudioController {
    fn drop(&mut self) {
        let mut g = self.shared.cmd_lock.lock().unwrap();
        g.stop = true;
        self.shared.cmd_cv.notify_one();
    }
}

struct MacWindowHost {
    ns_window: *mut c_void,
    ns_layer: *mut c_void,
    window_id: u32,
    screen_w: f64,
    screen_h: f64,
    win_left: f64,
    win_top_cg: f64,
    cur_w: i32,
    cur_h: i32,
    scale_pct: u32,
    status_bar: *mut c_void,
    status_item: *mut c_void,
    app_icon: *mut c_void,
    tray_added: bool,
    premult_pixels: Vec<u32>,
    bg_capture_buf: Vec<u32>,
}

fn scaled_canvas_size(scale_pct: u32) -> (i32, i32) {
    let s = (scale_pct.clamp(70, 200) as f32) / 100.0;
    (
        (CANVAS_W as f32 * s).round().max(64.0) as i32,
        (CANVAS_H as f32 * s).round().max(32.0) as i32,
    )
}

impl MacWindowHost {
    unsafe fn new(settings: &AppSettings) -> Self {
        let send_void_0: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void =
            std::mem::transmute(objc_msgSend as *const c_void);
        let send_set_bool: unsafe extern "C" fn(*mut c_void, *mut c_void, i8) =
            std::mem::transmute(objc_msgSend as *const c_void);
        let send_set_isize: unsafe extern "C" fn(*mut c_void, *mut c_void, isize) =
            std::mem::transmute(objc_msgSend as *const c_void);
        let send_set_ptr: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void) =
            std::mem::transmute(objc_msgSend as *const c_void);

        let app = send_void_0(cls("NSApplication"), sel("sharedApplication"));
        // NSApplicationActivationPolicyAccessory = 1 (no Dock icon, background daemon)
        send_set_isize(app, sel("setActivationPolicy:"), 1);

        let bounds = CGDisplayBounds(CGMainDisplayID());
        let screen_w = bounds.size.width;
        let screen_h = bounds.size.height;
        let scale_pct = settings.osd_scale_pct.clamp(70, 200);
        let (cur_w, cur_h) = scaled_canvas_size(scale_pct);
        let win_left = settings
            .osd_pos_x
            .map(|x| (x as f64).clamp(0.0, (screen_w - cur_w as f64).max(0.0)))
            .unwrap_or((screen_w - cur_w as f64) * 0.5);
        let win_top_cg = settings
            .osd_pos_y
            .map(|y| (y as f64).clamp(0.0, (screen_h - cur_h as f64).max(0.0)))
            .unwrap_or((screen_h - 48.0 - cur_h as f64).max(0.0));
        let win_bottom_cocoa = (screen_h - win_top_cg - cur_h as f64).max(0.0);

        let rect = CGRect {
            origin: CGPoint {
                x: win_left,
                y: win_bottom_cocoa,
            },
            size: CGSize {
                width: cur_w as f64,
                height: cur_h as f64,
            },
        };

        let ns_window_alloc = send_void_0(cls("NSWindow"), sel("alloc"));
        let init_fn: unsafe extern "C" fn(*mut c_void, *mut c_void, CGRect, usize, usize, i8) -> *mut c_void =
            std::mem::transmute(objc_msgSend as *const c_void);
        // styleMask = 0 (NSWindowStyleMaskBorderless), backing = 2 (NSBackingStoreBuffered)
        let ns_window = init_fn(
            ns_window_alloc,
            sel("initWithContentRect:styleMask:backing:defer:"),
            rect,
            0,
            2,
            0,
        );

        let clear_color = send_void_0(cls("NSColor"), sel("clearColor"));
        send_set_bool(ns_window, sel("setOpaque:"), 0);
        send_set_bool(ns_window, sel("setHasShadow:"), 0);
        send_set_ptr(ns_window, sel("setBackgroundColor:"), clear_color);
        send_set_isize(ns_window, sel("setLevel:"), 25); // NSStatusWindowLevel
        // NSWindowCollectionBehaviorCanJoinAllSpaces | Stationary | IgnoresCycle
        send_set_isize(ns_window, sel("setCollectionBehavior:"), 1 | (1 << 4) | (1 << 6));

        let view = send_void_0(ns_window, sel("contentView"));
        send_set_bool(view, sel("setWantsLayer:"), 1);
        let ns_layer = send_void_0(view, sel("layer"));

        let win_num_fn: unsafe extern "C" fn(*mut c_void, *mut c_void) -> isize =
            std::mem::transmute(objc_msgSend as *const c_void);
        let window_id = win_num_fn(ns_window, sel("windowNumber")) as u32;

        // Tray status item + app dock/launcher icon from bundled PNG asset
        const VOL_ICON_PNG: &[u8] = include_bytes!("../../assets/volumemeter.png");
        let data_fn: unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_void, usize) -> *mut c_void =
            std::mem::transmute(objc_msgSend as *const c_void);
        let ns_data = data_fn(
            cls("NSData"),
            sel("dataWithBytes:length:"),
            VOL_ICON_PNG.as_ptr() as *const c_void,
            VOL_ICON_PNG.len(),
        );
        let img_alloc = send_void_0(cls("NSImage"), sel("alloc"));
        let init_img: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> *mut c_void =
            std::mem::transmute(objc_msgSend as *const c_void);
        let app_icon = init_img(img_alloc, sel("initWithData:"), ns_data);
        if !app_icon.is_null() {
            send_set_ptr(app, sel("setApplicationIconImage:"), app_icon);
        }

        let status_bar = send_void_0(cls("NSStatusBar"), sel("systemStatusBar"));
        let mut host = Self {
            ns_window,
            ns_layer,
            window_id,
            screen_w,
            screen_h,
            win_left,
            win_top_cg,
            cur_w,
            cur_h,
            scale_pct,
            status_bar,
            status_item: std::ptr::null_mut(),
            app_icon,
            tray_added: false,
            premult_pixels: vec![0; (cur_w * cur_h) as usize],
            bg_capture_buf: vec![0xFF181C24; (BG_W * BG_H) as usize],
        };
        host.sync_tray_icon(settings.hide_tray_icon);
        host
    }

    unsafe fn sync_tray_icon(&mut self, hide: bool) {
        if self.status_bar.is_null() {
            return;
        }
        if hide && self.tray_added {
            let remove_item: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void) =
                std::mem::transmute(objc_msgSend as *const c_void);
            remove_item(self.status_bar, sel("removeStatusItem:"), self.status_item);
            self.status_item = std::ptr::null_mut();
            self.tray_added = false;
            log_line("Tray", "Removed NSStatusBar item (hide_tray_icon=true)");
        } else if !hide && !self.tray_added {
            let send_void_0: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void =
                std::mem::transmute(objc_msgSend as *const c_void);
            let send_set_ptr: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void) =
                std::mem::transmute(objc_msgSend as *const c_void);
            let item_fn: unsafe extern "C" fn(*mut c_void, *mut c_void, f64) -> *mut c_void =
                std::mem::transmute(objc_msgSend as *const c_void);
            let status_item = item_fn(self.status_bar, sel("statusItemWithLength:"), -1.0);
            let button = send_void_0(status_item, sel("button"));
            if !button.is_null() {
                if !self.app_icon.is_null() {
                    let set_size: unsafe extern "C" fn(*mut c_void, *mut c_void, CGSize) =
                        std::mem::transmute(objc_msgSend as *const c_void);
                    let tray_img = send_void_0(self.app_icon, sel("copy"));
                    if !tray_img.is_null() {
                        set_size(tray_img, sel("setSize:"), CGSize { width: 18.0, height: 18.0 });
                        send_set_ptr(button, sel("setImage:"), tray_img);
                    }
                } else {
                    send_set_ptr(button, sel("setTitle:"), ns_string("Vol"));
                }
            }
            self.status_item = status_item;
            self.tray_added = !status_item.is_null();
            log_line("Tray", &format!("Added NSStatusBar item: ok={}", self.tray_added));
        }
    }

    unsafe fn apply_geometry(&mut self, left: f64, top_cg: f64, scale_pct: u32) {
        let clamped_pct = scale_pct.clamp(70, 200);
        let (nw, nh) = scaled_canvas_size(clamped_pct);
        self.scale_pct = clamped_pct;
        if nw != self.cur_w || nh != self.cur_h {
            self.cur_w = nw;
            self.cur_h = nh;
            self.premult_pixels.resize((nw * nh) as usize, 0);
        }
        self.win_left = left.clamp(0.0, (self.screen_w - nw as f64).max(0.0));
        self.win_top_cg = top_cg.clamp(0.0, (self.screen_h - nh as f64).max(0.0));
        let bottom_cocoa = (self.screen_h - self.win_top_cg - nh as f64).max(0.0);
        let rect = CGRect {
            origin: CGPoint {
                x: self.win_left,
                y: bottom_cocoa,
            },
            size: CGSize {
                width: nw as f64,
                height: nh as f64,
            },
        };
        let set_frame: unsafe extern "C" fn(*mut c_void, *mut c_void, CGRect, i8) =
            std::mem::transmute(objc_msgSend as *const c_void);
        set_frame(self.ns_window, sel("setFrame:display:"), rect, 0);
    }

    unsafe fn position_default_or_custom(&mut self, settings: &AppSettings) {
        let (nw, nh) = scaled_canvas_size(settings.osd_scale_pct);
        let left = settings
            .osd_pos_x
            .map(|x| x as f64)
            .unwrap_or((self.screen_w - nw as f64) * 0.5);
        let top_cg = settings
            .osd_pos_y
            .map(|y| y as f64)
            .unwrap_or((self.screen_h - 48.0 - nh as f64).max(0.0));
        self.apply_geometry(left, top_cg, settings.osd_scale_pct);
    }

    unsafe fn position_at_cursor(&mut self, mx: f32, my: f32, scale_pct: u32, vol: f32) {
        let s = (scale_pct.clamp(70, 200) as f32) / 100.0;
        let ox = (CANVAS_W - PILL_W) as f32 * 0.5;
        let oy = (CANVAS_H - PILL_H) as f32 * 0.5;
        let knob_lx = ox + BAR_X as f32 + BAR_W as f32 * vol.clamp(0.0, 1.0);
        let knob_ly = oy + PILL_H as f32 * 0.5;
        let left = mx as f64 - (knob_lx * s) as f64;
        let top_cg = my as f64 - (knob_ly * s) as f64;
        self.apply_geometry(left, top_cg, scale_pct);
    }

    unsafe fn cursor_top_left(&self) -> (f32, f32) {
        let mouse_loc: unsafe extern "C" fn(*mut c_void, *mut c_void) -> CGPoint =
            std::mem::transmute(objc_msgSend as *const c_void);
        let p = mouse_loc(cls("NSEvent"), sel("mouseLocation"));
        (p.x as f32, (self.screen_h - p.y) as f32)
    }

    unsafe fn show(&self) {
        let send_ptr: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void) =
            std::mem::transmute(objc_msgSend as *const c_void);
        send_ptr(self.ns_window, sel("orderFrontRegardless"), std::ptr::null_mut());
    }

    unsafe fn hide(&self) {
        let send_ptr: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void) =
            std::mem::transmute(objc_msgSend as *const c_void);
        send_ptr(self.ns_window, sel("orderOut:"), std::ptr::null_mut());
    }

    unsafe fn capture_backdrop(&mut self, engine: &mut OsdEngine, force_rebuild: bool) {
        if engine.settings.gaming_mode {
            return;
        }
        let s = (self.scale_pct.clamp(70, 200) as f64) / 100.0;
        let pad_s = BG_PAD as f64 * s;
        let cap_w = (BG_W as f64 * s).round().max(1.0);
        let cap_h = (BG_H as f64 * s).round().max(1.0);
        let rect = CGRect {
            origin: CGPoint {
                x: self.win_left - pad_s,
                y: self.win_top_cg - pad_s,
            },
            size: CGSize {
                width: cap_w,
                height: cap_h,
            },
        };
        let img = CGWindowListCreateImage(
            rect,
            K_CG_WINDOW_LIST_OPTION_ON_SCREEN_BELOW_WINDOW,
            self.window_id,
            1, // kCGWindowImageBoundsIgnoreFraming
        );
        if img.is_null() {
            return;
        }
        let iw = CGImageGetWidth(img);
        let ih = CGImageGetHeight(img);
        let stride = CGImageGetBytesPerRow(img);
        let provider = CGImageGetDataProvider(img);
        let cf_data = if !provider.is_null() {
            CGDataProviderCopyData(provider)
        } else {
            std::ptr::null()
        };
        if !cf_data.is_null() && iw > 0 && ih > 0 {
            let ptr = CFDataGetBytePtr(cf_data);
            let len = CFDataGetLength(cf_data) as usize;
            let bytes = std::slice::from_raw_parts(ptr, len);
            let sx_ratio = iw as f32 / BG_W as f32;
            let sy_ratio = ih as f32 / BG_H as f32;
            for y in 0..BG_H as usize {
                let sy = ((y as f32 + 0.5) * sy_ratio).floor().clamp(0.0, (ih - 1) as f32) as usize;
                for x in 0..BG_W as usize {
                    let sx = ((x as f32 + 0.5) * sx_ratio).floor().clamp(0.0, (iw - 1) as f32) as usize;
                    let off = sy * stride + sx * 4;
                    if off + 3 < len {
                        let b = bytes[off] as u32;
                        let g = bytes[off + 1] as u32;
                        let r = bytes[off + 2] as u32;
                        self.bg_capture_buf[y * BG_W as usize + x] =
                            0xFF00_0000 | (r << 16) | (g << 8) | b;
                    }
                }
            }
            CFRelease(cf_data);
        }
        CGImageRelease(img);
        engine.update_background_if_changed(&self.bg_capture_buf, force_rebuild);
    }

    unsafe fn present(&mut self, engine: &mut OsdEngine) {
        if engine.frame_dirty {
            engine.compose_frame_pixels();
            if engine.last_frame_flat {
                blit_2x_region_premul_alpha(
                    &engine.pill_pixels,
                    PILL_W * SS,
                    PILL_H * SS,
                    ((CANVAS_W - PILL_W) / 2) * SS,
                    ((CANVAS_H - PILL_H) / 2) * SS,
                    CANVAS_W,
                    CANVAS_H,
                    &mut self.premult_pixels,
                    self.cur_w,
                    self.cur_h,
                    255,
                );
            } else {
                blit_2x_region_premul_alpha(
                    &engine.hi_pixels,
                    CANVAS_W * SS,
                    CANVAS_H * SS,
                    0,
                    0,
                    CANVAS_W,
                    CANVAS_H,
                    &mut self.premult_pixels,
                    self.cur_w,
                    self.cur_h,
                    255,
                );
            }
        }

        let opacity = engine.current_opacity();
        engine.last_opacity = opacity as i16;

        let alpha_fn: unsafe extern "C" fn(*mut c_void, *mut c_void, f64) =
            std::mem::transmute(objc_msgSend as *const c_void);
        alpha_fn(self.ns_window, sel("setAlphaValue:"), opacity as f64 / 255.0);

        let cs = CGColorSpaceCreateDeviceRGB();
        let ctx = CGBitmapContextCreate(
            self.premult_pixels.as_mut_ptr() as *mut c_void,
            self.cur_w as usize,
            self.cur_h as usize,
            8,
            (self.cur_w * 4) as usize,
            cs,
            K_CG_IMAGE_ALPHA_PREMULTIPLIED_FIRST | K_CG_BITMAP_BYTE_ORDER_32_LITTLE,
        );
        if !ctx.is_null() {
            let cg_img = CGBitmapContextCreateImage(ctx);
            if !cg_img.is_null() {
                let set_contents: unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_void) =
                    std::mem::transmute(objc_msgSend as *const c_void);
                set_contents(self.ns_layer, sel("setContents:"), cg_img);
                CGImageRelease(cg_img);
            }
            CGContextRelease(ctx);
        }
        CGColorSpaceRelease(cs);
    }

    unsafe fn pump_appkit_events(&mut self, engine: &mut OsdEngine, audio: &MacAudioController) {
        let send_void: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void =
            std::mem::transmute(objc_msgSend as *const c_void);
        let app = send_void(cls("NSApplication"), sel("sharedApplication"));
        let mode = ns_string("kCFRunLoopDefaultMode");
        let distant_past = send_void(cls("NSDate"), sel("distantPast"));

        let next_event: unsafe extern "C" fn(
            *mut c_void,
            *mut c_void,
            usize,
            *mut c_void,
            *mut c_void,
            i8,
        ) -> *mut c_void = std::mem::transmute(objc_msgSend as *const c_void);
        let send_event: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void) =
            std::mem::transmute(objc_msgSend as *const c_void);
        let event_type: unsafe extern "C" fn(*mut c_void, *mut c_void) -> usize =
            std::mem::transmute(objc_msgSend as *const c_void);
        let event_loc: unsafe extern "C" fn(*mut c_void, *mut c_void) -> CGPoint =
            std::mem::transmute(objc_msgSend as *const c_void);
        let delta_y: unsafe extern "C" fn(*mut c_void, *mut c_void) -> f64 =
            std::mem::transmute(objc_msgSend as *const c_void);
        let event_win: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void =
            std::mem::transmute(objc_msgSend as *const c_void);

        let inv_scale = 100.0 / (self.scale_pct.clamp(70, 200) as f64);

        loop {
            let ev = next_event(
                app,
                sel("nextEventMatchingMask:untilDate:inMode:dequeue:"),
                usize::MAX,
                distant_past,
                mode,
                1,
            );
            if ev.is_null() {
                break;
            }
            if event_win(ev, sel("window")) == self.ns_window {
                let etype = event_type(ev, sel("type"));
                let loc = event_loc(ev, sel("locationInWindow"));
                let lx = loc.x * inv_scale;
                let ly = (self.cur_h as f64 - loc.y) * inv_scale;
                let client_x = lx.round() as i32;
                let px = lx as f32 - (CANVAS_W - PILL_W) as f32 * 0.5;
                let py = ly as f32 - (CANVAS_H - PILL_H) as f32 * 0.5;
                match etype {
                    1 => {
                        // NSLeftMouseDown
                        if px >= -4.0 && px <= PILL_W as f32 + 4.0 && py >= -4.0 && py <= PILL_H as f32 + 4.0 {
                            engine.fading_out = false;
                            engine.hold_remaining_ms = 1250.0;
                            if px < BAR_X as f32 - 6.0 {
                                audio.request_toggle_mute();
                            } else if px <= (BAR_X + BAR_W) as f32 + 14.0 {
                                engine.is_dragging = true;
                                let vol = engine.apply_drag_at_client_x(client_x);
                                audio.request_set_volume(vol);
                                self.present(engine);
                            }
                        }
                    }
                    6 => {
                        // NSLeftMouseDragged
                        if engine.is_dragging {
                            let vol = engine.apply_drag_at_client_x(client_x);
                            audio.request_set_volume(vol);
                            self.present(engine);
                        }
                    }
                    2 => {
                        // NSLeftMouseUp
                        engine.is_dragging = false;
                        engine.hold_remaining_ms = 1250.0;
                    }
                    22 => {
                        // NSScrollWheel
                        let dy = delta_y(ev, sel("scrollingDeltaY"));
                        if dy.abs() > 0.01 {
                            let vol = engine.apply_wheel_delta(dy > 0.0);
                            audio.request_set_volume(vol);
                            self.present(engine);
                        }
                    }
                    _ => {}
                }
            }
            send_event(app, sel("sendEvent:"), ev);
        }
    }
}

pub(crate) fn apply_start_at_login(enabled: bool) {
    let Some(home) = std::env::var_os("HOME") else {
        return;
    };
    let agents_dir = std::path::PathBuf::from(home).join("Library").join("LaunchAgents");
    let plist_path = agents_dir.join("com.maoibaoi.rustyvolumemeter.plist");
    if !enabled {
        let _ = std::fs::remove_file(&plist_path);
        return;
    }
    let Ok(cur_exe) = std::env::current_exe() else {
        return;
    };
    let target_exe = cur_exe
        .parent()
        .map(|dir| dir.join("RustyVolumeMeter"))
        .filter(|p| p.exists())
        .unwrap_or(cur_exe);
    let _ = std::fs::create_dir_all(&agents_dir);
    let escaped_path = target_exe
        .to_string_lossy()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let plist = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n\
         <dict>\n\
         \t<key>Label</key>\n\
         \t<string>com.maoibaoi.rustyvolumemeter</string>\n\
         \t<key>ProgramArguments</key>\n\
         \t<array>\n\
         \t\t<string>{escaped_path}</string>\n\
         \t</array>\n\
         \t<key>RunAtLoad</key>\n\
         \t<true/>\n\
         \t<key>KeepAlive</key>\n\
         \t<false/>\n\
         </dict>\n\
         </plist>\n"
    );
    let _ = std::fs::write(&plist_path, plist);
}

pub fn run_osd_app() {
    install_panic_hook();
    let settings = load_settings();
    set_debug_logging_enabled(settings.debug_logging);
    log_line(
        "Startup",
        &format!(
            "macOS v{} hide_tray={} gaming={} gesture={} dir={} pos=({:?},{:?}) scale={}%",
            env!("CARGO_PKG_VERSION"),
            settings.hide_tray_icon,
            settings.gaming_mode,
            settings.gesture_enabled,
            settings.gesture_direction.as_str(),
            settings.osd_pos_x,
            settings.osd_pos_y,
            settings.osd_scale_pct,
        ),
    );
    apply_start_at_login(settings.start_with_windows);
    let mut engine = OsdEngine::new(settings);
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
    let audio = MacAudioController::new();
    let init_vol = f32::from_bits(audio.shared.latest_vol.load(Ordering::Acquire));
    let init_muted = audio.shared.latest_muted.load(Ordering::Acquire);
    let _ = engine.on_external_volume(init_vol, init_muted);

    let mut host = unsafe { MacWindowHost::new(&settings) };
    let mut last_cfg_stamp = config_modified_stamp();
    let mut last_test_stamp = test_trigger_stamp();

    loop {
        unsafe {
            host.pump_appkit_events(&mut engine, &audio);
        }

        // Poll NSEvent mouseLocation for circle gesture while OSD is hidden
        if !engine.visible && engine.settings.gesture_enabled {
            let (mx, my) = unsafe { host.cursor_top_left() };
            let now_ms = engine.elapsed_ms();
            if let Some(_dir) = gesture.push(mx, my, now_ms) {
                log_line("Gesture", &format!("Triggered circle gesture at ({mx:.0}, {my:.0})"));
                let (show, _) = engine.show_volume(engine.last_vol.max(0.0), engine.last_muted, 1);
                if show {
                    unsafe {
                        host.position_at_cursor(mx, my, engine.settings.osd_scale_pct, engine.last_vol.max(0.0));
                        host.capture_backdrop(&mut engine, true);
                        host.present(&mut engine);
                        host.show();
                    }
                }
            }
        }

        // Fallback CoreAudio poll keeps device switches & keyboard volume keys ultra responsive
        refresh_coreaudio_snapshot(&audio.shared);
        let cur_vol = f32::from_bits(audio.shared.latest_vol.load(Ordering::Acquire));
        let cur_muted = audio.shared.latest_muted.load(Ordering::Acquire);
        if audio.shared.dirty.swap(false, Ordering::AcqRel)
            || (cur_vol - engine.last_vol).abs() > 0.002
            || cur_muted != engine.last_muted
        {
            let was_visible = engine.visible;
            let (show, _) = engine.on_external_volume(cur_vol, cur_muted);
            if show && !was_visible {
                log_line("Audio", &format!("Show vol={cur_vol:.2} muted={cur_muted}"));
                unsafe {
                    host.position_default_or_custom(&engine.settings);
                    host.capture_backdrop(&mut engine, true);
                    host.present(&mut engine);
                    host.show();
                }
            }
        }

        let cfg_stamp = config_modified_stamp();
        if cfg_stamp != last_cfg_stamp {
            last_cfg_stamp = cfg_stamp;
            let new_settings = load_settings();
            set_debug_logging_enabled(new_settings.debug_logging);
            log_line(
                "Settings",
                &format!(
                    "Reloaded: hide_tray={} gaming={} gesture={} dir={} pos=({:?},{:?}) scale={}%",
                    new_settings.hide_tray_icon,
                    new_settings.gaming_mode,
                    new_settings.gesture_enabled,
                    new_settings.gesture_direction.as_str(),
                    new_settings.osd_pos_x,
                    new_settings.osd_pos_y,
                    new_settings.osd_scale_pct,
                ),
            );
            apply_start_at_login(new_settings.start_with_windows);
            engine.apply_settings(new_settings);
            gesture.apply_config(
                new_settings.gesture_min_turns,
                new_settings.gesture_max_turns,
                new_settings.gesture_strict_turns,
                new_settings.gesture_direction,
                new_settings.gesture_min_size_px,
                new_settings.gesture_max_size_px,
                new_settings.gesture_min_speed_px_s,
            );
            unsafe {
                host.sync_tray_icon(new_settings.hide_tray_icon);
                host.position_default_or_custom(&new_settings);
                if engine.visible {
                    host.capture_backdrop(&mut engine, true);
                    host.present(&mut engine);
                }
            }
        }

        let test_stamp = test_trigger_stamp();
        if test_stamp != last_test_stamp {
            last_test_stamp = test_stamp;
            let (show, _) = engine.show_volume(engine.last_vol.max(0.0), engine.last_muted, 1);
            if show {
                unsafe {
                    host.position_default_or_custom(&engine.settings);
                    host.capture_backdrop(&mut engine, true);
                    host.present(&mut engine);
                    host.show();
                }
            }
        }

        if engine.visible {
            let step = engine.step_animation(false);
            unsafe {
                if step.hide_window {
                    host.hide();
                } else {
                    if step.need_bg_capture {
                        host.capture_backdrop(&mut engine, false);
                    }
                    if step.need_render {
                        host.present(&mut engine);
                    }
                }
            }
            let sleep_ms = if engine.settings.gaming_mode { 33 } else { 8 };
            std::thread::sleep(Duration::from_millis(sleep_ms));
        } else {
            let sleep_ms = if engine.settings.gesture_enabled { 30 } else { 45 };
            std::thread::sleep(Duration::from_millis(sleep_ms));
        }
    }
}
