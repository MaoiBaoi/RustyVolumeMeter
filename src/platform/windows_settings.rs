use std::cell::RefCell;
use std::ffi::c_void;
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWINDOWATTRIBUTE};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreatePen, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint,
    FillRect, InvalidateRect, LineTo, MoveToEx, RoundRect, SelectObject, SetBkColor, SetBkMode,
    SetTextColor, DT_CENTER, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, HBRUSH, HDC, HFONT, HPEN,
    PAINTSTRUCT, PS_SOLID, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{
    InitCommonControlsEx, DRAWITEMSTRUCT, ICC_STANDARD_CLASSES, INITCOMMONCONTROLSEX, ODS_SELECTED,
};
use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, GetSystemMetrics,
    GetWindowTextW, KillTimer, LoadCursorW, LoadIconW, LoadImageW, PostQuitMessage,
    RegisterClassExW, SendMessageW, SetTimer, SetWindowTextW, ShowWindow, TranslateMessage,
    BN_CLICKED, BS_GROUPBOX, BS_OWNERDRAW, CS_HREDRAW, CS_VREDRAW, ES_NUMBER, HICON, HMENU,
    ICON_BIG, ICON_SMALL, IDC_ARROW, IDI_APPLICATION, IMAGE_ICON, LR_DEFAULTCOLOR, MSG, SM_CXICON,
    SM_CXSCREEN, SM_CXSMICON, SM_CYICON, SM_CYSCREEN, SM_CYSMICON, SW_SHOW, WM_ACTIVATE,
    WM_COMMAND, WM_CREATE, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DESTROY, WM_DRAWITEM, WM_PAINT,
    WM_SETFONT, WM_SETICON, WM_TIMER, WNDCLASSEXW, WS_BORDER, WS_CAPTION, WS_CHILD,
    WS_EX_CONTROLPARENT, WS_GROUP, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU, WS_TABSTOP,
    WS_VISIBLE,
};

use crate::config::{config_dir, load_settings, save_settings, AppSettings, GestureDirection};
use super::windows::apply_start_with_windows;
use super::{
    is_osd_placement_active, notify_osd_settings_changed, quit_osd, toggle_osd_placement,
    trigger_osd_test,
};

const WIN_W: i32 = 456;
const WIN_H: i32 = 812;
const TIMER_SYNC_PLACE_ID: usize = 901;

// BGR COLORREF palette matching the dark LiquidGlass OSD
const CLR_BG: COLORREF = COLORREF(0x001D1512);           // #12151D
const CLR_CARD: COLORREF = COLORREF(0x00291E1A);         // #1A1E29
const CLR_CARD_BORDER: COLORREF = COLORREF(0x0047332B);  // #2B3347
const CLR_EDIT_BG: COLORREF = COLORREF(0x00382822);      // #222838
const CLR_BTN_BG: COLORREF = COLORREF(0x003A2A23);       // #232A3A
const CLR_BTN_PRESSED: COLORREF = COLORREF(0x004E3A30);  // #303A4E
const CLR_BTN_BORDER: COLORREF = COLORREF(0x00594035);   // #354059
const CLR_ACCENT: COLORREF = COLORREF(0x00F6823B);       // #3B82F6
const CLR_ACCENT_PRESSED: COLORREF = COLORREF(0x00EB6325); // #2563EB
const CLR_TEXT: COLORREF = COLORREF(0x00F8F1EC);         // #ECF1F8
const CLR_MUTED: COLORREF = COLORREF(0x00B0988C);        // #8C98B0
const CLR_CHECK_BORDER: COLORREF = COLORREF(0x006F5547); // #47556F
const CLR_WHITE: COLORREF = COLORREF(0x00FFFFFF);

const ID_CHK_CPU: usize = 101;
const ID_CHK_GPU: usize = 102;
const ID_CHK_NO_REFRACT: usize = 103;
const ID_CHK_GAMING: usize = 104;
const ID_BTN_TEST: usize = 105;
const ID_BTN_RESET: usize = 106;
const ID_BTN_CLOSE: usize = 107;
const ID_LBL_STATUS: usize = 108;
const ID_EDT_GESTURE_MIN: usize = 109;
const ID_EDT_GESTURE_MAX: usize = 110;
const ID_EDT_GESTURE_SPEED: usize = 111;
const ID_BTN_APPLY_GESTURE: usize = 112;
const ID_CHK_GESTURE_ENABLED: usize = 113;
const ID_CHK_GESTURE_GAMING: usize = 114;
const ID_CHK_GESTURE_STRICT: usize = 115;
const ID_EDT_TURNS_MIN: usize = 116;
const ID_EDT_TURNS_MAX: usize = 117;
const ID_CHK_DIR_BOTH: usize = 118;
const ID_CHK_DIR_LEFT: usize = 119;
const ID_CHK_DIR_RIGHT: usize = 120;
const ID_CHK_AUTOSTART: usize = 121;
const ID_CHK_HIDE_WIN_OSD: usize = 122;
const ID_CHK_AUTO_GAMING: usize = 123;
const ID_CHK_HIDE_TRAY: usize = 124;
const ID_CHK_DEBUG_LOG: usize = 125;
const ID_BTN_OPEN_LOGS: usize = 126;
const ID_BTN_QUIT_OSD: usize = 127;
const ID_CHK_PLACE_MODE: usize = 128;
const ID_BTN_RESET_POS: usize = 129;

