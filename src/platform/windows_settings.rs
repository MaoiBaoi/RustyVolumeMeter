use std::cell::RefCell;
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, CreateSolidBrush, DeleteObject, SetBkMode, SetTextColor, HBRUSH, HDC, HFONT,
    TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{InitCommonControlsEx, ICC_STANDARD_CLASSES, INITCOMMONCONTROLSEX};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, GetSystemMetrics,
    LoadCursorW, LoadIconW, LoadImageW, PostQuitMessage, RegisterClassExW, SendMessageW,
    SetWindowTextW, ShowWindow, TranslateMessage, BM_GETCHECK, BM_SETCHECK, BN_CLICKED,
    BS_AUTOCHECKBOX, BS_DEFPUSHBUTTON, BS_GROUPBOX, BS_PUSHBUTTON, CS_HREDRAW, CS_VREDRAW,
    HICON, HMENU, ICON_BIG, ICON_SMALL, IDC_ARROW, IDI_APPLICATION, IMAGE_ICON, LR_DEFAULTCOLOR,
    MSG, SM_CXICON, SM_CXSCREEN, SM_CXSMICON, SM_CYICON, SM_CYSCREEN, SM_CYSMICON, SW_SHOW,
    WM_COMMAND, WM_CREATE, WM_CTLCOLORSTATIC, WM_DESTROY, WM_SETFONT, WM_SETICON, WNDCLASSEXW,
    WS_CAPTION, WS_CHILD, WS_EX_CONTROLPARENT, WS_GROUP, WS_MINIMIZEBOX, WS_OVERLAPPED,
    WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
};

use crate::config::{load_settings, save_settings, AppSettings};
use super::{notify_osd_settings_changed, trigger_osd_test};

const WIN_W: i32 = 456;
const WIN_H: i32 = 382;

const ID_CHK_CPU: usize = 101;
const ID_CHK_GPU: usize = 102;
const ID_CHK_NO_REFRACT: usize = 103;
const ID_CHK_GAMING: usize = 104;
const ID_BTN_TEST: usize = 105;
const ID_BTN_RESET: usize = 106;
const ID_BTN_CLOSE: usize = 107;
const ID_LBL_STATUS: usize = 108;

struct SettingsUi {
    chk_cpu: HWND,
    chk_gpu: HWND,
    chk_no_refract: HWND,
    chk_gaming: HWND,
    lbl_status: HWND,
    font_title: HFONT,
    font_bold: HFONT,
    font_body: HFONT,
    font_muted: HFONT,
    bg_brush: HBRUSH,
    settings: AppSettings,
}

thread_local! {
    static UI: RefCell<Option<SettingsUi>> = const { RefCell::new(None) };
}

unsafe fn set_check(hwnd: HWND, checked: bool) {
    let _ = SendMessageW(hwnd, BM_SETCHECK, WPARAM(if checked { 1 } else { 0 }), LPARAM(0));
}

