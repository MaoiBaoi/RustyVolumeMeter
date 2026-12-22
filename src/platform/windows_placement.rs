use std::ffi::c_void;
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, CreateFontW, CreateSolidBrush, DeleteDC, DeleteObject,
    DrawTextW, FillRect, GetDC, ReleaseDC, SelectObject, SetBkColor, SetBkMode, SetTextColor,
    AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS,
    DT_CENTER, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, HBITMAP, HDC, HGDIOBJ, OPAQUE,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetSystemMetrics, LoadCursorW,
    RegisterClassExW, SetCursor, ShowWindow, UpdateLayeredWindow, CS_HREDRAW, CS_VREDRAW,
    IDC_ARROW, IDC_HAND, IDC_SIZEALL, IDC_SIZEWE, SM_CXSCREEN, SM_CXVIRTUALSCREEN, SM_CYSCREEN,
    SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SW_HIDE, SW_SHOWNOACTIVATE,
    ULW_ALPHA, WM_CAPTURECHANGED, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEACTIVATE,
    WM_RBUTTONUP, WM_SETCURSOR, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP, MA_NOACTIVATE,
};

use crate::core::sd_rounded_box;

const BADGE_CLASS: windows::core::PCWSTR = w!("RustyVolumeMeterPlaceBadge");
const BAR_CLASS: windows::core::PCWSTR = w!("RustyVolumeMeterPlaceBar");

pub const BADGE_W: i32 = 114;
pub const BADGE_H: i32 = 24;
pub const BAR_W: i32 = 256;
pub const BAR_H: i32 = 34;

const SLIDER_LEFT: i32 = 14;
const SLIDER_RIGHT: i32 = 146;
const SLIDER_CY: i32 = BAR_H / 2;
const SLIDER_PAD: i32 = 7;

const DONE_LEFT: i32 = 198;
const DONE_TOP: i32 = 6;
const DONE_RIGHT: i32 = BAR_W - 8;
const DONE_BOTTOM: i32 = BAR_H - 6;

const SCALE_MIN: u32 = 70;
const SCALE_MAX: u32 = 200;

struct LayeredDib {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    w: i32,
    h: i32,
}

impl LayeredDib {
    unsafe fn new(w: i32, h: i32) -> Self {
        let screen = GetDC(HWND::default());
        let dc = CreateCompatibleDC(screen);
        ReleaseDC(HWND::default(), screen);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut raw: *mut c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut raw, None, 0)
            .unwrap_or_default();
        let old = SelectObject(dc, bmp);
        Self {
            dc,
            bmp,
            old,
            bits: raw as *mut u32,
            w,
            h,
        }
    }

    unsafe fn slice_mut(&mut self) -> &mut [u32] {
        std::slice::from_raw_parts_mut(self.bits, (self.w * self.h) as usize)
    }

    unsafe fn present(&self, hwnd: HWND, x: i32, y: i32, opacity: u8) {
        let screen = GetDC(HWND::default());
        let top_pos = POINT { x, y };
        let size = SIZE {
            cx: self.w,
            cy: self.h,
        };
        let pt_src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: opacity,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let _ = UpdateLayeredWindow(
            hwnd,
            screen,
            Some(&top_pos),
            Some(&size),
            self.dc,
            Some(&pt_src),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        );
        ReleaseDC(HWND::default(), screen);
    }

    unsafe fn destroy(&mut self) {
        if !self.dc.0.is_null() {
            if !self.old.0.is_null() {
                let _ = SelectObject(self.dc, self.old);
            }
            if !self.bmp.0.is_null() {
                let _ = DeleteObject(self.bmp);
            }
            let _ = DeleteDC(self.dc);
            self.dc = HDC::default();
            self.bmp = HBITMAP::default();
            self.old = HGDIOBJ::default();
            self.bits = std::ptr::null_mut();
        }
    }
}

pub struct PlacementUi {
    badge_hwnd: HWND,
    bar_hwnd: HWND,
    badge_dib: Option<LayeredDib>,
    bar_dib: Option<LayeredDib>,
    badge_x: i32,
    badge_y: i32,
    bar_x: i32,
    bar_y: i32,
    scale_pct: u32,
    visible: bool,
    classes_registered: bool,
    slider_dragging: bool,
    done_hover: bool,
    done_pressed: bool,
}

