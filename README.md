# Orbit

Orbit is a Windows file converter written in Rust. Drop a file onto the orb to see its available output formats. Conversions run locally.

## Run the portable app

Choose a Windows x64 download from the [latest release](https://github.com/oshoubber/Orbit-Rust/releases/latest).

| Download | How to run it |
| --- | --- |
| **Orbit-Portable-x64.exe** | Double-click to launch. It unpacks its tools into a temporary folder on each launch and removes that folder when Orbit closes normally. |
| **Orbit-Windows-x64.zip** | Extract the entire ZIP once and open **Orbit.exe**. Keep the `engines` and `scripts` folders beside it. |

Drop a file onto the window, choose an output format, and click **Export file**. Orbit saves beside the source file by default. Use **Save to** to choose another folder.

For video, open **Advanced** to set the width, height, frame rate, or bitrate, or to remove audio. The portable build includes FFmpeg. Some document, font, and data conversions require additional tools.

## Build from source

On Windows x64, install Git, stable Rust with the **MSVC** toolchain, and Visual Studio Build Tools with **Desktop development with C++** and a Windows SDK. Then build and launch Orbit from PowerShell 7.

```powershell
git clone https://github.com/oshoubber/Orbit-Rust.git
cd Orbit-Rust
.\package.ps1
.\dist\Orbit.exe
```

The packaging script compiles an optimized build, downloads and verifies FFmpeg, and copies the conversion scripts into `dist\`. The first build requires internet access.

To create both downloadable files, run `.\release.ps1` after `.\package.ps1`. Both downloads appear in `dist\`.

## Development

From the repository root, use `cargo run --locked` to launch a development build and `cargo test --locked` to run the tests. For media conversions with the bundled FFmpeg, run the packaged app from `dist\`.