struct SettingsUi {
    chk_cpu: HWND,
    chk_gpu: HWND,
    chk_no_refract: HWND,
    chk_gaming: HWND,
    chk_auto_gaming: HWND,
    chk_autostart: HWND,
    chk_hide_win_osd: HWND,
    chk_hide_tray: HWND,
    chk_debug_log: HWND,
    chk_place_mode: HWND,
    place_active: bool,
    chk_gesture_enabled: HWND,
    chk_gesture_gaming: HWND,
    chk_gesture_strict: HWND,
    chk_dir_both: HWND,
    chk_dir_left: HWND,
    chk_dir_right: HWND,
    edt_turns_min: HWND,
    edt_turns_max: HWND,
    edt_gesture_min: HWND,
    edt_gesture_max: HWND,
    edt_gesture_speed: HWND,
    lbl_status: HWND,
    lbl_subtitle: HWND,
    lbl_card1_desc: HWND,
    lbl_card2_desc: HWND,
    lbl_place_desc: HWND,
    lbl_card3_h1: HWND,
    lbl_card3_h2: HWND,
    font_title: HFONT,
    font_bold: HFONT,
    font_body: HFONT,
    font_muted: HFONT,
    bg_brush: HBRUSH,
    card_brush: HBRUSH,
    edit_brush: HBRUSH,
    settings: AppSettings,
}

thread_local! {
    static UI: RefCell<Option<SettingsUi>> = const { RefCell::new(None) };
}

unsafe fn make_font(pt_height: i32, weight: i32) -> HFONT {
    CreateFontW(
        pt_height, 0, 0, 0, weight, 0, 0, 0, 0, 0, 0, 5, 0, w!("Segoe UI"),
    )
}

#[allow(clippy::too_many_arguments)]
unsafe fn create_ctrl(
    parent: HWND,
    hinst: HINSTANCE,
    class_name: windows::core::PCWSTR,
    text: windows::core::PCWSTR,
    style: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    id: usize,
    font: HFONT,
) -> HWND {
    let ctrl = CreateWindowExW(
        Default::default(),
        class_name,
        text,
        windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | style),
        x, y, w, h, parent,
        HMENU(id as *mut _),
        hinst, None,
    )
    .unwrap_or_default();
    let _ = SendMessageW(ctrl, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
    ctrl
}

unsafe fn set_u32_text(hwnd: HWND, val: u32) {
    let s = windows::core::HSTRING::from(val.to_string());
    let _ = SetWindowTextW(hwnd, &s);
}

unsafe fn read_u32_text(hwnd: HWND, fallback: u32, min: u32, max: u32) -> u32 {
    let mut buf = [0u16; 32];
    let len = GetWindowTextW(hwnd, &mut buf) as usize;
    if len == 0 {
        return fallback;
    }
    let s = String::from_utf16_lossy(&buf[..len]);
    s.trim()
        .parse::<u32>()
        .map(|n| n.clamp(min, max))
        .unwrap_or(fallback)
}

unsafe fn draw_rounded_rect(
    hdc: HDC,
    rc: &RECT,
    radius: i32,
    fill_color: COLORREF,
    border_color: COLORREF,
) {
    let brush = CreateSolidBrush(fill_color);
    let pen = CreatePen(PS_SOLID, 1, border_color);
    let old_b = SelectObject(hdc, brush);
    let old_p = SelectObject(hdc, pen);
    let _ = RoundRect(hdc, rc.left, rc.top, rc.right, rc.bottom, radius, radius);
    let _ = SelectObject(hdc, old_b);
    let _ = SelectObject(hdc, old_p);
    let _ = DeleteObject(brush);
    let _ = DeleteObject(pen);
}