impl Default for PlacementUi {
    fn default() -> Self {
        Self {
            badge_hwnd: HWND::default(),
            bar_hwnd: HWND::default(),
            badge_dib: None,
            bar_dib: None,
            badge_x: 0,
            badge_y: 0,
            bar_x: 0,
            bar_y: 0,
            scale_pct: 100,
            visible: false,
            classes_registered: false,
            slider_dragging: false,
            done_hover: false,
            done_pressed: false,
        }
    }
}

impl PlacementUi {
    unsafe fn ensure_created(&mut self, owner: HWND) {
        let hinst: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        if !self.classes_registered {
            let wc_badge = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(badge_wnd_proc),
                hInstance: hinst,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: BADGE_CLASS,
                ..Default::default()
            };
            RegisterClassExW(&wc_badge);

            let wc_bar = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(bar_wnd_proc),
                hInstance: hinst,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: BAR_CLASS,
                ..Default::default()
            };
            RegisterClassExW(&wc_bar);
            self.classes_registered = true;
        }

        if self.badge_hwnd.0.is_null() {
            self.badge_hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
                BADGE_CLASS,
                w!(""),
                WS_POPUP,
                0,
                0,
                BADGE_W,
                BADGE_H,
                owner,
                None,
                hinst,
                None,
            )
            .unwrap_or_default();
        }
        if self.bar_hwnd.0.is_null() {
            self.bar_hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
                BAR_CLASS,
                w!(""),
                WS_POPUP,
                0,
                0,
                BAR_W,
                BAR_H,
                owner,
                None,
                hinst,
                None,
            )
            .unwrap_or_default();
        }
        if self.badge_dib.is_none() {
            let mut dib = LayeredDib::new(BADGE_W, BADGE_H);
            if !dib.bits.is_null() {
                render_badge(dib.slice_mut());
            }
            self.badge_dib = Some(dib);
        }
        if self.bar_dib.is_none() {
            self.bar_dib = Some(LayeredDib::new(BAR_W, BAR_H));
        }
    }

    pub unsafe fn show_or_update(
        &mut self,
        owner: HWND,
        pill_left: i32,
        pill_top: i32,
        pill_w: i32,
        pill_h: i32,
        scale_pct: u32,
    ) {
        self.ensure_created(owner);
        self.scale_pct = scale_pct.clamp(SCALE_MIN, SCALE_MAX);

        let vs_left = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vs_top = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let vs_w = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(GetSystemMetrics(SM_CXSCREEN));
        let vs_h = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(GetSystemMetrics(SM_CYSCREEN));
        let vs_right = vs_left + vs_w;
        let vs_bottom = vs_top + vs_h;

        let cx = pill_left + pill_w / 2;
        let pill_bottom = pill_top + pill_h;
        let fits_below = pill_bottom + 8 + BAR_H <= vs_bottom - 4;

        let (bar_y, badge_y) = if fits_below {
            let by = pill_bottom + 8;
            let gy = if pill_top - 6 - BADGE_H >= vs_top + 4 {
                pill_top - 6 - BADGE_H
            } else {
                by + BAR_H + 6
            };
            (by, gy)
        } else {
            let by = (pill_top - 8 - BAR_H).max(vs_top + 4);
            let gy = if by - 6 - BADGE_H >= vs_top + 4 {
                by - 6 - BADGE_H
            } else {
                (pill_bottom + 6).min(vs_bottom - BADGE_H - 4)
            };
            (by, gy)
        };

        self.badge_x = (cx - BADGE_W / 2).clamp(vs_left + 4, (vs_right - BADGE_W - 4).max(vs_left + 4));
        self.badge_y = badge_y.clamp(vs_top + 4, (vs_bottom - BADGE_H - 4).max(vs_top + 4));
        self.bar_x = (cx - BAR_W / 2).clamp(vs_left + 4, (vs_right - BAR_W - 4).max(vs_left + 4));
        self.bar_y = bar_y.clamp(vs_top + 4, (vs_bottom - BAR_H - 4).max(vs_top + 4));

        if let Some(ref dib) = self.badge_dib {
            dib.present(self.badge_hwnd, self.badge_x, self.badge_y, 255);
        }
        self.redraw_bar();
        if !self.visible {
            let _ = ShowWindow(self.badge_hwnd, SW_SHOWNOACTIVATE);
            let _ = ShowWindow(self.bar_hwnd, SW_SHOWNOACTIVATE);
            self.visible = true;
        }
    }

    pub unsafe fn redraw_bar(&mut self) {
        if let Some(ref mut dib) = self.bar_dib {
            if !dib.bits.is_null() {
                render_bar(
                    dib.slice_mut(),
                    self.scale_pct,
                    self.slider_dragging,
                    self.done_hover,
                    self.done_pressed,
                );
            }
            dib.present(self.bar_hwnd, self.bar_x, self.bar_y, 255);
        }
    }

    pub unsafe fn hide(&mut self) {
        if self.visible {
            if !self.badge_hwnd.0.is_null() {
                let _ = ShowWindow(self.badge_hwnd, SW_HIDE);
            }
            if !self.bar_hwnd.0.is_null() {
                let _ = ShowWindow(self.bar_hwnd, SW_HIDE);
            }
            self.visible = false;
        }
        self.slider_dragging = false;
        self.done_hover = false;
        self.done_pressed = false;
    }

    pub unsafe fn destroy(&mut self) {
        self.hide();
        if let Some(mut d) = self.badge_dib.take() {
            d.destroy();
        }
        if let Some(mut d) = self.bar_dib.take() {
            d.destroy();
        }
        if !self.badge_hwnd.0.is_null() {
            let _ = DestroyWindow(self.badge_hwnd);
            self.badge_hwnd = HWND::default();
        }
        if !self.bar_hwnd.0.is_null() {
            let _ = DestroyWindow(self.bar_hwnd);
            self.bar_hwnd = HWND::default();
        }
    }

    pub fn slider_dragging(&self) -> bool {
        self.slider_dragging
    }

    pub fn set_slider_dragging(&mut self, v: bool) {
        self.slider_dragging = v;
    }

    pub fn set_done_state(&mut self, hover: bool, pressed: bool) -> bool {
        let changed = hover != self.done_hover || pressed != self.done_pressed;
        self.done_hover = hover;
        self.done_pressed = pressed;
        changed
    }

    pub fn done_pressed(&self) -> bool {
        self.done_pressed
    }
}

