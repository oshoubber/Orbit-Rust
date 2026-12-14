# Orbit

Orbit is a Windows file converter written in Rust. Drop a file onto the orb to see its available output formats. Conversions run locally.

![Orbit's export screen with a sample MP4 ready to save beside the source file](docs/screenshots/export-settings.png)

Orbit processes files on your PC without uploading them to a conversion service. Some optional document tools can fetch external resources, such as images linked from a document.

Use this release with files you trust. Orbit runs conversion helpers with your Windows account's permissions. The current dependency lockfile includes published advisories affecting archive and XML parsing.

## Run the portable app

Choose a Windows x64 download from the [latest release](https://github.com/oshoubber/Orbit-Rust/releases/latest).

| Download | How to run it |
| --- | --- |
| **Orbit-Portable-x64.exe** | Double-click to launch. It unpacks its tools into a temporary folder on each launch and removes that folder when Orbit closes normally. |
| **Orbit-Windows-x64.zip** | Extract the entire ZIP once and open **Orbit.exe**. Keep the `engines` and `scripts` folders beside it. |

Drop a file onto the window, choose an output format, and click **Export file**. Orbit saves beside the source file by default. Use **Save to** to choose another folder.

For images, select **JPG (image)** to show **Advanced**. Set quality and the background color used to blend transparency. Choose **JXL** for lossless JPEG XL export with transparency. Some document, font, and data conversions require additional tools.

## Video

Use **Compress** to fit a video into a smaller file. Pick MP4, MKV, MOV, or WebM and type the target size in decimal MB. Orbit shows the planned resolution, frame rate, and estimated savings. It adjusts bitrate and can reduce resolution or frame rate for smaller targets. Orbit checks the result and retries once if needed. The original stays untouched.

![Compression controls showing a 20 MB target and an estimated 79 percent reduction](docs/screenshots/compression.png)

For HDR recordings, Orbit detects PQ and HLG and defaults to **HDR** under **Dynamic range** on supported formats. MP4 uses 10-bit HEVC for HDR playback. For players that have trouble with HDR, choose **MP4** and **SDR**. Orbit tone maps the picture to BT.709 and writes 8-bit H.264 video with AAC audio when present. Formats limited to SDR show a notice.

Use **Convert** for other formats or open **Advanced** to set width, height, frame rate, bitrate, or mute audio. These settings are separate from the automatic compression profile.

![Advanced video settings with a 1280 × 720 resolution, source frame rate, automatic bitrate, and audio enabled](docs/screenshots/video-settings.png)

The portable app includes FFmpeg. Orbit can copy compatible streams when switching containers. When encoding is needed, it tries hardware acceleration on supported NVIDIA, Intel, and AMD adapters with a software fallback. The status bar shows the selected encoder during export.

## Build from source

On Windows x64, install Git, stable Rust with the **MSVC** toolchain, and Visual Studio Build Tools with **Desktop development with C++** and a Windows SDK. Then build and launch Orbit from PowerShell 7.

```powershell
git clone https://github.com/oshoubber/Orbit-Rust.git
cd Orbit-Rust
.\package.ps1
.\dist\Orbit.exe
```

The packaging script compiles an optimized build, downloads and verifies FFmpeg, and copies the conversion scripts into `dist\`. The first build requires internet access.

For public release builds, set `$env:CARGO_HOME` to a cache outside your Windows profile before running `.\package.ps1` (for example, `D:\cargo-cache` on a machine with a D drive). Then run `.\release.ps1`. It checks both executables for Windows profile paths and places the two downloads in `dist\`.

## Development

To publish a release, update both package versions and Cargo.lock, commit, and push an annotated `vX.Y.Z` tag. GitHub Actions tests the tagged build and publishes both Windows downloads using the tag message as release notes.

From the repository root, use `cargo run --locked` to launch a development build and `cargo test --locked` to run the tests. For media conversions with the bundled FFmpeg, run the packaged app from `dist\`.

After packaging, run the full media tests with synthetic inputs from PowerShell.

```powershell
$env:CONVERTER_BIN_FFMPEG = (Resolve-Path .\dist\engines\ffmpeg\ffmpeg.exe).Path
cargo test --locked --release --workspace -- --include-ignored
```

## Credits

Orbit uses [converter-core](https://github.com/Samad126/converter-core) for file conversions and includes a Windows build of [FFmpeg](https://ffmpeg.org/). The orb shader is adapted from [React Bits](https://www.reactbits.dev/c/backgrounds/orb). The portable downloads include the upstream notices and FFmpeg build information.
