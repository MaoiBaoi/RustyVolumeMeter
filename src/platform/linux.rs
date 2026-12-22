use std::ffi::{c_char, c_int, c_long, c_uint, c_ulong, c_void, CString};
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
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

// Runtime dynamic loader so Linux compiles with zero `-dev` headers installed.
#[link(name = "dl")]
extern "C" {
    fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

const RTLD_LAZY: c_int = 1;

#[derive(Clone, Copy)]
enum AudioCliKind {
    Wpctl,
    Pactl,
}

struct SharedLinuxAudio {
    kind: Option<AudioCliKind>,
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

fn detect_audio_cli() -> Option<AudioCliKind> {
    if Command::new("wpctl")
        .args(["get-volume", "@DEFAULT_AUDIO_SINK@"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
    {
        return Some(AudioCliKind::Wpctl);
    }
    if Command::new("pactl")
        .args(["get-sink-volume", "@DEFAULT_SINK@"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
    {
        return Some(AudioCliKind::Pactl);
    }
    None
}

fn query_volume(kind: AudioCliKind) -> Option<(f32, bool)> {
    match kind {
        AudioCliKind::Wpctl => {
            let out = Command::new("wpctl")
                .args(["get-volume", "@DEFAULT_AUDIO_SINK@"])
                .output()
                .ok()?;
            let text = String::from_utf8_lossy(&out.stdout);
            // Format: "Volume: 0.65 [MUTED]"
            let muted = text.contains("[MUTED]");
            let vol = text
                .split_whitespace()
                .find_map(|tok| tok.parse::<f32>().ok())
                .unwrap_or(0.5)
                .clamp(0.0, 1.0);
            Some((vol, muted))
        }
        AudioCliKind::Pactl => {
            let vout = Command::new("pactl")
                .args(["get-sink-volume", "@DEFAULT_SINK@"])
                .output()
                .ok()?;
            let vtext = String::from_utf8_lossy(&vout.stdout);
            let pct = vtext
                .split('%')
                .next()
                .and_then(|lhs| lhs.split_whitespace().last())
                .and_then(|n| n.parse::<f32>().ok())
                .unwrap_or(50.0);
            let mout = Command::new("pactl")
                .args(["get-sink-mute", "@DEFAULT_SINK@"])
                .output()
                .ok()?;
            let mtext = String::from_utf8_lossy(&mout.stdout);
            let muted = mtext.to_ascii_lowercase().contains("yes");
            Some(((pct / 100.0).clamp(0.0, 1.0), muted))
        }
    }
}

struct LinuxAudioController {
    shared: Arc<SharedLinuxAudio>,
}

impl LinuxAudioController {
    fn new() -> Self {
        let kind = detect_audio_cli();
        let (init_v, init_m) = kind.and_then(query_volume).unwrap_or((0.5, false));
        let shared = Arc::new(SharedLinuxAudio {
            kind,
            latest_vol: AtomicU32::new(init_v.to_bits()),
            latest_muted: AtomicBool::new(init_m),
            dirty: AtomicBool::new(false),
            cmd_lock: Mutex::new(AudioCmd {
                set_vol: None,
                toggle_mute: false,
                stop: false,
            }),
            cmd_cv: Condvar::new(),
        });

        // Writer thread for volume slider drag & wheel events
        let writer = Arc::clone(&shared);
        std::thread::spawn(move || loop {
            let (vol_req, mute_req) = {
                let mut g = writer.cmd_lock.lock().unwrap();
                while !g.stop && g.set_vol.is_none() && !g.toggle_mute {
                    g = writer.cmd_cv.wait(g).unwrap();
                }
                if g.stop {
                    break;
                }
                let v = g.set_vol.take();
                let m = g.toggle_mute;
                g.toggle_mute = false;
                (v, m)
            };

            if let Some(kind) = writer.kind {
                if let Some(v) = vol_req {
                    let pct = (v.clamp(0.0, 1.0) * 100.0).round() as i32;
                    match kind {
                        AudioCliKind::Wpctl => {
                            let _ = Command::new("wpctl")
                                .args(["set-mute", "@DEFAULT_AUDIO_SINK@", "0"])
                                .status();
                            let _ = Command::new("wpctl")
                                .args(["set-volume", "@DEFAULT_AUDIO_SINK@", &format!("{:.3}", v.clamp(0.0, 1.0))])
                                .status();
                        }
                        AudioCliKind::Pactl => {
                            let _ = Command::new("pactl")
                                .args(["set-sink-mute", "@DEFAULT_SINK@", "0"])
                                .status();
                            let _ = Command::new("pactl")
                                .args(["set-sink-volume", "@DEFAULT_SINK@", &format!("{pct}%")])
                                .status();
                        }
                    }
                }
                if mute_req {
                    match kind {
                        AudioCliKind::Wpctl => {
                            let _ = Command::new("wpctl")
                                .args(["set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"])
                                .status();
                        }
                        AudioCliKind::Pactl => {
                            let _ = Command::new("pactl")
                                .args(["set-sink-mute", "@DEFAULT_SINK@", "toggle"])
                                .status();
                        }
                    }
                    if let Some((v, m)) = query_volume(kind) {
                        writer.latest_vol.store(v.to_bits(), Ordering::Release);
                        writer.latest_muted.store(m, Ordering::Release);
                        writer.dirty.store(true, Ordering::Release);
                    }
                }
            }
        });

        // Instant subscriber thread (`pactl subscribe` works on both PulseAudio and pipewire-pulse)
        let sub = Arc::clone(&shared);
        std::thread::spawn(move || {
            if let Ok(mut child) = Command::new("pactl")
                .arg("subscribe")
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
            {
                if let Some(stdout) = child.stdout.take() {
                    let reader = BufReader::new(stdout);
                    for line in reader.lines().map_while(Result::ok) {
                        if line.contains("sink") || line.contains("server") {
                            if let Some(kind) = sub.kind {
                                if let Some((v, m)) = query_volume(kind) {
                                    sub.latest_vol.store(v.to_bits(), Ordering::Release);
                                    sub.latest_muted.store(m, Ordering::Release);
                                    sub.dirty.store(true, Ordering::Release);
                                }
                            }
                        }
                    }
                }
                let _ = child.wait();
            }
        });

        Self { shared }
    }

    fn poll_refresh(&self) {
        if let Some(kind) = self.shared.kind {
            if let Some((v, m)) = query_volume(kind) {
                self.shared.latest_vol.store(v.to_bits(), Ordering::Release);
                self.shared.latest_muted.store(m, Ordering::Release);
            }
        }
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

impl super::AudioBackend for LinuxAudioController {
    fn name(&self) -> &'static str {
        "Linux PipeWire / PulseAudio"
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

impl Drop for LinuxAudioController {
    fn drop(&mut self) {
        let mut g = self.shared.cmd_lock.lock().unwrap();
        g.stop = true;
        self.shared.cmd_cv.notify_one();
    }
}

#[repr(C)]
struct XVisualInfo {
    visual: *mut c_void,
    visualid: c_ulong,
    screen: c_int,
    depth: c_int,
    class: c_int,
    red_mask: c_ulong,
    green_mask: c_ulong,
    blue_mask: c_ulong,
    colormap_size: c_int,
    bits_per_rgb: c_int,
}

#[repr(C)]
struct XSetWindowAttributes {
    background_pixmap: c_ulong,
    background_pixel: c_ulong,
    border_pixmap: c_ulong,
    border_pixel: c_ulong,
    bit_gravity: c_int,
    win_gravity: c_int,
    backing_store: c_int,
    backing_planes: c_ulong,
    backing_pixel: c_ulong,
    save_under: c_int,
    event_mask: c_long,
    do_not_propagate_mask: c_long,
    override_redirect: c_int,
    colormap: c_ulong,
    cursor: c_ulong,
}

#[repr(C)]
struct XEvent {
    raw: [c_long; 24],
}

#[repr(C)]
struct XButtonEvent {
    type_: c_int,
    serial: c_ulong,
    send_event: c_int,
    display: *mut c_void,
    window: c_ulong,
    root: c_ulong,
    subwindow: c_ulong,
    time: c_ulong,
    x: c_int,
    y: c_int,
    x_root: c_int,
    y_root: c_int,
    state: c_uint,
    button: c_uint,
    same_screen: c_int,
}

#[repr(C)]
struct XMotionEvent {
    type_: c_int,
    serial: c_ulong,
    send_event: c_int,
    display: *mut c_void,
    window: c_ulong,
    root: c_ulong,
    subwindow: c_ulong,
    time: c_ulong,
    x: c_int,
    y: c_int,
    x_root: c_int,
    y_root: c_int,
    state: c_uint,
    is_hint: c_char,
    same_screen: c_int,
}

#[repr(C)]
struct XImageHeader {
    width: c_int,
    height: c_int,
    xoffset: c_int,
    format: c_int,
    data: *mut c_char,
    byte_order: c_int,
    bitmap_unit: c_int,
    bitmap_bit_order: c_int,
    bitmap_pad: c_int,
    depth: c_int,
    bytes_per_line: c_int,
    bits_per_pixel: c_int,
    red_mask: c_ulong,
    green_mask: c_ulong,
    blue_mask: c_ulong,
    obdata: *mut c_void,
    create_image: *mut c_void,
    destroy_image: Option<unsafe extern "C" fn(*mut XImageHeader) -> c_int>,
    get_pixel: Option<unsafe extern "C" fn(*mut XImageHeader, c_int, c_int) -> c_ulong>,
    put_pixel: *mut c_void,
    sub_image: *mut c_void,
    add_pixel: *mut c_void,
}

struct X11Api {
    open_display: unsafe extern "C" fn(*const c_char) -> *mut c_void,
    close_display: unsafe extern "C" fn(*mut c_void) -> c_int,
    default_screen: unsafe extern "C" fn(*mut c_void) -> c_int,
    default_root_window: unsafe extern "C" fn(*mut c_void) -> c_ulong,
    display_width: unsafe extern "C" fn(*mut c_void, c_int) -> c_int,
    display_height: unsafe extern "C" fn(*mut c_void, c_int) -> c_int,
    match_visual_info: unsafe extern "C" fn(*mut c_void, c_int, c_int, c_int, *mut XVisualInfo) -> c_int,
    create_colormap: unsafe extern "C" fn(*mut c_void, c_ulong, *mut c_void, c_int) -> c_ulong,
    create_window: unsafe extern "C" fn(*mut c_void, c_ulong, c_int, c_int, c_uint, c_uint, c_uint, c_int, c_uint, *mut c_void, c_ulong, *mut XSetWindowAttributes) -> c_ulong,
    destroy_window: unsafe extern "C" fn(*mut c_void, c_ulong) -> c_int,
    move_resize_window: unsafe extern "C" fn(*mut c_void, c_ulong, c_int, c_int, c_uint, c_uint) -> c_int,
    query_pointer: unsafe extern "C" fn(*mut c_void, c_ulong, *mut c_ulong, *mut c_ulong, *mut c_int, *mut c_int, *mut c_int, *mut c_int, *mut c_uint) -> c_int,
    map_raised: unsafe extern "C" fn(*mut c_void, c_ulong) -> c_int,
    unmap_window: unsafe extern "C" fn(*mut c_void, c_ulong) -> c_int,
    create_gc: unsafe extern "C" fn(*mut c_void, c_ulong, c_ulong, *mut c_void) -> *mut c_void,
    free_gc: unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_int,
    create_image: unsafe extern "C" fn(*mut c_void, *mut c_void, c_uint, c_int, c_int, *mut c_char, c_uint, c_uint, c_int, c_int) -> *mut XImageHeader,
    put_image: unsafe extern "C" fn(*mut c_void, c_ulong, *mut c_void, *mut XImageHeader, c_int, c_int, c_int, c_int, c_uint, c_uint) -> c_int,
    get_image: unsafe extern "C" fn(*mut c_void, c_ulong, c_int, c_int, c_uint, c_uint, c_ulong, c_int) -> *mut XImageHeader,
    pending: unsafe extern "C" fn(*mut c_void) -> c_int,
    next_event: unsafe extern "C" fn(*mut c_void, *mut XEvent) -> c_int,
    flush: unsafe extern "C" fn(*mut c_void) -> c_int,
    intern_atom: unsafe extern "C" fn(*mut c_void, *const c_char, c_int) -> c_ulong,
    change_property: unsafe extern "C" fn(*mut c_void, c_ulong, c_ulong, c_ulong, c_int, c_int, *const u8, c_int) -> c_int,
    store_name: unsafe extern "C" fn(*mut c_void, c_ulong, *const c_char) -> c_int,
}

unsafe fn load_sym<T>(lib: *mut c_void, name: &str) -> Option<T> {
    let c = CString::new(name).ok()?;
    let ptr = dlsym(lib, c.as_ptr());
    if ptr.is_null() {
        None
    } else {
        Some(std::mem::transmute_copy(&ptr))
    }
}

impl X11Api {
    unsafe fn load() -> Option<Self> {
        let name = CString::new("libX11.so.6").unwrap();
        let lib = dlopen(name.as_ptr(), RTLD_LAZY);
        if lib.is_null() {
            return None;
        }
        Some(Self {
            open_display: load_sym(lib, "XOpenDisplay")?,
            close_display: load_sym(lib, "XCloseDisplay")?,
            default_screen: load_sym(lib, "XDefaultScreen")?,
            default_root_window: load_sym(lib, "XDefaultRootWindow")?,
            display_width: load_sym(lib, "XDisplayWidth")?,
            display_height: load_sym(lib, "XDisplayHeight")?,
            match_visual_info: load_sym(lib, "XMatchVisualInfo")?,
            create_colormap: load_sym(lib, "XCreateColormap")?,
            create_window: load_sym(lib, "XCreateWindow")?,
            destroy_window: load_sym(lib, "XDestroyWindow")?,
            move_resize_window: load_sym(lib, "XMoveResizeWindow")?,
            query_pointer: load_sym(lib, "XQueryPointer")?,
            map_raised: load_sym(lib, "XMapRaised")?,
            unmap_window: load_sym(lib, "XUnmapWindow")?,
            create_gc: load_sym(lib, "XCreateGC")?,
            free_gc: load_sym(lib, "XFreeGC")?,
            create_image: load_sym(lib, "XCreateImage")?,
            put_image: load_sym(lib, "XPutImage")?,
            get_image: load_sym(lib, "XGetImage")?,
            pending: load_sym(lib, "XPending")?,
            next_event: load_sym(lib, "XNextEvent")?,
            flush: load_sym(lib, "XFlush")?,
            intern_atom: load_sym(lib, "XInternAtom")?,
            change_property: load_sym(lib, "XChangeProperty")?,
            store_name: load_sym(lib, "XStoreName")?,
        })
    }
}

struct X11Overlay {
    api: X11Api,
    display: *mut c_void,
    root: c_ulong,
    window: c_ulong,
    visual: *mut c_void,
    depth: c_int,
    screen_w: i32,
    screen_h: i32,
    cur_w: i32,
    cur_h: i32,
    scale_pct: u32,
    gc: *mut c_void,
    ximage: *mut XImageHeader,
    win_left: i32,
    win_top: i32,
    is_wayland: bool,
    premult_pixels: Box<[u32]>,
    bg_capture_buf: Vec<u32>,
}

fn scaled_canvas_size(scale_pct: u32) -> (i32, i32) {
    let s = (scale_pct.clamp(70, 200) as f32) / 100.0;
    (
        (CANVAS_W as f32 * s).round().max(64.0) as i32,
        (CANVAS_H as f32 * s).round().max(32.0) as i32,
    )
}

impl X11Overlay {
    unsafe fn new(settings: &AppSettings) -> Option<Self> {
        let api = X11Api::load()?;
        let display = (api.open_display)(std::ptr::null());
        if display.is_null() {
            return None;
        }
        let screen = (api.default_screen)(display);
        let root = (api.default_root_window)(display);
        let sw = (api.display_width)(display, screen);
        let sh = (api.display_height)(display, screen);

        let mut vinfo: XVisualInfo = std::mem::zeroed();
        // 32-bit TrueColor (4) for per-pixel alpha compositing under X11/XWayland compositors
        if (api.match_visual_info)(display, screen, 32, 4, &mut vinfo) == 0 {
            (api.close_display)(display);
            return None;
        }

        let colormap = (api.create_colormap)(display, root, vinfo.visual, 0);
        let scale_pct = settings.osd_scale_pct.clamp(70, 200);
        let (cur_w, cur_h) = scaled_canvas_size(scale_pct);
        let win_left = settings
            .osd_pos_x
            .map(|x| x.clamp(0, (sw - cur_w).max(0)))
            .unwrap_or((sw - cur_w) / 2);
        let win_top = settings
            .osd_pos_y
            .map(|y| y.clamp(0, (sh - cur_h).max(0)))
            .unwrap_or((sh - cur_h - 48).max(0));

        let mut attrs: XSetWindowAttributes = std::mem::zeroed();
        attrs.colormap = colormap;
        attrs.background_pixel = 0;
        attrs.border_pixel = 0;
        attrs.override_redirect = 1;
        // ButtonPressMask(4) | ButtonReleaseMask(8) | PointerMotionMask(64)
        attrs.event_mask = 4 | 8 | 64;

        let mask: c_ulong = (1 << 1) | (1 << 3) | (1 << 9) | (1 << 11) | (1 << 13);
        let window = (api.create_window)(
            display,
            root,
            win_left,
            win_top,
            cur_w as c_uint,
            cur_h as c_uint,
            0,
            vinfo.depth,
            1, // InputOutput
            vinfo.visual,
            mask,
            &mut attrs,
        );

        // Set X11 WM_NAME, WM_CLASS, and EWMH _NET_WM_ICON so Linux docks & panels
        // immediately recognize both desktop entries and uncompressed ARGB icon sizes.
        let title_c = CString::new("RustyVolumeMeter").unwrap();
        let _ = (api.store_name)(display, window, title_c.as_ptr());

        const XA_CARDINAL: c_ulong = 6;
        const XA_STRING: c_ulong = 31;
        const PROP_MODE_REPLACE: c_int = 0;

        let wm_class_atom_name = CString::new("WM_CLASS").unwrap();
        let wm_class_atom = (api.intern_atom)(display, wm_class_atom_name.as_ptr(), 0);
        if wm_class_atom != 0 {
            let wm_class_bytes = b"rustyvolumemeter\0RustyVolumeMeter\0";
            let _ = (api.change_property)(
                display,
                window,
                wm_class_atom,
                XA_STRING,
                8,
                PROP_MODE_REPLACE,
                wm_class_bytes.as_ptr(),
                wm_class_bytes.len() as c_int,
            );
        }

        const VOL_ICO_BYTES: &[u8] = include_bytes!("../../assets/volumemeter.ico");
        let icon_words: Vec<c_ulong> = crate::core::ico::build_net_wm_icon_words(VOL_ICO_BYTES, &[32, 48, 64])
            .into_iter()
            .map(|w| w as c_ulong)
            .collect();
        if !icon_words.is_empty() {
            let icon_atom_name = CString::new("_NET_WM_ICON").unwrap();
            let icon_atom = (api.intern_atom)(display, icon_atom_name.as_ptr(), 0);
            if icon_atom != 0 {
                let _ = (api.change_property)(
                    display,
                    window,
                    icon_atom,
                    XA_CARDINAL,
                    32,
                    PROP_MODE_REPLACE,
                    icon_words.as_ptr() as *const u8,
                    icon_words.len() as c_int,
                );
            }
        }

        let gc = (api.create_gc)(display, window, 0, std::ptr::null_mut());
        let mut premult_pixels = vec![0u32; (cur_w * cur_h) as usize].into_boxed_slice();
        let ximage = (api.create_image)(
            display,
            vinfo.visual,
            vinfo.depth as c_uint,
            2, // ZPixmap
            0,
            premult_pixels.as_mut_ptr() as *mut c_char,
            cur_w as c_uint,
            cur_h as c_uint,
            32,
            cur_w * 4,
        );

        let is_wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();

        Some(Self {
            api,
            display,
            root,
            window,
            visual: vinfo.visual,
            depth: vinfo.depth,
            screen_w: sw,
            screen_h: sh,
            cur_w,
            cur_h,
            scale_pct,
            gc,
            ximage,
            win_left,
            win_top,
            is_wayland,
            premult_pixels,
            bg_capture_buf: vec![0xFF181C24; (BG_W * BG_H) as usize],
        })
    }

    unsafe fn apply_geometry(&mut self, left: i32, top: i32, scale_pct: u32) {
        let clamped_pct = scale_pct.clamp(70, 200);
        let (nw, nh) = scaled_canvas_size(clamped_pct);
        self.scale_pct = clamped_pct;
        if nw != self.cur_w || nh != self.cur_h {
            if !self.ximage.is_null() {
                (*self.ximage).data = std::ptr::null_mut();
                if let Some(destroy) = (*self.ximage).destroy_image {
                    destroy(self.ximage);
                }
                self.ximage = std::ptr::null_mut();
            }
            self.cur_w = nw;
            self.cur_h = nh;
            self.premult_pixels = vec![0u32; (nw * nh) as usize].into_boxed_slice();
            self.ximage = (self.api.create_image)(
                self.display,
                self.visual,
                self.depth as c_uint,
                2,
                0,
                self.premult_pixels.as_mut_ptr() as *mut c_char,
                nw as c_uint,
                nh as c_uint,
                32,
                nw * 4,
            );
        }
        self.win_left = left.clamp(0, (self.screen_w - nw).max(0));
        self.win_top = top.clamp(0, (self.screen_h - nh).max(0));
        let _ = (self.api.move_resize_window)(
            self.display,
            self.window,
            self.win_left,
            self.win_top,
            nw as c_uint,
            nh as c_uint,
        );
    }

    unsafe fn position_default_or_custom(&mut self, settings: &AppSettings) {
        let (nw, nh) = scaled_canvas_size(settings.osd_scale_pct);
        let left = settings
            .osd_pos_x
            .unwrap_or((self.screen_w - nw) / 2);
        let top = settings
            .osd_pos_y
            .unwrap_or((self.screen_h - nh - 48).max(0));
        self.apply_geometry(left, top, settings.osd_scale_pct);
    }

    unsafe fn position_at_cursor(&mut self, mx: f32, my: f32, scale_pct: u32, vol: f32) {
        let s = (scale_pct.clamp(70, 200) as f32) / 100.0;
        let ox = (CANVAS_W - PILL_W) as f32 * 0.5;
        let oy = (CANVAS_H - PILL_H) as f32 * 0.5;
        let knob_lx = ox + BAR_X as f32 + BAR_W as f32 * vol.clamp(0.0, 1.0);
        let knob_ly = oy + PILL_H as f32 * 0.5;
        let left = (mx - knob_lx * s).round() as i32;
        let top = (my - knob_ly * s).round() as i32;
        self.apply_geometry(left, top, scale_pct);
    }

    unsafe fn query_root_pointer(&self) -> Option<(f32, f32)> {
        if self.is_wayland {
            return None;
        }
        let mut root_ret: c_ulong = 0;
        let mut child_ret: c_ulong = 0;
        let mut root_x: c_int = 0;
        let mut root_y: c_int = 0;
        let mut win_x: c_int = 0;
        let mut win_y: c_int = 0;
        let mut mask: c_uint = 0;
        let ok = (self.api.query_pointer)(
            self.display,
            self.root,
            &mut root_ret,
            &mut child_ret,
            &mut root_x,
            &mut root_y,
            &mut win_x,
            &mut win_y,
            &mut mask,
        );
        if ok != 0 {
            Some((root_x as f32, root_y as f32))
        } else {
            None
        }
    }

    unsafe fn capture_backdrop(&mut self, engine: &mut OsdEngine, force_rebuild: bool) {
        if engine.settings.gaming_mode || self.is_wayland {
            return;
        }
        let s = (self.scale_pct.clamp(70, 200) as f32) / 100.0;
        let pad_s = (BG_PAD as f32 * s).round() as i32;
        let cap_x = (self.win_left - pad_s).clamp(0, (self.screen_w - 1).max(0));
        let cap_y = (self.win_top - pad_s).clamp(0, (self.screen_h - 1).max(0));
        let want_w = (BG_W as f32 * s).round().max(1.0) as i32;
        let want_h = (BG_H as f32 * s).round().max(1.0) as i32;
        let cap_w = want_w.min((self.screen_w - cap_x).max(1));
        let cap_h = want_h.min((self.screen_h - cap_y).max(1));
        let img = (self.api.get_image)(
            self.display,
            self.root,
            cap_x,
            cap_y,
            cap_w as c_uint,
            cap_h as c_uint,
            u64::MAX as c_ulong,
            2, // ZPixmap
        );
        if img.is_null() {
            return;
        }
        if let Some(get_px) = (*img).get_pixel {
            let sx_ratio = cap_w as f32 / BG_W as f32;
            let sy_ratio = cap_h as f32 / BG_H as f32;
            for y in 0..BG_H {
                let sy = ((y as f32 + 0.5) * sy_ratio).floor().clamp(0.0, (cap_h - 1) as f32) as i32;
                for x in 0..BG_W {
                    let sx = ((x as f32 + 0.5) * sx_ratio).floor().clamp(0.0, (cap_w - 1) as f32) as i32;
                    let px = get_px(img, sx, sy) as u32;
                    self.bg_capture_buf[(y * BG_W + x) as usize] = 0xFF00_0000 | (px & 0x00FF_FFFF);
                }
            }
            engine.update_background_if_changed(&self.bg_capture_buf, force_rebuild);
        }
        if let Some(destroy) = (*img).destroy_image {
            destroy(img);
        }
    }

    unsafe fn show(&self) {
        (self.api.map_raised)(self.display, self.window);
        (self.api.flush)(self.display);
    }

    unsafe fn hide(&self) {
        (self.api.unmap_window)(self.display, self.window);
        (self.api.flush)(self.display);
    }

    unsafe fn present(&mut self, engine: &mut OsdEngine) {
        if engine.frame_dirty {
            engine.compose_frame_pixels();
        }
        let opacity = engine.current_opacity();
        engine.last_opacity = opacity as i16;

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
                opacity,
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
                opacity,
            );
        }
        if !self.ximage.is_null() {
            (self.api.put_image)(
                self.display,
                self.window,
                self.gc,
                self.ximage,
                0,
                0,
                0,
                0,
                self.cur_w as c_uint,
                self.cur_h as c_uint,
            );
            (self.api.flush)(self.display);
        }
    }

    unsafe fn pump_events(&mut self, engine: &mut OsdEngine, audio: &LinuxAudioController) {
        let mut ev = XEvent { raw: [0; 24] };
        let inv_scale = 100.0 / (self.scale_pct.clamp(70, 200) as f32);
        while (self.api.pending)(self.display) > 0 {
            (self.api.next_event)(self.display, &mut ev);
            let etype = std::ptr::read(ev.raw.as_ptr() as *const c_int);
            match etype {
                4 => {
                    // ButtonPress
                    let bev = &*(ev.raw.as_ptr() as *const XButtonEvent);
                    if bev.button == 4 || bev.button == 5 {
                        let vol = engine.apply_wheel_delta(bev.button == 4);
                        audio.request_set_volume(vol);
                        self.present(engine);
                    } else if bev.button == 1 {
                        let lx = bev.x as f32 * inv_scale;
                        let ly = bev.y as f32 * inv_scale;
                        let px = lx - (CANVAS_W - PILL_W) as f32 * 0.5;
                        let py = ly - (CANVAS_H - PILL_H) as f32 * 0.5;
                        if px >= -4.0 && px <= PILL_W as f32 + 4.0 && py >= -4.0 && py <= PILL_H as f32 + 4.0 {
                            engine.fading_out = false;
                            engine.hold_remaining_ms = 1250.0;
                            if px < BAR_X as f32 - 6.0 {
                                audio.request_toggle_mute();
                            } else if px <= (BAR_X + BAR_W) as f32 + 14.0 {
                                engine.is_dragging = true;
                                let vol = engine.apply_drag_at_client_x(lx.round() as i32);
                                audio.request_set_volume(vol);
                                self.present(engine);
                            }
                        }
                    }
                }
                6 => {
                    // MotionNotify
                    let mev = &*(ev.raw.as_ptr() as *const XMotionEvent);
                    if engine.is_dragging {
                        let lx = (mev.x as f32 * inv_scale).round() as i32;
                        let vol = engine.apply_drag_at_client_x(lx);
                        audio.request_set_volume(vol);
                        self.present(engine);
                    }
                }
                5 => {
                    // ButtonRelease
                    engine.is_dragging = false;
                    engine.hold_remaining_ms = 1250.0;
                }
                _ => {}
            }
        }
    }
}

impl Drop for X11Overlay {
    fn drop(&mut self) {
        unsafe {
            if !self.ximage.is_null() {
                (*self.ximage).data = std::ptr::null_mut();
                if let Some(destroy) = (*self.ximage).destroy_image {
                    destroy(self.ximage);
                }
            }
            let _ = (self.api.free_gc)(self.display, self.gc);
            let _ = (self.api.destroy_window)(self.display, self.window);
            let _ = (self.api.close_display)(self.display);
        }
    }
}

pub(crate) fn apply_start_at_login(enabled: bool) {
    let autostart_dir = if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
        if !xdg.is_empty() {
            std::path::PathBuf::from(xdg).join("autostart")
        } else if let Some(home) = std::env::var_os("HOME") {
            std::path::PathBuf::from(home).join(".config").join("autostart")
        } else {
            return;
        }
    } else if let Some(home) = std::env::var_os("HOME") {
        std::path::PathBuf::from(home).join(".config").join("autostart")
    } else {
        return;
    };
    let desktop_path = autostart_dir.join("rustyvolumemeter.desktop");
    if !enabled {
        let _ = std::fs::remove_file(&desktop_path);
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
    let _ = std::fs::create_dir_all(&autostart_dir);
    let content = format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=RustyVolumeMeter\n\
         Comment=Lightweight LiquidGlass Volume OSD\n\
         Exec=\"{}\"\n\
         Terminal=false\n\
         X-GNOME-Autostart-enabled=true\n",
        target_exe.to_string_lossy()
    );
    let _ = std::fs::write(&desktop_path, content);
}

/// Toggles KDE Plasma's native volume OSD via `kwriteconfig6`/`kwriteconfig5` when running on KDE.
/// Other Linux desktops (GNOME, Sway, Hyprland, i3) are left untouched.
pub(crate) fn apply_hide_kde_osd(hide: bool) {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    if !desktop.to_ascii_lowercase().contains("kde") {
        return;
    }
    let val = if hide { "false" } else { "true" };
    for tool in ["kwriteconfig6", "kwriteconfig5"] {
        let ok = Command::new(tool)
            .args(["--file", "plasmarc", "--group", "OSD", "--key", "Enabled", val])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if ok {
            break;
        }
    }
}

/// Detects whether the active X11 window is fullscreen (for Auto Gaming Mode).
/// Safely returns `false` on Wayland or if `xprop` is unavailable.
fn is_fullscreen_window_active() -> bool {
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        return false;
    }
    let Ok(out) = Command::new("xprop")
        .args(["-root", "_NET_ACTIVE_WINDOW"])
        .stderr(Stdio::null())
        .output()
    else {
        return false;
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let Some(win_id) = text.split_whitespace().last() else {
        return false;
    };
    if !win_id.starts_with("0x") || win_id == "0x0" {
        return false;
    }
    let Ok(state_out) = Command::new("xprop")
        .args(["-id", win_id, "_NET_WM_STATE"])
        .stderr(Stdio::null())
        .output()
    else {
        return false;
    };
    String::from_utf8_lossy(&state_out.stdout).contains("_NET_WM_STATE_FULLSCREEN")
}

pub fn run_osd_app() {
    install_panic_hook();
    let mut settings = load_settings();
    set_debug_logging_enabled(settings.debug_logging);
    let is_wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
    log_line(
        "Startup",
        &format!(
            "Linux v{} wayland={is_wayland} gaming={} auto_gaming={} gesture={} dir={} pos=({:?},{:?}) scale={}%",
            env!("CARGO_PKG_VERSION"),
            settings.gaming_mode,
            settings.auto_gaming_mode,
            settings.gesture_enabled,
            settings.gesture_direction.as_str(),
            settings.osd_pos_x,
            settings.osd_pos_y,
            settings.osd_scale_pct,
        ),
    );
    apply_start_at_login(settings.start_with_windows);
    apply_hide_kde_osd(settings.hide_windows_osd);
    if is_wayland {
        // Pure Wayland prevents global screen backdrop reads & pointer polling.
        settings.live_blur_mode = false;
        log_line("Wayland", "Global backdrop read and circle gesture polling unavailable on pure Wayland");
    }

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
    let audio = LinuxAudioController::new();
    let init_vol = f32::from_bits(audio.shared.latest_vol.load(Ordering::Acquire));
    let init_muted = audio.shared.latest_muted.load(Ordering::Acquire);
    let _ = engine.on_external_volume(init_vol, init_muted);

    let mut overlay = unsafe { X11Overlay::new(&settings) };
    if overlay.is_none() {
        log_line("Overlay", "X11 overlay unavailable (missing libX11 or 32-bit visual)");
    }
    let mut last_cfg_stamp = config_modified_stamp();
    let mut last_test_stamp = test_trigger_stamp();
    let mut last_auto_game_check_ms = 0u64;

    loop {
        if engine.settings.auto_gaming_mode {
            let now_ms = engine.elapsed_ms();
            if now_ms.saturating_sub(last_auto_game_check_ms) >= 1500 {
                last_auto_game_check_ms = now_ms;
                let active = is_fullscreen_window_active();
                if engine.set_auto_gaming_active(active) && engine.visible {
                    if let Some(ref mut ov) = overlay {
                        unsafe {
                            if !engine.settings.gaming_mode {
                                ov.capture_backdrop(&mut engine, true);
                            }
                            ov.present(&mut engine);
                        }
                    }
                }
            }
        }
        if let Some(ref mut ov) = overlay {
            unsafe { ov.pump_events(&mut engine, &audio); }

            // Poll X11 root pointer for circle gesture while OSD is hidden
            if !engine.visible && !ov.is_wayland && engine.settings.gesture_enabled {
                if let Some((mx, my)) = unsafe { ov.query_root_pointer() } {
                    let now_ms = engine.elapsed_ms();
                    if let Some(_dir) = gesture.push(mx, my, now_ms) {
                        log_line("Gesture", &format!("Triggered X11 circle gesture at ({mx:.0}, {my:.0})"));
                        let (show, _) = engine.show_volume(engine.last_vol.max(0.0), engine.last_muted, 1);
                        if show {
                            unsafe {
                                ov.position_at_cursor(mx, my, engine.settings.osd_scale_pct, engine.last_vol.max(0.0));
                                ov.capture_backdrop(&mut engine, true);
                                ov.present(&mut engine);
                                ov.show();
                            }
                        }
                    }
                }
            }
        }

        if audio.shared.dirty.swap(false, Ordering::AcqRel) {
            let cur_vol = f32::from_bits(audio.shared.latest_vol.load(Ordering::Acquire));
            let cur_muted = audio.shared.latest_muted.load(Ordering::Acquire);
            let was_visible = engine.visible;
            let (show, _) = engine.on_external_volume(cur_vol, cur_muted);
            if show && !was_visible {
                log_line("Audio", &format!("Show vol={cur_vol:.2} muted={cur_muted}"));
                if let Some(ref mut ov) = overlay {
                    unsafe {
                        ov.position_default_or_custom(&engine.settings);
                        ov.capture_backdrop(&mut engine, true);
                        ov.present(&mut engine);
                        ov.show();
                    }
                }
            }
        } else if !engine.visible {
            // Light backup check in case pipewire/wpctl runs without `pactl subscribe`
            audio.poll_refresh();
            let cur_vol = f32::from_bits(audio.shared.latest_vol.load(Ordering::Acquire));
            let cur_muted = audio.shared.latest_muted.load(Ordering::Acquire);
            if (cur_vol - engine.last_vol).abs() > 0.002 || cur_muted != engine.last_muted {
                let (show, _) = engine.on_external_volume(cur_vol, cur_muted);
                if show {
                    log_line("Audio", &format!("Poll show vol={cur_vol:.2} muted={cur_muted}"));
                    if let Some(ref mut ov) = overlay {
                        unsafe {
                            ov.position_default_or_custom(&engine.settings);
                            ov.capture_backdrop(&mut engine, true);
                            ov.present(&mut engine);
                            ov.show();
                        }
                    }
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
                    "Reloaded: gaming={} auto_gaming={} gesture={} dir={} pos=({:?},{:?}) scale={}%",
                    new_settings.gaming_mode,
                    new_settings.auto_gaming_mode,
                    new_settings.gesture_enabled,
                    new_settings.gesture_direction.as_str(),
                    new_settings.osd_pos_x,
                    new_settings.osd_pos_y,
                    new_settings.osd_scale_pct,
                ),
            );
            apply_start_at_login(new_settings.start_with_windows);
            apply_hide_kde_osd(new_settings.hide_windows_osd);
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
            if let Some(ref mut ov) = overlay {
                unsafe {
                    ov.position_default_or_custom(&new_settings);
                    if engine.visible {
                        ov.capture_backdrop(&mut engine, true);
                        ov.present(&mut engine);
                    }
                }
            }
        }

        let test_stamp = test_trigger_stamp();
        if test_stamp != last_test_stamp {
            last_test_stamp = test_stamp;
            let (show, _) = engine.show_volume(engine.last_vol.max(0.0), engine.last_muted, 1);
            if show {
                if let Some(ref mut ov) = overlay {
                    unsafe {
                        ov.position_default_or_custom(&engine.settings);
                        ov.capture_backdrop(&mut engine, true);
                        ov.present(&mut engine);
                        ov.show();
                    }
                }
            }
        }

        if engine.visible {
            let step = engine.step_animation(false);
            if let Some(ref mut ov) = overlay {
                unsafe {
                    if step.hide_window {
                        ov.hide();
                    } else {
                        if step.need_bg_capture {
                            ov.capture_backdrop(&mut engine, false);
                        }
                        if step.need_render {
                            ov.present(&mut engine);
                        }
                    }
                }
            } else if step.hide_window {
                engine.visible = false;
            }
            let sleep_ms = if engine.settings.gaming_mode { 33 } else { 8 };
            std::thread::sleep(Duration::from_millis(sleep_ms));
        } else {
            let sleep_ms = if !is_wayland && engine.settings.gesture_enabled { 30 } else { 60 };
            std::thread::sleep(Duration::from_millis(sleep_ms));
        }
    }
}