/// Draws a subtle crisp rounded accent border around the pill inside a premultiplied BGRA DIB
/// so placement/edit mode is immediately clear without harsh colors.
pub fn draw_placement_ring_premul(
    dst: &mut [u32],
    dst_w: i32,
    dst_h: i32,
    pill_left: f32,
    pill_top: f32,
    pill_w: f32,
    pill_h: f32,
) {
    let cx = pill_left + pill_w * 0.5;
    let cy = pill_top + pill_h * 0.5;
    let hw = pill_w * 0.5 + 1.0;
    let hh = pill_h * 0.5 + 1.0;
    let rad = hh;

    let min_x = (pill_left - 4.0).floor().max(0.0) as i32;
    let max_x = (pill_left + pill_w + 4.0).ceil().min((dst_w - 1) as f32) as i32;
    let min_y = (pill_top - 4.0).floor().max(0.0) as i32;
    let max_y = (pill_top + pill_h + 4.0).ceil().min((dst_h - 1) as f32) as i32;

    // Soft dashed #60A5FA accent ring (subtle, modern widget edit feel)
    const AR: f32 = 96.0;
    const AG: f32 = 165.0;
    const AB: f32 = 250.0;

    for y in min_y..=max_y {
        let ly = y as f32 + 0.5 - cy;
        let row = (y * dst_w) as usize;
        for x in min_x..=max_x {
            let lx = x as f32 + 0.5 - cx;
            let d = sd_rounded_box(lx, ly, hw, hh, rad);
            let ring = (1.0 - (d.abs() - 0.15).max(0.0) / 1.15).clamp(0.0, 1.0);
            if ring <= 0.01 {
                continue;
            }
            // Subtle dash pattern along top/bottom straight edges, solid around caps.
            let dash = if lx.abs() < hw - rad {
                if (((lx + hw) * 0.18).floor() as i32) & 1 == 0 {
                    1.0
                } else {
                    0.35
                }
            } else {
                0.95
            };
            let sa = ring * dash * 0.85;
            blend_over_premul(&mut dst[row + x as usize], AR, AG, AB, sa);
        }
    }
}

