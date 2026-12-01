use crate::paint::{alpha, ease, rgb, rr};
use macroquad::prelude::*;
use std::cell::Cell;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{
        Dwm::*,
        Gdi::{ClientToScreen, ScreenToClient},
    },
    UI::{
        HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi},
        Input::KeyboardAndMouse::{ReleaseCapture, SetCapture},
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

const WIDTH: f32 = 46.;
const HEIGHT: f32 = 34.;
const BUTTONS: [u32; 3] = [HTMINBUTTON, HTMAXBUTTON, HTCLOSE];
thread_local! {
    static WINDOW: Cell<HWND> = const { Cell::new(std::ptr::null_mut()) };
    static PRESSED: Cell<u32> = const {Cell::new(0)};
    static LINK_CURSOR: Cell<bool> = const {Cell::new(false)};
    static HEADER_PX: Cell<f32> = const {Cell::new(72.)};
}

fn dpi(hwnd: HWND) -> f32 {
    unsafe { GetDpiForWindow(hwnd).max(96) as f32 / 96. }
}

fn set_icons(hwnd: HWND) {
    unsafe {
        let instance = GetWindowLongPtrW(hwnd, GWLP_HINSTANCE) as _;
        let dpi = GetDpiForWindow(hwnd).max(96);
        for (kind, slot, cx, cy) in [
            (ICON_BIG, GCLP_HICON, SM_CXICON, SM_CYICON),
            (ICON_SMALL, GCLP_HICONSM, SM_CXSMICON, SM_CYSMICON),
        ] {
            let icon = LoadImageW(
                instance,
                1usize as _,
                IMAGE_ICON,
                GetSystemMetricsForDpi(cx, dpi),
                GetSystemMetricsForDpi(cy, dpi),
                LR_SHARED,
            );
            if !icon.is_null() {
                SetClassLongPtrW(hwnd, slot, icon as isize);
                SendMessageW(hwnd, WM_SETICON, kind as usize, icon as isize);
            }
        }
    }
}

