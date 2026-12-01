#![windows_subsystem = "windows"]

use std::{env, error::Error, fs::File, process::Command};
use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};

fn run() -> Result<i32, Box<dyn Error>> {
    let folder = tempfile::Builder::new().prefix("Orbit-").tempdir()?;
    // The release script appends the complete portable ZIP to this executable.
    let mut archive = zip::ZipArchive::new(File::open(env::current_exe()?)?)?;
    archive.extract(folder.path())?;
    let status = Command::new(folder.path().join("Orbit.exe"))
        .args(env::args_os().skip(1))
        .status()?;
    Ok(status.code().unwrap_or(1))
}

fn main() {
    let code = run().unwrap_or_else(|error| {
        let message: Vec<u16> = format!("Could not run portable Orbit.\n\n{error}\0")
            .encode_utf16()
            .collect();
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                message.as_ptr(),
                windows_sys::w!("Orbit"),
                MB_OK | MB_ICONERROR,
            );
        }
        1
    });
    std::process::exit(code);
}