#[inline]
fn blend_over_premul(dst: &mut u32, sr: f32, sg: f32, sb: f32, sa: f32) {
    if sa <= 0.002 {
        return;
    }
    let old = *dst;
    let da = ((old >> 24) & 0xFF) as f32 / 255.0;
    let dr = ((old >> 16) & 0xFF) as f32;
    let dg = ((old >> 8) & 0xFF) as f32;
    let db = (old & 0xFF) as f32;

    let inv = 1.0 - sa;
    let oa = sa + da * inv;
    let or = sr * sa + dr * inv;
    let og = sg * sa + dg * inv;
    let ob = sb * sa + db * inv;

    let ia = (oa * 255.0).round().clamp(0.0, 255.0) as u32;
    let ir = or.round().clamp(0.0, ia as f32) as u32;
    let ig = og.round().clamp(0.0, ia as f32) as u32;
    let ib = ob.round().clamp(0.0, ia as f32) as u32;
    *dst = (ia << 24) | (ir << 16) | (ig << 8) | ib;
}

fn fill_rounded_premul(
    buf: &mut [u32],
    w: i32,
    h: i32,
    x: f32,
    y: f32,
    rw: f32,
    rh: f32,
    rad: f32,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
) {
    let cx = x + rw * 0.5;
    let cy = y + rh * 0.5;
    let hw = rw * 0.5;
    let hh = rh * 0.5;
    let min_x = (x - 1.5).floor().max(0.0) as i32;
    let max_x = (x + rw + 1.5).ceil().min((w - 1) as f32) as i32;
    let min_y = (y - 1.5).floor().max(0.0) as i32;
    let max_y = (y + rh + 1.5).ceil().min((h - 1) as f32) as i32;
    for py in min_y..=max_y {
        let ly = py as f32 + 0.5 - cy;
        let row = (py * w) as usize;
        for px in min_x..=max_x {
            let lx = px as f32 + 0.5 - cx;
            let d = sd_rounded_box(lx, ly, hw, hh, rad);
            let cov = (0.5 - d).clamp(0.0, 1.0);
            if cov > 0.002 {
                blend_over_premul(&mut buf[row + px as usize], r, g, b, cov * a);
            }
        }
    }
}

fn stroke_rounded_premul(
    buf: &mut [u32],
    w: i32,
    h: i32,
    x: f32,
    y: f32,
    rw: f32,
    rh: f32,
    rad: f32,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
) {
    let cx = x + rw * 0.5;
    let cy = y + rh * 0.5;
    let hw = rw * 0.5;
    let hh = rh * 0.5;
    let min_x = (x - 1.5).floor().max(0.0) as i32;
    let max_x = (x + rw + 1.5).ceil().min((w - 1) as f32) as i32;
    let min_y = (y - 1.5).floor().max(0.0) as i32;
    let max_y = (y + rh + 1.5).ceil().min((h - 1) as f32) as i32;
    for py in min_y..=max_y {
        let ly = py as f32 + 0.5 - cy;
        let row = (py * w) as usize;
        for px in min_x..=max_x {
            let lx = px as f32 + 0.5 - cx;
            let d = sd_rounded_box(lx, ly, hw, hh, rad);
            let cov = (1.0 - (d + 0.5).abs() / 0.85).clamp(0.0, 1.0);
            if cov > 0.002 {
                blend_over_premul(&mut buf[row + px as usize], r, g, b, cov * a);
            }
        }
    }
}