unsafe fn draw_owner_checkbox(dis: &DRAWITEMSTRUCT, label: &str, checked: bool, font: HFONT) {
    let hdc = dis.hDC;
    let bg_brush = CreateSolidBrush(CLR_CARD);
    let _ = FillRect(hdc, &dis.rcItem, bg_brush);
    let _ = DeleteObject(bg_brush);

    let box_sz = 15;
    let cy = (dis.rcItem.top + dis.rcItem.bottom) / 2;
    let box_rc = RECT {
        left: dis.rcItem.left + 1,
        top: cy - box_sz / 2,
        right: dis.rcItem.left + 1 + box_sz,
        bottom: cy - box_sz / 2 + box_sz,
    };
    if checked {
        let fill = if (dis.itemState.0 & ODS_SELECTED.0) != 0 {
            CLR_ACCENT_PRESSED
        } else {
            CLR_ACCENT
        };
        draw_rounded_rect(hdc, &box_rc, 5, fill, fill);
        let pen: HPEN = CreatePen(PS_SOLID, 2, CLR_WHITE);
        let old_p = SelectObject(hdc, pen);
        let _ = MoveToEx(hdc, box_rc.left + 3, box_rc.top + 8, None);
        let _ = LineTo(hdc, box_rc.left + 6, box_rc.top + 11);
        let _ = LineTo(hdc, box_rc.left + 12, box_rc.top + 4);
        let _ = SelectObject(hdc, old_p);
        let _ = DeleteObject(pen);
    } else {
        let fill = if (dis.itemState.0 & ODS_SELECTED.0) != 0 {
            CLR_BTN_PRESSED
        } else {
            CLR_EDIT_BG
        };
        draw_rounded_rect(hdc, &box_rc, 5, fill, CLR_CHECK_BORDER);
    }

    let mut text_rc = RECT {
        left: box_rc.right + 9,
        top: dis.rcItem.top,
        right: dis.rcItem.right,
        bottom: dis.rcItem.bottom,
    };
    let _ = SetBkMode(hdc, TRANSPARENT);
    let _ = SetTextColor(hdc, CLR_TEXT);
    let old_f = SelectObject(hdc, font);
    let mut wide: Vec<u16> = label.encode_utf16().collect();
    let _ = DrawTextW(hdc, &mut wide, &mut text_rc, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
    let _ = SelectObject(hdc, old_f);
}

unsafe fn draw_owner_button(dis: &DRAWITEMSTRUCT, label: &str, primary: bool, on_card: bool, font: HFONT) {
    let hdc = dis.hDC;
    let outer_bg = CreateSolidBrush(if on_card { CLR_CARD } else { CLR_BG });
    let _ = FillRect(hdc, &dis.rcItem, outer_bg);
    let _ = DeleteObject(outer_bg);

    let pressed = (dis.itemState.0 & ODS_SELECTED.0) != 0;
    let (fill, border) = if primary {
        let c = if pressed { CLR_ACCENT_PRESSED } else { CLR_ACCENT };
        (c, c)
    } else if pressed {
        (CLR_BTN_PRESSED, CLR_ACCENT)
    } else {
        (CLR_BTN_BG, CLR_BTN_BORDER)
    };
    draw_rounded_rect(hdc, &dis.rcItem, 8, fill, border);

    let mut rc = dis.rcItem;
    let _ = SetBkMode(hdc, TRANSPARENT);
    let _ = SetTextColor(hdc, if primary { CLR_WHITE } else { CLR_TEXT });
    let old_f = SelectObject(hdc, font);
    let mut wide: Vec<u16> = label.encode_utf16().collect();
    let _ = DrawTextW(hdc, &mut wide, &mut rc, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
    let _ = SelectObject(hdc, old_f);
}

unsafe fn refresh_place_checkbox(ui: &mut SettingsUi) {
    let active = is_osd_placement_active();
    if active != ui.place_active {
        let was_active = ui.place_active;
        ui.place_active = active;
        let _ = InvalidateRect(ui.chk_place_mode, None, false);
        if was_active && !active {
            let disk = load_settings();
            ui.settings.osd_pos_x = disk.osd_pos_x;
            ui.settings.osd_pos_y = disk.osd_pos_y;
            ui.settings.osd_scale_pct = disk.osd_scale_pct;
            let _ = SetWindowTextW(ui.lbl_status, w!("Saved OSD position and size."));
        }
    }
}

unsafe fn sync_controls_and_apply(
    ui: &mut SettingsUi,
    message_prefix: &str,
    keep_local_pos_and_scale: bool,
) {
    if !keep_local_pos_and_scale {
        // Never clobber coordinates or size edited via the floating placement bar.
        let disk = load_settings();
        ui.settings.osd_pos_x = disk.osd_pos_x;
        ui.settings.osd_pos_y = disk.osd_pos_y;
        ui.settings.osd_scale_pct = disk.osd_scale_pct;
    }

    set_u32_text(ui.edt_turns_min, ui.settings.gesture_min_turns);
    set_u32_text(
        ui.edt_turns_max,
        if ui.settings.gesture_strict_turns {
            ui.settings.gesture_min_turns
        } else {
            ui.settings.gesture_max_turns
        },
    );
    let _ = EnableWindow(ui.edt_turns_max, !ui.settings.gesture_strict_turns);
    set_u32_text(ui.edt_gesture_min, ui.settings.gesture_min_size_px);
    set_u32_text(ui.edt_gesture_max, ui.settings.gesture_max_size_px);
    set_u32_text(ui.edt_gesture_speed, ui.settings.gesture_min_speed_px_s);

    for h in [
        ui.chk_cpu,
        ui.chk_gpu,
        ui.chk_no_refract,
        ui.chk_gaming,
        ui.chk_auto_gaming,
        ui.chk_autostart,
        ui.chk_hide_win_osd,
        ui.chk_hide_tray,
        ui.chk_debug_log,
        ui.chk_place_mode,
        ui.chk_gesture_enabled,
        ui.chk_gesture_gaming,
        ui.chk_gesture_strict,
        ui.chk_dir_both,
        ui.chk_dir_left,
        ui.chk_dir_right,
    ] {
        let _ = InvalidateRect(h, None, false);
    }

    save_settings(&ui.settings);
    apply_start_with_windows(ui.settings.start_with_windows);
    let running = notify_osd_settings_changed();
    let status = if running {
        format!("{message_prefix} (applied live to RustyVolumeMeter)")
    } else {
        format!("{message_prefix} (RustyVolumeMeter is not currently running)")
    };
    let status_w = windows::core::HSTRING::from(status.as_str());
    let _ = SetWindowTextW(ui.lbl_status, &status_w);
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CREATE => {
            let hinst: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
            let font_title = make_font(-19, 600);
            let font_bold = make_font(-13, 600);
            let font_body = make_font(-13, 400);
            let font_muted = make_font(-11, 400);
            let bg_brush = CreateSolidBrush(CLR_BG);
            let card_brush = CreateSolidBrush(CLR_CARD);
            let edit_brush = CreateSolidBrush(CLR_EDIT_BG);

            create_ctrl(hwnd, hinst, w!("STATIC"), w!("RustyVolumeMeter Settings"), 0, 20, 12, 400, 24, 0, font_title);
            let lbl_subtitle = create_ctrl(hwnd, hinst, w!("STATIC"), w!("Customize rendering, OSD position & size, and circle gesture."), 0, 20, 38, 410, 16, 0, font_muted);

            // Card 1: Compute Backend (y = 60..152)
            create_ctrl(hwnd, hinst, w!("STATIC"), w!("Compute Backend"), 0, 32, 68, 200, 18, 0, font_bold);
            let chk_cpu = create_ctrl(hwnd, hinst, w!("BUTTON"), w!("Calculate on CPU (Default)"), BS_OWNERDRAW as u32 | WS_TABSTOP.0 | WS_GROUP.0, 32, 86, 376, 22, ID_CHK_CPU, font_body);
            let lbl_card1_desc = create_ctrl(hwnd, hinst, w!("STATIC"), w!("Ultra-low memory, zero GPU/VRAM overhead, 0% idle CPU."), 0x0080, 56, 108, 356, 16, 0, font_muted);
            let chk_gpu = create_ctrl(hwnd, hinst, w!("BUTTON"), w!("Calculate on GPU (Direct3D 11 Shader)"), BS_OWNERDRAW as u32 | WS_TABSTOP.0, 32, 126, 376, 22, ID_CHK_GPU, font_body);

            // Card 2: Effects & Performance (y = 160..388)
            create_ctrl(hwnd, hinst, w!("STATIC"), w!("Effects && Performance"), 0, 32, 168, 220, 18, 0, font_bold);
            let chk_no_refract = create_ctrl(hwnd, hinst, w!("BUTTON"), w!("Remove edge refraction effect"), BS_OWNERDRAW as u32 | WS_TABSTOP.0, 32, 188, 376, 22, ID_CHK_NO_REFRACT, font_body);
            let chk_gaming = create_ctrl(hwnd, hinst, w!("BUTTON"), w!("Ultra Lightweight / Gaming Mode"), BS_OWNERDRAW as u32 | WS_TABSTOP.0, 32, 213, 376, 22, ID_CHK_GAMING, font_body);
            let lbl_card2_desc = create_ctrl(hwnd, hinst, w!("STATIC"), w!("Disables blur, capture, caustics & 3D tilt for lowest overhead."), 0x0080, 56, 235, 356, 16, 0, font_muted);
            let chk_auto_gaming = create_ctrl(hwnd, hinst, w!("BUTTON"), w!("Auto Gaming Mode (detect fullscreen)"), BS_OWNERDRAW as u32 | WS_TABSTOP.0, 32, 255, 376, 22, ID_CHK_AUTO_GAMING, font_body);
            let chk_autostart = create_ctrl(hwnd, hinst, w!("BUTTON"), w!("Start with Windows"), BS_OWNERDRAW as u32 | WS_TABSTOP.0, 32, 280, 376, 22, ID_CHK_AUTOSTART, font_body);
            let chk_hide_win_osd = create_ctrl(hwnd, hinst, w!("BUTTON"), w!("Hide Windows volume OSD (Win10/11)"), BS_OWNERDRAW as u32 | WS_TABSTOP.0, 32, 305, 376, 22, ID_CHK_HIDE_WIN_OSD, font_body);
            let chk_hide_tray = create_ctrl(hwnd, hinst, w!("BUTTON"), w!("Run without tray icon"), BS_OWNERDRAW as u32 | WS_TABSTOP.0, 32, 330, 376, 22, ID_CHK_HIDE_TRAY, font_body);
            let chk_debug_log = create_ctrl(hwnd, hinst, w!("BUTTON"), w!("Enable debug logging (debug.log)"), BS_OWNERDRAW as u32 | WS_TABSTOP.0, 32, 356, 268, 22, ID_CHK_DEBUG_LOG, font_body);
            create_ctrl(hwnd, hinst, w!("BUTTON"), w!("Open Logs"), BS_OWNERDRAW as u32 | WS_TABSTOP.0, 316, 354, 92, 24, ID_BTN_OPEN_LOGS, font_body);

            // Card 3: Position & Size (y = 396..468)
            create_ctrl(hwnd, hinst, w!("STATIC"), w!("Position && Size (volume keys only)"), 0, 32, 404, 340, 18, 0, font_bold);
            let chk_place_mode = create_ctrl(hwnd, hinst, w!("BUTTON"), w!("Edit position && size"), BS_OWNERDRAW as u32 | WS_TABSTOP.0, 32, 424, 240, 22, ID_CHK_PLACE_MODE, font_body);
            create_ctrl(hwnd, hinst, w!("BUTTON"), w!("Reset"), BS_OWNERDRAW as u32 | WS_TABSTOP.0, 316, 422, 92, 24, ID_BTN_RESET_POS, font_body);
            let lbl_place_desc = create_ctrl(hwnd, hinst, w!("STATIC"), w!("Pins the pill on screen with drag-to-move and a live size slider below it."), 0, 56, 446, 354, 16, 0, font_muted);

            // Card 4: Circle Gesture (Beta) (y = 476..698)
            create_ctrl(hwnd, hinst, w!("STATIC"), w!("Circle Gesture (Beta)"), 0, 32, 484, 220, 18, 0, font_bold);
            let chk_gesture_enabled = create_ctrl(hwnd, hinst, w!("BUTTON"), w!("Enable circle mouse gesture"), BS_OWNERDRAW as u32 | WS_TABSTOP.0, 32, 504, 260, 22, ID_CHK_GESTURE_ENABLED, font_body);
            let chk_gesture_gaming = create_ctrl(hwnd, hinst, w!("BUTTON"), w!("Active while gaming (fullscreen)"), BS_OWNERDRAW as u32 | WS_TABSTOP.0, 32, 528, 290, 22, ID_CHK_GESTURE_GAMING, font_body);

            create_ctrl(hwnd, hinst, w!("STATIC"), w!("Direction:"), 0, 32, 556, 72, 20, 0, font_body);
            let chk_dir_both = create_ctrl(hwnd, hinst, w!("BUTTON"), w!("Left / Right"), BS_OWNERDRAW as u32 | WS_TABSTOP.0, 108, 554, 104, 22, ID_CHK_DIR_BOTH, font_body);
            let chk_dir_left = create_ctrl(hwnd, hinst, w!("BUTTON"), w!("Only Left"), BS_OWNERDRAW as u32 | WS_TABSTOP.0, 218, 554, 88, 22, ID_CHK_DIR_LEFT, font_body);
            let chk_dir_right = create_ctrl(hwnd, hinst, w!("BUTTON"), w!("Only Right"), BS_OWNERDRAW as u32 | WS_TABSTOP.0, 312, 554, 98, 22, ID_CHK_DIR_RIGHT, font_body);

            create_ctrl(hwnd, hinst, w!("STATIC"), w!("Turns (1-10) min:"), 0, 32, 584, 108, 20, 0, font_body);
            let edt_turns_min = create_ctrl(hwnd, hinst, w!("EDIT"), w!("2"), WS_BORDER.0 | WS_TABSTOP.0 | ES_NUMBER as u32, 142, 582, 42, 22, ID_EDT_TURNS_MIN, font_body);
            create_ctrl(hwnd, hinst, w!("STATIC"), w!("max:"), 0, 192, 584, 34, 20, 0, font_body);
            let edt_turns_max = create_ctrl(hwnd, hinst, w!("EDIT"), w!("3"), WS_BORDER.0 | WS_TABSTOP.0 | ES_NUMBER as u32, 226, 582, 42, 22, ID_EDT_TURNS_MAX, font_body);
            let chk_gesture_strict = create_ctrl(hwnd, hinst, w!("BUTTON"), w!("Strict (min only)"), BS_OWNERDRAW as u32 | WS_TABSTOP.0, 278, 582, 134, 22, ID_CHK_GESTURE_STRICT, font_body);

            create_ctrl(hwnd, hinst, w!("STATIC"), w!("Min circle size (px):"), 0, 32, 612, 150, 20, 0, font_body);
            let edt_gesture_min = create_ctrl(hwnd, hinst, w!("EDIT"), w!("42"), WS_BORDER.0 | WS_TABSTOP.0 | ES_NUMBER as u32, 190, 610, 68, 22, ID_EDT_GESTURE_MIN, font_body);
            let lbl_card3_h1 = create_ctrl(hwnd, hinst, w!("STATIC"), w!("(20-300, smaller ignored)"), 0, 266, 613, 148, 18, 0, font_muted);

            create_ctrl(hwnd, hinst, w!("STATIC"), w!("Max circle size (px):"), 0, 32, 640, 150, 20, 0, font_body);
            let edt_gesture_max = create_ctrl(hwnd, hinst, w!("EDIT"), w!("520"), WS_BORDER.0 | WS_TABSTOP.0 | ES_NUMBER as u32, 190, 638, 68, 22, ID_EDT_GESTURE_MAX, font_body);
            let lbl_card3_h2 = create_ctrl(hwnd, hinst, w!("STATIC"), w!("(80-1200, larger ignored)"), 0, 266, 641, 148, 18, 0, font_muted);

            create_ctrl(hwnd, hinst, w!("STATIC"), w!("Min speed (px/s):"), 0, 32, 668, 150, 20, 0, font_body);
            let edt_gesture_speed = create_ctrl(hwnd, hinst, w!("EDIT"), w!("220"), WS_BORDER.0 | WS_TABSTOP.0 | ES_NUMBER as u32, 190, 666, 68, 22, ID_EDT_GESTURE_SPEED, font_body);
            create_ctrl(hwnd, hinst, w!("BUTTON"), w!("Apply"), BS_OWNERDRAW as u32 | WS_TABSTOP.0, 268, 664, 74, 25, ID_BTN_APPLY_GESTURE, font_body);

            let lbl_status = create_ctrl(hwnd, hinst, w!("STATIC"), w!("Ready."), 0, 20, 708, 402, 18, ID_LBL_STATUS, font_muted);
            create_ctrl(hwnd, hinst, w!("BUTTON"), w!("Test OSD"), BS_OWNERDRAW as u32 | WS_TABSTOP.0, 18, 730, 88, 30, ID_BTN_TEST, font_body);
            create_ctrl(hwnd, hinst, w!("BUTTON"), w!("Reset Defaults"), BS_OWNERDRAW as u32 | WS_TABSTOP.0, 114, 730, 108, 30, ID_BTN_RESET, font_body);
            create_ctrl(hwnd, hinst, w!("BUTTON"), w!("Quit OSD"), BS_OWNERDRAW as u32 | WS_TABSTOP.0, 230, 730, 88, 30, ID_BTN_QUIT_OSD, font_body);
            create_ctrl(hwnd, hinst, w!("BUTTON"), w!("Close"), BS_OWNERDRAW as u32 | WS_TABSTOP.0, 326, 730, 96, 30, ID_BTN_CLOSE, font_body);

            let _ = BS_GROUPBOX;

            let settings = load_settings();
            let place_active = is_osd_placement_active();
            let mut ui = SettingsUi {
                chk_cpu, chk_gpu, chk_no_refract, chk_gaming, chk_auto_gaming, chk_autostart,
                chk_hide_win_osd, chk_hide_tray, chk_debug_log,
                chk_place_mode, place_active,
                chk_gesture_enabled, chk_gesture_gaming, chk_gesture_strict,
                chk_dir_both, chk_dir_left, chk_dir_right,
                edt_turns_min, edt_turns_max,
                edt_gesture_min, edt_gesture_max, edt_gesture_speed,
                lbl_status, lbl_subtitle, lbl_card1_desc, lbl_card2_desc,
                lbl_place_desc, lbl_card3_h1, lbl_card3_h2,
                font_title, font_bold, font_body, font_muted,
                bg_brush, card_brush, edit_brush, settings,
            };
            sync_controls_and_apply(&mut ui, "Loaded settings", true);
            UI.with(|cell| { *cell.borrow_mut() = Some(ui); });
            let _ = SetTimer(hwnd, TIMER_SYNC_PLACE_ID, 350, None);
            LRESULT(0)
        }
        WM_ACTIVATE => {
            if (wparam.0 & 0xFFFF) != 0 {
                UI.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(ref mut ui) = *guard {
                            refresh_place_checkbox(ui);
                        }
                    }
                });
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_SYNC_PLACE_ID {
                UI.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(ref mut ui) = *guard {
                            refresh_place_checkbox(ui);
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            draw_rounded_rect(hdc, &RECT { left: 18, top: 60, right: 422, bottom: 152 }, 12, CLR_CARD, CLR_CARD_BORDER);
            draw_rounded_rect(hdc, &RECT { left: 18, top: 160, right: 422, bottom: 388 }, 12, CLR_CARD, CLR_CARD_BORDER);
            draw_rounded_rect(hdc, &RECT { left: 18, top: 396, right: 422, bottom: 468 }, 12, CLR_CARD, CLR_CARD_BORDER);
            draw_rounded_rect(hdc, &RECT { left: 18, top: 476, right: 422, bottom: 698 }, 12, CLR_CARD, CLR_CARD_BORDER);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_DRAWITEM => {
            let dis = &*(lparam.0 as *const DRAWITEMSTRUCT);
            let id = dis.CtlID as usize;
            UI.with(|cell| {
                if let Ok(guard) = cell.try_borrow() {
                    if let Some(ref ui) = *guard {
                        match id {
                            ID_CHK_CPU => draw_owner_checkbox(dis, "Calculate on CPU (Default)", !ui.settings.use_gpu, ui.font_body),
                            ID_CHK_GPU => draw_owner_checkbox(dis, "Calculate on GPU (Direct3D 11 Shader)", ui.settings.use_gpu, ui.font_body),
                            ID_CHK_NO_REFRACT => draw_owner_checkbox(dis, "Remove edge refraction effect", ui.settings.disable_refraction, ui.font_body),
                            ID_CHK_GAMING => draw_owner_checkbox(dis, "Ultra Lightweight / Gaming Mode", ui.settings.gaming_mode, ui.font_body),
                            ID_CHK_AUTO_GAMING => draw_owner_checkbox(dis, "Auto Gaming Mode (detect fullscreen)", ui.settings.auto_gaming_mode, ui.font_body),
                            ID_CHK_AUTOSTART => draw_owner_checkbox(dis, "Start with Windows", ui.settings.start_with_windows, ui.font_body),
                            ID_CHK_HIDE_WIN_OSD => draw_owner_checkbox(dis, "Hide Windows volume OSD (Win10/11)", ui.settings.hide_windows_osd, ui.font_body),
                            ID_CHK_HIDE_TRAY => draw_owner_checkbox(dis, "Run without tray icon", ui.settings.hide_tray_icon, ui.font_body),
                            ID_CHK_DEBUG_LOG => draw_owner_checkbox(dis, "Enable debug logging (debug.log)", ui.settings.debug_logging, ui.font_body),
                            ID_BTN_OPEN_LOGS => draw_owner_button(dis, "Open Logs", false, true, ui.font_body),
                            ID_CHK_PLACE_MODE => draw_owner_checkbox(dis, "Edit position & size", ui.place_active, ui.font_body),
                            ID_BTN_RESET_POS => draw_owner_button(dis, "Reset", false, true, ui.font_body),
                            ID_CHK_GESTURE_ENABLED => draw_owner_checkbox(dis, "Enable circle mouse gesture", ui.settings.gesture_enabled, ui.font_body),
                            ID_CHK_GESTURE_GAMING => draw_owner_checkbox(dis, "Active while gaming (fullscreen)", ui.settings.gesture_active_while_gaming, ui.font_body),
                            ID_CHK_GESTURE_STRICT => draw_owner_checkbox(dis, "Strict (min only)", ui.settings.gesture_strict_turns, ui.font_body),
                            ID_CHK_DIR_BOTH => draw_owner_checkbox(dis, "Left / Right", ui.settings.gesture_direction == GestureDirection::Both, ui.font_body),
                            ID_CHK_DIR_LEFT => draw_owner_checkbox(dis, "Only Left", ui.settings.gesture_direction == GestureDirection::LeftOnly, ui.font_body),
                            ID_CHK_DIR_RIGHT => draw_owner_checkbox(dis, "Only Right", ui.settings.gesture_direction == GestureDirection::RightOnly, ui.font_body),
                            ID_BTN_APPLY_GESTURE => draw_owner_button(dis, "Apply", false, true, ui.font_body),
                            ID_BTN_TEST => draw_owner_button(dis, "Test OSD", false, false, ui.font_body),
                            ID_BTN_RESET => draw_owner_button(dis, "Reset Defaults", false, false, ui.font_body),
                            ID_BTN_QUIT_OSD => draw_owner_button(dis, "Quit OSD", false, false, ui.font_body),
                            ID_BTN_CLOSE => draw_owner_button(dis, "Close", true, false, ui.font_bold),
                            _ => {}
                        }
                    }
                }
            });
            LRESULT(1)
        }
        WM_CTLCOLORSTATIC => {
            let hdc = HDC(wparam.0 as *mut _);
            let ctrl = HWND(lparam.0 as *mut _);
            let mut brush_res = LRESULT(0);
            UI.with(|cell| {
                if let Ok(guard) = cell.try_borrow() {
                    if let Some(ref ui) = *guard {
                        let is_muted = ctrl == ui.lbl_status
                            || ctrl == ui.lbl_subtitle
                            || ctrl == ui.lbl_card1_desc
                            || ctrl == ui.lbl_card2_desc
                            || ctrl == ui.lbl_place_desc
                            || ctrl == ui.lbl_card3_h1
                            || ctrl == ui.lbl_card3_h2;
                        let on_window_bg = ctrl == ui.lbl_status || ctrl == ui.lbl_subtitle;
                        let _ = SetBkMode(hdc, TRANSPARENT);
                        let _ = SetTextColor(hdc, if is_muted { CLR_MUTED } else { CLR_TEXT });
                        brush_res = LRESULT(if on_window_bg {
                            ui.bg_brush.0 as isize
                        } else {
                            ui.card_brush.0 as isize
                        });
                    }
                }
            });
            if brush_res.0 != 0 { return brush_res; }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CTLCOLOREDIT => {
            let hdc = HDC(wparam.0 as *mut _);
            let ctrl = HWND(lparam.0 as *mut _);
            let mut brush_res = LRESULT(0);
            UI.with(|cell| {
                if let Ok(guard) = cell.try_borrow() {
                    if let Some(ref ui) = *guard {
                        let disabled = ctrl == ui.edt_turns_max && ui.settings.gesture_strict_turns;
                        let _ = SetBkColor(hdc, CLR_EDIT_BG);
                        let _ = SetTextColor(hdc, if disabled { CLR_MUTED } else { CLR_TEXT });
                        brush_res = LRESULT(ui.edit_brush.0 as isize);
                    }
                }
            });
            if brush_res.0 != 0 { return brush_res; }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_COMMAND => {
            let id = wparam.0 & 0xFFFF;
            let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
            if code == BN_CLICKED {
                let mut should_close = false;
                UI.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(ref mut ui) = *guard {
                            match id {
                                ID_CHK_CPU => { ui.settings.use_gpu = false; sync_controls_and_apply(ui, "Saved: CPU backend", false); }
                                ID_CHK_GPU => { ui.settings.use_gpu = true; sync_controls_and_apply(ui, "Saved: GPU backend", false); }
                                ID_CHK_NO_REFRACT => { ui.settings.disable_refraction = !ui.settings.disable_refraction; sync_controls_and_apply(ui, "Saved", false); }
                                ID_CHK_GAMING => { ui.settings.gaming_mode = !ui.settings.gaming_mode; sync_controls_and_apply(ui, "Saved", false); }
                                ID_CHK_AUTO_GAMING => { ui.settings.auto_gaming_mode = !ui.settings.auto_gaming_mode; sync_controls_and_apply(ui, "Saved auto gaming mode", false); }
                                ID_CHK_AUTOSTART => { ui.settings.start_with_windows = !ui.settings.start_with_windows; sync_controls_and_apply(ui, "Saved startup setting", false); }
                                ID_CHK_HIDE_WIN_OSD => { ui.settings.hide_windows_osd = !ui.settings.hide_windows_osd; sync_controls_and_apply(ui, "Saved Windows OSD setting", false); }
                                ID_CHK_HIDE_TRAY => { ui.settings.hide_tray_icon = !ui.settings.hide_tray_icon; sync_controls_and_apply(ui, "Saved tray icon setting", false); }
                                ID_CHK_DEBUG_LOG => { ui.settings.debug_logging = !ui.settings.debug_logging; sync_controls_and_apply(ui, "Saved debug logging setting", false); }
                                ID_BTN_OPEN_LOGS => {
                                    let dir = config_dir();
                                    let _ = std::fs::create_dir_all(&dir);
                                    let _ = std::process::Command::new("explorer.exe").arg(&dir).spawn();
                                    let _ = SetWindowTextW(ui.lbl_status, w!("Opened config/log folder."));
                                }
                                ID_CHK_PLACE_MODE => {
                                    if toggle_osd_placement() {
                                        ui.place_active = !ui.place_active;
                                        let _ = InvalidateRect(ui.chk_place_mode, None, false);
                                        let msg_w = if ui.place_active {
                                            w!("Edit mode active: drag the pill or resize with the slider below it.")
                                        } else {
                                            w!("Saved OSD position and size.")
                                        };
                                        let _ = SetWindowTextW(ui.lbl_status, msg_w);
                                    } else {
                                        let _ = SetWindowTextW(ui.lbl_status, w!("RustyVolumeMeter is not running."));
                                    }
                                }
                                ID_BTN_RESET_POS => {
                                    ui.settings.osd_pos_x = None;
                                    ui.settings.osd_pos_y = None;
                                    ui.settings.osd_scale_pct = 100;
                                    sync_controls_and_apply(ui, "Reset OSD position & size", true);
                                    if !ui.place_active {
                                        let _ = trigger_osd_test();
                                    }
                                }
                                ID_BTN_QUIT_OSD => {
                                    let msg_w = if quit_osd() {
                                        w!("Sent quit signal to RustyVolumeMeter.")
                                    } else {
                                        w!("RustyVolumeMeter is not running.")
                                    };
                                    let _ = SetWindowTextW(ui.lbl_status, msg_w);
                                }
                                ID_CHK_GESTURE_ENABLED => {
                                    ui.settings.gesture_enabled = !ui.settings.gesture_enabled;
                                    sync_controls_and_apply(ui, "Saved gesture toggle", false);
                                }
                                ID_CHK_GESTURE_GAMING => {
                                    ui.settings.gesture_active_while_gaming = !ui.settings.gesture_active_while_gaming;
                                    sync_controls_and_apply(ui, "Saved gaming gesture setting", false);
                                }
                                ID_CHK_GESTURE_STRICT => {
                                    ui.settings.gesture_strict_turns = !ui.settings.gesture_strict_turns;
                                    sync_controls_and_apply(ui, "Saved strict turns mode", false);
                                }
                                ID_CHK_DIR_BOTH => {
                                    ui.settings.gesture_direction = GestureDirection::Both;
                                    sync_controls_and_apply(ui, "Saved direction: Left / Right", false);
                                }
                                ID_CHK_DIR_LEFT => {
                                    ui.settings.gesture_direction = GestureDirection::LeftOnly;
                                    sync_controls_and_apply(ui, "Saved direction: Only Left", false);
                                }
                                ID_CHK_DIR_RIGHT => {
                                    ui.settings.gesture_direction = GestureDirection::RightOnly;
                                    sync_controls_and_apply(ui, "Saved direction: Only Right", false);
                                }
                                ID_BTN_APPLY_GESTURE => {
                                    let min_t = read_u32_text(ui.edt_turns_min, ui.settings.gesture_min_turns, 1, 10);
                                    let mut max_t = read_u32_text(ui.edt_turns_max, ui.settings.gesture_max_turns, 1, 10);
                                    if max_t < min_t { max_t = min_t; }
                                    let min_sz = read_u32_text(ui.edt_gesture_min, ui.settings.gesture_min_size_px, 20, 300);
                                    let mut max_sz = read_u32_text(ui.edt_gesture_max, ui.settings.gesture_max_size_px, 80, 1200);
                                    if max_sz < min_sz + 20 { max_sz = (min_sz + 20).min(1200); }
                                    let speed = read_u32_text(ui.edt_gesture_speed, ui.settings.gesture_min_speed_px_s, 50, 2000);
                                    ui.settings.gesture_min_turns = min_t;
                                    ui.settings.gesture_max_turns = max_t;
                                    ui.settings.gesture_min_size_px = min_sz;
                                    ui.settings.gesture_max_size_px = max_sz;
                                    ui.settings.gesture_min_speed_px_s = speed;
                                    sync_controls_and_apply(ui, "Saved gesture thresholds", false);
                                }
                                ID_BTN_TEST => {
                                    let msg_w = if trigger_osd_test() {
                                        w!("Triggered live RustyVolumeMeter preview.")
                                    } else {
                                        w!("RustyVolumeMeter is not running.")
                                    };
                                    let _ = SetWindowTextW(ui.lbl_status, msg_w);
                                }
                                ID_BTN_RESET => {
                                    ui.settings = AppSettings::default();
                                    sync_controls_and_apply(ui, "Reset to defaults", true);
                                }
                                ID_BTN_CLOSE => { should_close = true; }
                                _ => {}
                            }
                        }
                    }
                });
                if should_close { PostQuitMessage(0); }
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            let _ = KillTimer(hwnd, TIMER_SYNC_PLACE_ID);
            UI.with(|cell| {
                if let Some(ui) = cell.borrow_mut().take() {
                    let _ = DeleteObject(ui.font_title);
                    let _ = DeleteObject(ui.font_bold);
                    let _ = DeleteObject(ui.font_body);
                    let _ = DeleteObject(ui.font_muted);
                    let _ = DeleteObject(ui.bg_brush);
                    let _ = DeleteObject(ui.card_brush);
                    let _ = DeleteObject(ui.edit_brush);
                }
            });
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn run_settings_app() {
    unsafe {
        let icc = INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_STANDARD_CLASSES,
        };
        let _ = InitCommonControlsEx(&icc);

        let hinst: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        let class_name = w!("RustyVolumeMeterCrossSettingsWnd");
        let bg_brush = CreateSolidBrush(CLR_BG);
        let res_id = windows::core::PCWSTR(1 as *const u16);
        let big_w = GetSystemMetrics(SM_CXICON).max(32);
        let big_h = GetSystemMetrics(SM_CYICON).max(32);
        let sml_w = GetSystemMetrics(SM_CXSMICON).max(16);
        let sml_h = GetSystemMetrics(SM_CYSMICON).max(16);
        let hicon_big = LoadImageW(hinst, res_id, IMAGE_ICON, big_w, big_h, LR_DEFAULTCOLOR)
            .map(|h| HICON(h.0))
            .or_else(|_| LoadIconW(hinst, res_id))
            .or_else(|_| LoadIconW(None, IDI_APPLICATION))
            .unwrap_or_default();
        let hicon_small = LoadImageW(hinst, res_id, IMAGE_ICON, sml_w, sml_h, LR_DEFAULTCOLOR)
            .map(|h| HICON(h.0))
            .unwrap_or(hicon_big);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(settings_wnd_proc),
            hInstance: hinst,
            hIcon: hicon_big,
            hIconSm: hicon_small,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: bg_brush,
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassExW(&wc);

        let sw = GetSystemMetrics(SM_CXSCREEN);
        let sh = GetSystemMetrics(SM_CYSCREEN);
        let hwnd = CreateWindowExW(
            WS_EX_CONTROLPARENT,
            class_name,
            w!("RustyVolumeMeter Settings"),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
            (sw - WIN_W) / 2,
            (sh - WIN_H) / 2,
            WIN_W, WIN_H, None, None, hinst, None,
        )
        .unwrap_or_default();

        // Enable native Windows 10/11 dark title bar (DWMWA_USE_IMMERSIVE_DARK_MODE = 20)
        let dark_val: i32 = 1;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWINDOWATTRIBUTE(20),
            &dark_val as *const i32 as *const c_void,
            std::mem::size_of::<i32>() as u32,
        );

        let _ = SendMessageW(hwnd, WM_SETICON, WPARAM(ICON_BIG as usize), LPARAM(hicon_big.0 as isize));
        let _ = SendMessageW(hwnd, WM_SETICON, WPARAM(ICON_SMALL as usize), LPARAM(hicon_small.0 as isize));
        let _ = ShowWindow(hwnd, SW_SHOW);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let _ = DeleteObject(bg_brush);
    }
}
