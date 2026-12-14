use std::{
    cell::RefCell, ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf, ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::*,
    UI::{Input::KeyboardAndMouse::GetActiveWindow, Shell::*, WindowsAndMessaging::*},
};

thread_local! { static DROPS: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) }; }

/// Driver presence is a hint only. The encoder can still reject a codec or resolution.
pub fn display_adapters() -> Vec<String> {
    use windows_sys::Win32::Graphics::Gdi::{DISPLAY_DEVICEW, EnumDisplayDevicesW};
    let mut adapters = Vec::new();
    for i in 0.. {
        let mut device = DISPLAY_DEVICEW {
            cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32,
            ..Default::default()
        };
        // A null device enumerates adapters. Windows writes a single initialized record.
        if unsafe { EnumDisplayDevicesW(std::ptr::null(), i, &mut device, 0) } == 0 {
            break;
        }
        adapters.push(String::from_utf16_lossy(&device.DeviceID));
    }
    adapters
}

unsafe extern "system" fn hook(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    unsafe {
        if msg == WM_DROPFILES {
            let handle = wp as HDROP;
            let count = DragQueryFileW(handle, u32::MAX, null_mut(), 0);
            DROPS.with_borrow_mut(|files| {
                for i in 0..count {
                    let len = DragQueryFileW(handle, i, null_mut(), 0);
                    let mut name = vec![0u16; len as usize + 1];
                    let read = DragQueryFileW(handle, i, name.as_mut_ptr(), len + 1);
                    if read > 0 {
                        files.push(PathBuf::from(OsString::from_wide(&name[..read as usize])));
                    }
                }
            });
            DragFinish(handle);
            return 0;
        }
        if msg == WM_GETMINMAXINFO {
            let ret = DefSubclassProc(hwnd, msg, wp, lp);
            let info = &mut *(lp as *mut MINMAXINFO);
            info.ptMinTrackSize = POINT { x: 480, y: 560 };
            return ret;
        }
        DefSubclassProc(hwnd, msg, wp, lp)
    }
}

pub fn attach() -> HWND {
    let title: Vec<u16> = "Orbit — File Converter\0".encode_utf16().collect();
    unsafe {
        let mut hwnd = GetActiveWindow();
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid != std::process::id() {
            hwnd = null_mut();
            loop {
                hwnd = FindWindowExW(null_mut(), hwnd, std::ptr::null(), title.as_ptr());
                if hwnd.is_null() {
                    break;
                }
                GetWindowThreadProcessId(hwnd, &mut pid);
                if pid == std::process::id() {
                    break;
                }
            }
        }
        if !hwnd.is_null() {
            SetWindowSubclass(hwnd, Some(hook), 1, 0);
            DragAcceptFiles(hwnd, 1);
            crate::caption::attach(hwnd);
        }
        hwnd
    }
}
pub fn drops() -> Vec<PathBuf> {
    DROPS.with_borrow_mut(std::mem::take)
}
pub fn reveal(path: &std::path::Path) {
    let _ = std::process::Command::new("explorer.exe")
        .arg("/select,")
        .arg(path)
        .spawn();
}