fn draw_line_premul(
    buf: &mut [u32],
    w: i32,
    h: i32,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    thickness: f32,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
) {
    let vx = x1 - x0;
    let vy = y1 - y0;
    let len2 = (vx * vx + vy * vy).max(0.001);
    let pad = thickness + 1.5;
    let min_x = (x0.min(x1) - pad).floor().max(0.0) as i32;
    let max_x = (x0.max(x1) + pad).ceil().min((w - 1) as f32) as i32;
    let min_y = (y0.min(y1) - pad).floor().max(0.0) as i32;
    let max_y = (y0.max(y1) + pad).ceil().min((h - 1) as f32) as i32;
    let half = thickness * 0.5;
    for py in min_y..=max_y {
        let fy = py as f32 + 0.5;
        let row = (py * w) as usize;
        for px in min_x..=max_x {
            let fx = px as f32 + 0.5;
            let t = (((fx - x0) * vx + (fy - y0) * vy) / len2).clamp(0.0, 1.0);
            let dx = fx - (x0 + vx * t);
            let dy = fy - (y0 + vy * t);
            let d = (dx * dx + dy * dy).sqrt() - half;
            let cov = (0.5 - d).clamp(0.0, 1.0);
            if cov > 0.002 {
                blend_over_premul(&mut buf[row + px as usize], r, g, b, cov * a);
            }
        }
    }
}

/// Renders crisp native Segoe UI text using a cached white-on-black GDI mask DIB and
/// alpha-blends it cleanly into a premultiplied ARGB destination buffer (zero per-call allocs).
pub(super) unsafe fn draw_gdi_text_premul(
    dst: &mut [u32],
    dst_w: i32,
    dst_h: i32,
    text: &str,
    rx: i32,
    ry: i32,
    rw: i32,
    rh: i32,
    font_px: i32,
    weight: i32,
    flags: u32,
    r: f32,
    g: f32,
    b: f32,
    alpha: f32,
) {
    if rw <= 0 || rh <= 0 {
        return;
    }
    struct TextCache {
        dc: HDC,
        bmp: HBITMAP,
        old_b: HGDIOBJ,
        raw: *mut u32,
        w: i32,
        h: i32,
        black_brush: windows::Win32::Graphics::Gdi::HBRUSH,
        font: windows::Win32::Graphics::Gdi::HFONT,
        font_px: i32,
        font_weight: i32,
    }
    thread_local! {
        static CACHE: std::cell::RefCell<Option<TextCache>> = const { std::cell::RefCell::new(None) };
    }

    CACHE.with(|cell| {
        let mut guard = cell.borrow_mut();
        let need_dib = match *guard {
            Some(ref c) => c.w < rw || c.h < rh || c.raw.is_null(),
            None => true,
        };
        if need_dib {
            if let Some(c) = guard.take() {
                if !c.font.0.is_null() { let _ = DeleteObject(c.font); }
                if !c.black_brush.0.is_null() { let _ = DeleteObject(c.black_brush); }
                if !c.old_b.0.is_null() { let _ = SelectObject(c.dc, c.old_b); }
                if !c.bmp.0.is_null() { let _ = DeleteObject(c.bmp); }
                if !c.dc.0.is_null() { let _ = DeleteDC(c.dc); }
            }
            let alloc_w = rw.max(128);
            let alloc_h = rh.max(48);
            let screen = GetDC(HWND::default());
            let dc = CreateCompatibleDC(screen);
            ReleaseDC(HWND::default(), screen);
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: alloc_w,
                    biHeight: -alloc_h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut raw_ptr: *mut c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut raw_ptr, None, 0)
                .unwrap_or_default();
            if bmp.0.is_null() || raw_ptr.is_null() {
                let _ = DeleteDC(dc);
                return;
            }
            let old_b = SelectObject(dc, bmp);
            let black_brush = CreateSolidBrush(COLORREF(0x00000000));
            let font = CreateFontW(
                -font_px, 0, 0, 0, weight, 0, 0, 0, 0, 0, 0, 5, 0, w!("Segoe UI"),
            );
            *guard = Some(TextCache {
                dc,
                bmp,
                old_b,
                raw: raw_ptr as *mut u32,
                w: alloc_w,
                h: alloc_h,
                black_brush,
                font,
                font_px,
                font_weight: weight,
            });
        }

        let Some(ref mut c) = *guard else { return; };
        if c.font_px != font_px || c.font_weight != weight || c.font.0.is_null() {
            if !c.font.0.is_null() {
                let _ = DeleteObject(c.font);
            }
            c.font = CreateFontW(
                -font_px, 0, 0, 0, weight, 0, 0, 0, 0, 0, 0, 5, 0, w!("Segoe UI"),
            );
            c.font_px = font_px;
            c.font_weight = weight;
        }

        let rc_full = RECT { left: 0, top: 0, right: rw, bottom: rh };
        let _ = FillRect(c.dc, &rc_full, c.black_brush);
        let old_f = SelectObject(c.dc, c.font);
        let _ = SetBkMode(c.dc, OPAQUE);
        let _ = SetBkColor(c.dc, COLORREF(0x00000000));
        let _ = SetTextColor(c.dc, COLORREF(0x00FFFFFF));
        let mut wide: Vec<u16> = text.encode_utf16().collect();
        let mut rc_text = rc_full;
        let _ = DrawTextW(
            c.dc,
            &mut wide,
            &mut rc_text,
            windows::Win32::Graphics::Gdi::DRAW_TEXT_FORMAT(flags),
        );
        let _ = SelectObject(c.dc, old_f);

        let stride = c.w as usize;
        let mask = std::slice::from_raw_parts(c.raw as *const u32, stride * c.h as usize);
        for my in 0..rh {
            let dy = ry + my;
            if dy < 0 || dy >= dst_h {
                continue;
            }
            let mrow = (my as usize) * stride;
            let drow = (dy * dst_w) as usize;
            for mx in 0..rw {
                let dx = rx + mx;
                if dx < 0 || dx >= dst_w {
                    continue;
                }
                let px = mask[mrow + mx as usize];
                if (px & 0x00FF_FFFF) == 0 {
                    continue;
                }
                let cr = ((px >> 16) & 0xFF) as f32;
                let cg = ((px >> 8) & 0xFF) as f32;
                let cb = (px & 0xFF) as f32;
                let lum = (cr * 0.299 + cg * 0.587 + cb * 0.114) / 255.0;
                if lum > 0.02 {
                    blend_over_premul(&mut dst[drow + dx as usize], r, g, b, lum * alpha);
                }
            }
        }
    });
}

