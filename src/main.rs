#![windows_subsystem = "windows"]
mod app;
mod backend;
mod caption;
mod paint;
mod platform;
mod video_settings;
use macroquad::prelude::*;

fn config() -> Conf {
    backend::use_packaged_ffmpeg();
    Conf {
        window_title: "Orbit — File Converter".into(),
        window_width: 1120,
        window_height: 700,
        high_dpi: true,
        sample_count: 4,
        window_resizable: true,
        icon: None,
        platform: macroquad::miniquad::conf::Platform {
            swap_interval: Some(1),
            ..Default::default()
        },
        ..Default::default()
    }
}

#[macroquad::main(config)]
async fn main() {
    let hwnd = platform::attach();
    let mut app = app::App::new();
    if let Some(path) = std::env::args_os().nth(1) {
        app.load(path.into());
    }
    loop {
        if !hwnd.is_null()
            && unsafe { windows_sys::Win32::UI::WindowsAndMessaging::IsIconic(hwnd) } != 0
        {
            std::thread::sleep(std::time::Duration::from_millis(100));
        } else {
            app.frame();
        }
        next_frame().await;
    }
}

mod image_settings;