unsafe fn is_checked(hwnd: HWND) -> bool {
    SendMessageW(hwnd, BM_GETCHECK, WPARAM(0), LPARAM(0)).0 == 1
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

unsafe fn sync_controls_and_apply(ui: &mut SettingsUi, message_prefix: &str) {
    set_check(ui.chk_cpu, !ui.settings.use_gpu);
    set_check(ui.chk_gpu, ui.settings.use_gpu);
    set_check(ui.chk_no_refract, ui.settings.disable_refraction);
    set_check(ui.chk_gaming, ui.settings.gaming_mode);

    save_settings(&ui.settings);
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
            let bg_brush = CreateSolidBrush(COLORREF(0x00F6F4F2));

            create_ctrl(hwnd, hinst, w!("STATIC"), w!("RustyVolumeMeter Settings"), 0, 20, 16, 400, 26, 0, font_title);
            create_ctrl(hwnd, hinst, w!("STATIC"), w!("Customize rendering backend, glass refraction, and performance options."), 0, 20, 44, 410, 18, 0, font_muted);

            create_ctrl(hwnd, hinst, w!("BUTTON"), w!("Compute Backend"), BS_GROUPBOX as u32, 18, 74, 404, 96, 0, font_bold);
            let chk_cpu = create_ctrl(hwnd, hinst, w!("BUTTON"), w!("Calculate on CPU (Default)"), BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0 | WS_GROUP.0, 32, 98, 376, 22, ID_CHK_CPU, font_body);
            create_ctrl(hwnd, hinst, w!("STATIC"), w!("Ultra-low memory, zero GPU/VRAM overhead, 0% idle CPU."), 0x0080, 50, 119, 366, 16, 0, font_muted);
            let chk_gpu = create_ctrl(hwnd, hinst, w!("BUTTON"), w!("Calculate on GPU (Direct3D 11 Shader)"), BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0, 32, 138, 376, 22, ID_CHK_GPU, font_body);

            create_ctrl(hwnd, hinst, w!("BUTTON"), w!("Effects && Performance"), BS_GROUPBOX as u32, 18, 180, 404, 104, 0, font_bold);
            let chk_no_refract = create_ctrl(hwnd, hinst, w!("BUTTON"), w!("Remove edge refraction effect"), BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0, 32, 204, 376, 22, ID_CHK_NO_REFRACT, font_body);
            let chk_gaming = create_ctrl(hwnd, hinst, w!("BUTTON"), w!("Ultra Lightweight / Gaming Mode"), BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0, 32, 232, 376, 22, ID_CHK_GAMING, font_body);
            create_ctrl(hwnd, hinst, w!("STATIC"), w!("Disables blur, capture, caustics & 3D tilt for lowest overhead."), 0x0080, 50, 254, 366, 18, 0, font_muted);

            let lbl_status = create_ctrl(hwnd, hinst, w!("STATIC"), w!("Ready."), 0, 20, 292, 402, 18, ID_LBL_STATUS, font_muted);
            create_ctrl(hwnd, hinst, w!("BUTTON"), w!("Test OSD"), BS_PUSHBUTTON as u32 | WS_TABSTOP.0, 18, 316, 100, 28, ID_BTN_TEST, font_body);
            create_ctrl(hwnd, hinst, w!("BUTTON"), w!("Reset Defaults"), BS_PUSHBUTTON as u32 | WS_TABSTOP.0, 126, 316, 114, 28, ID_BTN_RESET, font_body);
            create_ctrl(hwnd, hinst, w!("BUTTON"), w!("Close"), BS_DEFPUSHBUTTON as u32 | WS_TABSTOP.0, 326, 316, 96, 28, ID_BTN_CLOSE, font_body);

            let settings = load_settings();
            let mut ui = SettingsUi {
                chk_cpu, chk_gpu, chk_no_refract, chk_gaming, lbl_status,
                font_title, font_bold, font_body, font_muted, bg_brush, settings,
            };
            sync_controls_and_apply(&mut ui, "Loaded settings");
            UI.with(|cell| { *cell.borrow_mut() = Some(ui); });
            LRESULT(0)
        }
        WM_CTLCOLORSTATIC => {
            let hdc = HDC(wparam.0 as *mut _);
            let ctrl = HWND(lparam.0 as *mut _);
            let mut brush_res = LRESULT(0);
            UI.with(|cell| {
                if let Ok(guard) = cell.try_borrow() {
                    if let Some(ref ui) = *guard {
                        let is_muted = ctrl == ui.lbl_status;
                        let _ = SetBkMode(hdc, TRANSPARENT);
                        let _ = SetTextColor(hdc, COLORREF(if is_muted { 0x00665E58 } else { 0x0024201C }));
                        brush_res = LRESULT(ui.bg_brush.0 as isize);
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
                                ID_CHK_CPU => { ui.settings.use_gpu = false; sync_controls_and_apply(ui, "Saved: CPU backend"); }
                                ID_CHK_GPU => { ui.settings.use_gpu = true; sync_controls_and_apply(ui, "Saved: GPU backend"); }
                                ID_CHK_NO_REFRACT => { ui.settings.disable_refraction = is_checked(ui.chk_no_refract); sync_controls_and_apply(ui, "Saved"); }
                                ID_CHK_GAMING => { ui.settings.gaming_mode = is_checked(ui.chk_gaming); sync_controls_and_apply(ui, "Saved"); }
                                ID_BTN_TEST => {
                                    let msg_w = if trigger_osd_test() {
                                        w!("Triggered live RustyVolumeMeter preview.")
                                    } else {
                                        w!("RustyVolumeMeter is not running.")
                                    };
                                    let _ = SetWindowTextW(ui.lbl_status, msg_w);
                                }
                                ID_BTN_RESET => { ui.settings = AppSettings::default(); sync_controls_and_apply(ui, "Reset to defaults"); }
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
            UI.with(|cell| {
                if let Some(ui) = cell.borrow_mut().take() {
                    let _ = DeleteObject(ui.font_title);
                    let _ = DeleteObject(ui.font_bold);
                    let _ = DeleteObject(ui.font_body);
                    let _ = DeleteObject(ui.font_muted);
                    let _ = DeleteObject(ui.bg_brush);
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
        let bg_brush = CreateSolidBrush(COLORREF(0x00F6F4F2));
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