unsafe fn render_badge(buf: &mut [u32]) {
    buf.fill(0);
    // Dark LiquidGlass capsule
    fill_rounded_premul(buf, BADGE_W, BADGE_H, 0.5, 0.5, (BADGE_W - 1) as f32, (BADGE_H - 1) as f32, 11.5, 22.0, 27.0, 38.0, 0.88);
    stroke_rounded_premul(buf, BADGE_W, BADGE_H, 0.5, 0.5, (BADGE_W - 1) as f32, (BADGE_H - 1) as f32, 11.5, 180.0, 205.0, 240.0, 0.36);

    // 4-way move cross icon on the left
    let icx = 16.0;
    let icy = BADGE_H as f32 * 0.5;
    let arm = 5.5;
    let tip = 2.1;
    let (ir, ig, ib, ia) = (120.0, 180.0, 255.0, 0.96);
    draw_line_premul(buf, BADGE_W, BADGE_H, icx - arm, icy, icx + arm, icy, 1.3, ir, ig, ib, ia);
    draw_line_premul(buf, BADGE_W, BADGE_H, icx, icy - arm, icx, icy + arm, 1.3, ir, ig, ib, ia);
    // Left / right arrowheads
    draw_line_premul(buf, BADGE_W, BADGE_H, icx - arm, icy, icx - arm + tip, icy - tip, 1.2, ir, ig, ib, ia);
    draw_line_premul(buf, BADGE_W, BADGE_H, icx - arm, icy, icx - arm + tip, icy + tip, 1.2, ir, ig, ib, ia);
    draw_line_premul(buf, BADGE_W, BADGE_H, icx + arm, icy, icx + arm - tip, icy - tip, 1.2, ir, ig, ib, ia);
    draw_line_premul(buf, BADGE_W, BADGE_H, icx + arm, icy, icx + arm - tip, icy + tip, 1.2, ir, ig, ib, ia);
    // Up / down arrowheads
    draw_line_premul(buf, BADGE_W, BADGE_H, icx, icy - arm, icx - tip, icy - arm + tip, 1.2, ir, ig, ib, ia);
    draw_line_premul(buf, BADGE_W, BADGE_H, icx, icy - arm, icx + tip, icy - arm + tip, 1.2, ir, ig, ib, ia);
    draw_line_premul(buf, BADGE_W, BADGE_H, icx, icy + arm, icx - tip, icy + arm - tip, 1.2, ir, ig, ib, ia);
    draw_line_premul(buf, BADGE_W, BADGE_H, icx, icy + arm, icx + tip, icy + arm - tip, 1.2, ir, ig, ib, ia);

    draw_gdi_text_premul(
        buf,
        BADGE_W,
        BADGE_H,
        "Drag to move",
        26,
        0,
        BADGE_W - 32,
        BADGE_H,
        12,
        600,
        (DT_CENTER | DT_VCENTER | DT_SINGLELINE).0,
        242.0,
        246.0,
        252.0,
        0.96,
    );
}

