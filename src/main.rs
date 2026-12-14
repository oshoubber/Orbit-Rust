#![windows_subsystem = "windows"]
mod app;
mod backend;
mod caption;
mod encoding;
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
    let mut last_frame = std::time::Instant::now();
    loop {
        if !hwnd.is_null()
            && unsafe { windows_sys::Win32::UI::WindowsAndMessaging::IsIconic(hwnd) } != 0
        {
            std::thread::sleep(std::time::Duration::from_millis(100));
        } else {
            // A sleeping display or a driver override can disable vsync entirely.
            // Leave GPU time for the encoder instead of rendering the orb uncapped.
            let foreground =
                unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
            let rate = if foreground != hwnd {
                30.
            } else if app.exporting() {
                60.
            } else {
                144.
            };
            let interval = std::time::Duration::from_secs_f64(1. / rate);
            if let Some(delay) = interval.checked_sub(last_frame.elapsed()) {
                std::thread::sleep(delay);
            }
            last_frame = std::time::Instant::now();
            app.frame();
        }
        next_frame().await;
    }
}

mod image_settings;
