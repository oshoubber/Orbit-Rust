use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let root = if env!("CARGO_PKG_NAME") == "orbit-portable" {
        manifest.parent().unwrap()
    } else {
        &manifest
    };
    let icon = root.join("assets/orbit.ico");
    println!("cargo:rerun-if-changed={}", icon.display());
    println!("cargo:rerun-if-changed={}", root.join("build.rs").display());
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let source = out.join("orbit.rc");
    let res = out.join("orbit.res");
    fs::write(
        &source,
        format!("1 ICON \"{}\"", icon.to_string_lossy().replace('\\', "/")),
    )
    .unwrap();
    let kits = PathBuf::from(env::var_os("ProgramFiles(x86)").unwrap()).join("Windows Kits/10/bin");
    let mut candidates: Vec<_> = fs::read_dir(kits)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path().join("x64/rc.exe"))
        .filter(|p| p.is_file())
        .collect();
    candidates.sort();
    let rc = candidates.pop().unwrap_or_else(|| "rc.exe".into());
    assert!(
        Command::new(rc)
            .arg("/nologo")
            .arg("/fo")
            .arg(&res)
            .arg(source)
            .status()
            .expect("Windows SDK resource compiler is required to embed Orbit's icon")
            .success()
    );
    println!("cargo:rustc-link-arg-bins={}", res.display());
}