unsafe fn render_bar(
    buf: &mut [u32],
    scale_pct: u32,
    slider_dragging: bool,
    done_hover: bool,
    done_pressed: bool,
) {
    buf.fill(0);
    // Dark LiquidGlass capsule
    fill_rounded_premul(buf, BAR_W, BAR_H, 0.5, 0.5, (BAR_W - 1) as f32, (BAR_H - 1) as f32, 16.5, 22.0, 27.0, 38.0, 0.90);
    stroke_rounded_premul(buf, BAR_W, BAR_H, 0.5, 0.5, (BAR_W - 1) as f32, (BAR_H - 1) as f32, 16.5, 190.0, 210.0, 240.0, 0.34);

    // Size slider track
    let left = (SLIDER_LEFT + SLIDER_PAD) as f32;
    let right = (SLIDER_RIGHT - SLIDER_PAD) as f32;
    let span = (right - left).max(1.0);
    let cy = SLIDER_CY as f32;
    let clamped = scale_pct.clamp(SCALE_MIN, SCALE_MAX);
    let t = (clamped - SCALE_MIN) as f32 / (SCALE_MAX - SCALE_MIN) as f32;
    let thumb_cx = left + t * span;

    fill_rounded_premul(buf, BAR_W, BAR_H, left, cy - 2.5, span, 5.0, 2.5, 255.0, 255.0, 255.0, 0.22);
    if thumb_cx > left + 1.0 {
        fill_rounded_premul(
            buf,
            BAR_W,
            BAR_H,
            left,
            cy - 2.5,
            (thumb_cx - left).max(5.0),
            5.0,
            2.5,
            59.0,
            130.0,
            246.0,
            0.96,
        );
    }
    // Crisp capsule thumb
    let (tw, th) = if slider_dragging { (15.0, 15.0) } else { (13.0, 13.0) };
    fill_rounded_premul(
        buf,
        BAR_W,
        BAR_H,
        thumb_cx - tw * 0.5,
        cy - th * 0.5,
        tw,
        th,
        th * 0.5,
        255.0,
        255.0,
        255.0,
        0.98,
    );
    stroke_rounded_premul(
        buf,
        BAR_W,
        BAR_H,
        thumb_cx - tw * 0.5,
        cy - th * 0.5,
        tw,
        th,
        th * 0.5,
        59.0,
        130.0,
        246.0,
        if slider_dragging { 0.95 } else { 0.55 },
    );

    // Live percentage label
    let pct_str = format!("{clamped}%");
    draw_gdi_text_premul(
        buf,
        BAR_W,
        BAR_H,
        &pct_str,
        SLIDER_RIGHT + 2,
        0,
        DONE_LEFT - SLIDER_RIGHT - 8,
        BAR_H,
        12,
        600,
        (DT_RIGHT | DT_VCENTER | DT_SINGLELINE).0,
        236.0,
        241.0,
        248.0,
        0.96,
    );

    // Done button
    let (br, bg, bb) = if done_pressed {
        (37.0, 99.0, 235.0)
    } else if done_hover {
        (82.0, 148.0, 250.0)
    } else {
        (59.0, 130.0, 246.0)
    };
    fill_rounded_premul(
        buf,
        BAR_W,
        BAR_H,
        DONE_LEFT as f32,
        DONE_TOP as f32,
        (DONE_RIGHT - DONE_LEFT) as f32,
        (DONE_BOTTOM - DONE_TOP) as f32,
        11.0,
        br,
        bg,
        bb,
        0.96,
    );
    draw_gdi_text_premul(
        buf,
        BAR_W,
        BAR_H,
        "Done",
        DONE_LEFT,
        DONE_TOP,
        DONE_RIGHT - DONE_LEFT,
        DONE_BOTTOM - DONE_TOP,
        12,
        600,
        (DT_CENTER | DT_VCENTER | DT_SINGLELINE).0,
        255.0,
        255.0,
        255.0,
        1.0,
    );
}