pub fn attach(hwnd: HWND) {
    unsafe {
        if SetWindowSubclass(hwnd, Some(handle), 2, 0) == 0 {
            return;
        }
        WINDOW.set(hwnd);
        set_icons(hwnd);
        for (attr, value) in [
            (DWMWA_USE_IMMERSIVE_DARK_MODE, 1u32),
            (DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND as u32),
        ] {
            DwmSetWindowAttribute(hwnd, attr as u32, (&value as *const u32).cast(), 4);
        }
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
}

fn hit(hwnd: HWND, mut p: POINT) -> u32 {
    unsafe {
        ScreenToClient(hwnd, &mut p);
        let mut r = RECT::default();
        GetClientRect(hwnd, &mut r);
        let s = dpi(hwnd);
        let (x, y, w, h) = (
            p.x as f32 / s,
            p.y as f32 / s,
            r.right as f32 / s,
            r.bottom as f32 / s,
        );
        if IsZoomed(hwnd) == 0 {
            let edge = 10.;
            let corner = 19.;
            let (left, right) = (x < edge, x >= w - edge);
            let (top, bottom) = (y < edge, y >= h - edge);
            if top || bottom || left || right {
                if x < corner && y < corner {
                    return HTTOPLEFT;
                }
                if x >= w - corner && y < corner {
                    return HTTOPRIGHT;
                }
                if x < corner && y >= h - corner {
                    return HTBOTTOMLEFT;
                }
                if x >= w - corner && y >= h - corner {
                    return HTBOTTOMRIGHT;
                }
            }
            if top {
                return HTTOP;
            }
            if bottom {
                return HTBOTTOM;
            }
            if left {
                return HTLEFT;
            }
            if right {
                return HTRIGHT;
            }
        }
        if y < HEIGHT {
            for (i, &code) in BUTTONS.iter().enumerate().rev() {
                if x >= w - (3 - i) as f32 * WIDTH {
                    return code;
                }
            }
        }
        if (p.y as f32) < HEADER_PX.get() {
            HTCAPTION
        } else {
            HTCLIENT
        }
    }
}

pub fn client_cursor(pointer: bool) {
    if LINK_CURSOR.replace(pointer) == pointer {
        return;
    }
    unsafe {
        let hwnd = WINDOW.get();
        let mut p = POINT::default();
        if !hwnd.is_null()
            && GetCursorPos(&mut p) != 0
            && WindowFromPoint(p) == hwnd
            && hit(hwnd, p) == HTCLIENT
        {
            SetCursor(LoadCursorW(
                std::ptr::null_mut(),
                if pointer { IDC_HAND } else { IDC_ARROW },
            ));
        }
    }
}

unsafe extern "system" fn handle(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    unsafe {
        let point = || POINT {
            x: l as i16 as i32,
            y: (l >> 16) as i16 as i32,
        };
        match msg {
            WM_SETCURSOR if w as HWND == hwnd => {
                let cursor = match l as u16 as u32 {
                    HTCLIENT if LINK_CURSOR.get() => IDC_HAND,
                    HTLEFT | HTRIGHT => IDC_SIZEWE,
                    HTTOP | HTBOTTOM => IDC_SIZENS,
                    HTTOPLEFT | HTBOTTOMRIGHT => IDC_SIZENWSE,
                    HTTOPRIGHT | HTBOTTOMLEFT => IDC_SIZENESW,
                    _ => return DefSubclassProc(hwnd, msg, w, l),
                };
                SetCursor(LoadCursorW(std::ptr::null_mut(), cursor));
                return 1;
            }
            WM_NCCALCSIZE if w != 0 => {
                if IsZoomed(hwnd) != 0 {
                    let params = &mut *(l as *mut NCCALCSIZE_PARAMS);
                    let outer = params.rgrc[0];
                    DefSubclassProc(hwnd, msg, w, l);
                    params.rgrc[0].top = outer.top + (params.rgrc[0].left - outer.left);
                }
                return 0;
            }
            WM_NCHITTEST => return hit(hwnd, point()) as LRESULT,
            WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK if BUTTONS.contains(&(w as u32)) => {
                SetCapture(hwnd);
                PRESSED.set(w as u32);
                return 0;
            }
            WM_LBUTTONUP | WM_NCLBUTTONUP | WM_CANCELMODE if PRESSED.get() != 0 => {
                let pressed = PRESSED.replace(0);
                ReleaseCapture();
                let mut pt = point();
                if msg == WM_LBUTTONUP {
                    ClientToScreen(hwnd, &mut pt);
                }
                if msg != WM_CANCELMODE && hit(hwnd, pt) == pressed {
                    let cmd = match pressed {
                        HTMINBUTTON => SC_MINIMIZE,
                        HTMAXBUTTON if IsZoomed(hwnd) != 0 => SC_RESTORE,
                        HTMAXBUTTON => SC_MAXIMIZE,
                        _ => SC_CLOSE,
                    };
                    PostMessageW(hwnd, WM_SYSCOMMAND, cmd as usize, 0);
                }
                return 0;
            }
            WM_CAPTURECHANGED => PRESSED.set(0),
            WM_DPICHANGED => {
                let result = DefSubclassProc(hwnd, msg, w, l);
                set_icons(hwnd);
                return result;
            }
            WM_NCDESTROY => {
                WINDOW.set(std::ptr::null_mut());
                RemoveWindowSubclass(hwnd, Some(handle), id);
            }
            _ => {}
        }
        DefSubclassProc(hwnd, msg, w, l)
    }
}

#[derive(Default)]
pub struct Controls {
    hover: [f32; 3],
}
impl Controls {
    pub fn paint(&mut self, width: f32, layout_scale: f32) {
        let hwnd = WINDOW.get();
        if hwnd.is_null() {
            return;
        }
        let pixels = screen_dpi_scale() * layout_scale;
        HEADER_PX.set(72. * pixels);
        let unit = dpi(hwnd) / pixels;
        let mut cursor = POINT::default();
        let hovered = unsafe {
            if GetCursorPos(&mut cursor) != 0 && WindowFromPoint(cursor) == hwnd {
                hit(hwnd, cursor)
            } else {
                0
            }
        };
        for (i, &code) in BUTTONS.iter().enumerate() {
            let rect = Rect::new(
                width - (3 - i) as f32 * WIDTH * unit,
                0.,
                WIDTH * unit,
                HEIGHT * unit,
            );
            let active = hovered == code;
            ease(&mut self.hover[i], if active { 1. } else { 0. }, 20.);
            let bg = if code == HTCLOSE {
                rgb(0xaa384b)
            } else {
                rgb(0x3e374d)
            };
            rr(
                Rect::new(
                    rect.x + 2. * unit,
                    2. * unit,
                    rect.w - 4. * unit,
                    rect.h - 4. * unit,
                ),
                6. * unit,
                alpha(bg, self.hover[i]),
            );
            let c = rect.center();
            let radius = 4.5 * unit;
            let ink = if active { WHITE } else { rgb(0xc7c2d1) };
            let stroke = unit.max(1. / pixels);
            match code {
                HTMINBUTTON => draw_line(c.x - radius, c.y, c.x + radius, c.y, stroke, ink),
                HTMAXBUTTON if unsafe { IsZoomed(hwnd) } != 0 => {
                    draw_rectangle_lines(
                        c.x - radius - unit,
                        c.y - radius + unit,
                        2. * radius - unit,
                        2. * radius - unit,
                        stroke,
                        ink,
                    );
                    draw_line(
                        c.x - radius + unit,
                        c.y - radius - unit,
                        c.x + radius,
                        c.y - radius - unit,
                        stroke,
                        ink,
                    );
                    draw_line(
                        c.x + radius,
                        c.y - radius - unit,
                        c.x + radius,
                        c.y + radius - 2. * unit,
                        stroke,
                        ink,
                    );
                }
                HTMAXBUTTON => draw_rectangle_lines(
                    c.x - radius,
                    c.y - radius,
                    2. * radius,
                    2. * radius,
                    stroke,
                    ink,
                ),
                _ => {
                    draw_line(
                        c.x - radius,
                        c.y - radius,
                        c.x + radius,
                        c.y + radius,
                        stroke,
                        ink,
                    );
                    draw_line(
                        c.x - radius,
                        c.y + radius,
                        c.x + radius,
                        c.y - radius,
                        stroke,
                        ink,
                    );
                }
            }
        }
    }
}