fn in_slider(x: i32, y: i32) -> bool {
    x >= SLIDER_LEFT - 4 && x <= SLIDER_RIGHT + 4 && y >= 0 && y <= BAR_H
}

fn in_done(x: i32, y: i32) -> bool {
    x >= DONE_LEFT && x <= DONE_RIGHT && y >= DONE_TOP && y <= DONE_BOTTOM
}

fn scale_for_x(x: i32) -> u32 {
    let left = (SLIDER_LEFT + SLIDER_PAD) as f32;
    let right = (SLIDER_RIGHT - SLIDER_PAD) as f32;
    let t = ((x as f32 - left) / (right - left).max(1.0)).clamp(0.0, 1.0);
    (SCALE_MIN as f32 + t * (SCALE_MAX - SCALE_MIN) as f32).round() as u32
}

unsafe extern "system" fn badge_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_SETCURSOR => {
            if (lparam.0 & 0xFFFF) == 1 {
                let _ = SetCursor(LoadCursorW(None, IDC_SIZEALL).unwrap_or_default());
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_LBUTTONDOWN => {
            super::windows::on_placement_badge_drag_start();
            let _ = SetCapture(hwnd);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            super::windows::on_placement_badge_drag_move();
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            super::windows::on_placement_badge_drag_end();
            let _ = ReleaseCapture();
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            super::windows::on_placement_badge_right_click();
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            super::windows::on_placement_badge_capture_lost();
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn bar_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_SETCURSOR => {
            if (lparam.0 & 0xFFFF) == 1 {
                let mut pt = POINT::default();
                let _ = windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt);
                let mut rect = RECT::default();
                let _ = windows::Win32::UI::WindowsAndMessaging::GetWindowRect(hwnd, &mut rect);
                let lx = pt.x - rect.left;
                let ly = pt.y - rect.top;
                let cur = if in_done(lx, ly) {
                    IDC_HAND
                } else if in_slider(lx, ly) {
                    IDC_SIZEWE
                } else {
                    IDC_ARROW
                };
                let _ = SetCursor(LoadCursorW(None, cur).unwrap_or_default());
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            if in_slider(x, y) {
                let pct = scale_for_x(x);
                super::windows::on_placement_bar_slider_start(pct);
                let _ = SetCapture(hwnd);
                return LRESULT(0);
            }
            if in_done(x, y) {
                super::windows::on_placement_bar_done_pressed(true);
                let _ = SetCapture(hwnd);
                return LRESULT(0);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            super::windows::on_placement_bar_move(x, y, scale_for_x(x), in_done(x, y));
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let released_done = in_done(x, y);
            // Process release BEFORE ReleaseCapture() because ReleaseCapture synchronously
            // dispatches WM_CAPTURECHANGED, which clears slider_dragging / done_pressed.
            super::windows::on_placement_bar_up(released_done);
            let _ = ReleaseCapture();
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            super::windows::on_placement_bar_capture_lost();
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
