//! Local FFmpeg planning. Read stream headers on a worker, never in a paint pass.
use crate::{
    backend::{Event, VideoSettings},
    platform,
};
use converter_core::{Config, engines, formats, media, process};
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
    time::Duration,
};

#[derive(Default, Debug, Clone)]
pub struct Info {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub seconds: f64,
    pub hdr: bool,
    codec: String,
    yuv8: bool,
    yuv10: bool,
    audio: bool,
    aac: bool,
    rotated: bool,
}

fn ffmpeg(cfg: &Config) -> Result<PathBuf, String> {
    engines::resolve(engines::tool("ffmpeg").unwrap(), cfg, None)
        .ok_or_else(|| "Orbit could not find the bundled FFmpeg executable.".into())
}

impl Info {
    fn read(&mut self, line: &str) {
        let line = line.trim();
        if let Some(value) = line.strip_prefix("Duration:") {
            self.seconds = value
                .split(',')
                .next()
                .and_then(media::parse_hms)
                .filter(|s| s.is_finite() && *s > 0.)
                .unwrap_or_default();
        }
        if let Some(angle) = line
            .split_once("rotation of ")
            .and_then(|(_, v)| v.split_whitespace().next()?.parse::<f64>().ok())
        {
            self.rotated = angle.abs() % 180. == 90.;
        }
        if !line.starts_with("Stream #0:") || line.contains("(attached pic)") {
            return;
        }
        if let Some((_, audio)) = line.split_once(": Audio: ") {
            if !self.audio {
                self.aac = audio.starts_with("aac ")
                    && (audio.contains("stereo") || audio.contains("mono"));
            }
            self.audio = true;
        }
        let Some((_, video)) = line.split_once(": Video: ") else {
            return;
        };
        if !self.codec.is_empty() {
            return;
        }
        self.codec = video
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .trim_end_matches(',')
            .to_owned();
        self.hdr = video.contains("smpte2084") || video.contains("arib-std-b67");
        self.yuv8 = video.contains("yuv420p(") || video.contains("yuv420p,");
        self.yuv10 = video.contains("yuv420p10le");
        for item in video.split(',').map(str::trim) {
            if let Some(value) = item.strip_suffix(" fps") {
                self.fps = value
                    .parse::<f64>()
                    .ok()
                    .filter(|x| *x > 0. && x.is_finite())
                    .unwrap_or_default();
            }
            if let Some((w, h)) = item
                .split_whitespace()
                .next()
                .and_then(|v| v.split_once('x'))
                && let (Ok(w), Ok(h)) = (w.parse(), h.parse())
            {
                self.width = w;
                self.height = h;
            }
        }
    }

    // Keep small recordings small. The suggestion remains editable in decimal MB.
    pub fn suggested_mb(&self, source_bytes: u64) -> String {
        // Scale the suggestion with duration and pixel rate, then round down
        // to a convenient number. Long recordings need a larger budget.
        let pixels = f64::from(self.width) * f64::from(self.height);
        let fps = if self.fps == 0. {
            30.
        } else {
            self.fps.min(60.)
        };
        let mbps = (pixels * fps * 0.000_000_075).clamp(0.8, 13.2);
        let mb = (source_bytes as f64 * 0.6 / 1e6).min(self.seconds * mbps / 8.);
        if mb < 10. {
            format!("{:.2}", mb.max(0.01))
        } else {
            let step = if mb < 100. {
                1.
            } else if mb < 1000. {
                25.
            } else {
                100.
            };
            format!("{}", (mb / step).floor() * step)
        }
    }
}

async fn probe(bin: &Path, input: &Path) -> Result<Info, String> {
    let mut info = Info::default();
    let args = [
        "-hide_banner",
        "-nostdin",
        "-nostats",
        "-protocol_whitelist",
        "file,pipe",
        "-i",
        &input.to_string_lossy(),
        "-map",
        "0:V:0",
        "-map",
        "0:a:0?",
        "-c",
        "copy",
        "-frames:v",
        "1",
        "-f",
        "null",
        "-",
    ]
    .map(String::from);
    let result = process::run_streaming(
        bin,
        &args,
        &std::env::temp_dir(),
        Duration::from_secs(20),
        &[],
        |line| info.read(line),
    )
    .await
    .map_err(|e| e.message)?;
    if !result.ok() || info.codec.is_empty() {
        return Err(
            "Could not read the video stream. Check that the file contains playable video.".into(),
        );
    }
    if info.rotated {
        std::mem::swap(&mut info.width, &mut info.height);
    }
    Ok(info)
}

pub fn inspect(input: PathBuf) -> Receiver<Result<Info, String>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let result = (|| {
            let bin = ffmpeg(&Config::default())?;
            let input = std::path::absolute(input).map_err(|e| e.to_string())?;
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| e.to_string())?
                .block_on(probe(&bin, &input))
        })();
        let _ = tx.send(result);
    });
    rx
}

pub fn supports_hdr(target: &str) -> bool {
    matches!(
        target,
        "mp4" | "mov" | "m4v" | "mkv" | "ts" | "mts" | "m2ts" | "webm"
    )
}

pub fn compression_format(target: &str) -> bool {
    matches!(target, "mp4" | "mov" | "mkv" | "webm")
}

#[derive(Debug, Clone, Copy)]
pub struct Budget {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    video_kbps: u32,
    audio_kbps: u32,
}

pub fn budget(info: &Info, bytes: u64, source: u64, share: bool) -> Result<Budget, &'static str> {
    if info.seconds <= 0. || info.width < 2 || info.height < 2 {
        return Err("Compression needs a known duration and size.");
    }
    if bytes >= source {
        return Err("Choose a size smaller than the original.");
    }
    // Reserve space for the container and variations in single-pass rate control.
    let total = (bytes as f64 * 0.94 * 8. / info.seconds / 1000.) as u32;
    let audio_kbps = if !info.audio {
        0
    } else {
        (total / 10).clamp(64, 160)
    };
    let video_kbps = total.saturating_sub(audio_kbps);
    if video_kbps < 150 {
        return Err("Target too small for this duration.");
    }
    let hdr = info.hdr && !share;
    let (long, short) = match video_kbps {
        0..750 => (854., 480.),
        750..2500 => (1280., 720.),
        2500..8000 => (1920., 1080.),
        _ if hdr || video_kbps >= 18000 && !share => (3840., 2160.),
        _ => (2560., 1440.),
    };
    let (w, h) = (f64::from(info.width), f64::from(info.height));
    let factor = (long / w.max(h)).min(short / w.min(h)).min(1.);
    let even = |v: f64| ((v * factor * 0.5).round() as u32 * 2).max(2);
    let fps = info.fps.min(if video_kbps < 2500 { 30. } else { 60. });
    Ok(Budget {
        width: even(w),
        height: even(h),
        fps,
        video_kbps,
        audio_kbps,
    })
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
enum Engine {
    Nvidia,
    Intel,
    Amd,
    Cpu,
}

impl Engine {
    fn available() -> Vec<Self> {
        let ids = platform::display_adapters();
        let mut result = Vec::new();
        for (vendor, engine) in [
            ("VEN_10DE", Self::Nvidia),
            ("VEN_1002", Self::Amd),
            ("VEN_8086", Self::Intel),
        ] {
            if ids.iter().any(|id| id.contains(vendor)) {
                result.push(engine);
            }
        }
        result.push(Self::Cpu);
        result
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
enum Codec {
    Avc,
    Hevc,
    Web,
    Legacy,
}

struct Plan<'a> {
    info: &'a Info,
    target: &'a str,
    settings: VideoSettings,
    codec: Codec,
    hdr: bool,
    kbps: Option<u32>,
    audio_kbps: u32,
    remux: bool,
}

impl<'a> Plan<'a> {
    fn new(
        info: &'a Info,
        target: &'a str,
        mut settings: VideoSettings,
        source_bytes: u64,
        same_format: bool,
    ) -> Result<Self, String> {
        let hdr = info.hdr && !settings.share_sdr && supports_hdr(target);
        let codec = match target {
            "webm" => Codec::Web,
            _ if hdr => Codec::Hevc,
            "mp4" | "mkv" | "mov" | "m4v" | "ts" | "mts" | "m2ts" | "flv" | "f4v" => Codec::Avc,
            _ => Codec::Legacy,
        };
        let remux = !same_format
            && settings.target_bytes.is_none()
            && settings.width.is_none()
            && settings.height.is_none()
            && settings.mbps.is_none()
            && settings.fps.is_none()
            && !info.rotated
            && !settings.share_sdr
            && match codec {
                Codec::Avc => info.codec == "h264" && info.yuv8 && !info.hdr,
                Codec::Hevc => info.codec == "hevc" && info.yuv10,
                Codec::Web => matches!(info.codec.as_str(), "av1" | "vp9"),
                Codec::Legacy => false,
            };
        let mut kbps = settings.mbps.map(|n| (n * 1000.).round() as u32);
        let mut audio_kbps = 160;
        if let Some(bytes) = settings.target_bytes {
            if !compression_format(target) {
                return Err("Choose a compression format.".into());
            }
            let b = budget(info, bytes, source_bytes, settings.share_sdr)?;
            kbps = Some(b.video_kbps);
            audio_kbps = b.audio_kbps;
            if (b.width, b.height) != (info.width, info.height) {
                settings.width = Some(b.width);
                settings.height = Some(b.height);
            }
            if b.fps < info.fps {
                settings.fps = Some(b.fps);
            }
        }
        Ok(Self {
            info,
            target,
            settings,
            codec,
            hdr,
            kbps,
            audio_kbps,
            remux,
        })
    }

    fn tone_map(&self) -> bool {
        self.info.hdr && !self.hdr
    }

    // An encoder can exit successfully but leave a file with the wrong
    // depth or transfer characteristics. Read headers before publishing it.
    async fn validate(&self, bin: &Path, output: &Path) -> Result<(), String> {
        let actual = probe(bin, output).await?;
        if self.hdr && !(actual.hdr && actual.yuv10) {
            return Err(
                "The encoder could not preserve 10-bit HDR. Try another HDR format.".into(),
            );
        }
        if self.codec == Codec::Avc && (actual.codec != "h264" || !actual.yuv8 || actual.hdr) {
            return Err("The video did not pass the 8-bit H.264 compatibility check.".into());
        }
        if self.info.audio && !self.settings.mute && !actual.audio {
            return Err("The exported file is missing its audio track.".into());
        }
        Ok(())
    }

    fn can_use_cuda(&self) -> bool {
        !self.info.rotated
            && self.settings.width.is_none()
            && self.settings.height.is_none()
            && !self.tone_map()
            && if self.hdr {
                self.info.yuv10
            } else {
                self.info.yuv8
            }
    }

    fn label(&self, engine: Engine) -> String {
        if self.remux {
            return "Copying compatible video without re-encoding".into();
        }
        let codec = match self.codec {
            Codec::Avc => "H.264",
            Codec::Hevc => "HEVC",
            Codec::Web if engine == Engine::Cpu => "VP9",
            Codec::Web => "AV1",
            Codec::Legacy => "Video",
        };
        let encoder = match engine {
            Engine::Cpu => "CPU",
            _ if self.codec == Codec::Legacy => "GPU decode",
            Engine::Nvidia => "NVIDIA NVENC",
            Engine::Intel => "Intel Quick Sync",
            Engine::Amd => "AMD AMF",
        };
        let range = if self.hdr {
            "10-bit HDR"
        } else if self.tone_map() {
            "HDR → SDR"
        } else {
            "SDR"
        };
        format!("{encoder}  ·  {codec}  ·  {range}")
    }

    fn filter(&self, gpu: bool, pixel: &str) -> String {
        let (width, height) = (self.settings.width, self.settings.height);
        let resize = width.is_some() || height.is_some();
        if gpu {
            let mut filter = format!("libplacebo=format={pixel}");
            if resize {
                let w = width.map_or("-2".into(), |n| n.to_string());
                let h = height.map_or("-2".into(), |n| n.to_string());
                filter.push_str(&format!(":w={w}:h={h}:normalize_sar=1"));
            } else if !self.info.width.is_multiple_of(2) || !self.info.height.is_multiple_of(2) {
                filter.push_str(":w=ceil(iw/2)*2:h=ceil(ih/2)*2");
            }
            if self.tone_map() {
                filter.push_str(":colorspace=bt709:color_primaries=bt709:color_trc=bt709:range=tv:tonemapping=bt.2390");
            }
            return filter;
        }
        let mut filters = Vec::new();
        if self.tone_map() {
            // The bundled swscale handles transfer and gamut conversion on the CPU.
            filters.push("scale=out_transfer=bt709:out_primaries=bt709:out_color_matrix=bt709:out_range=tv:intent=perceptual".to_owned());
        }
        match (width,height) {
            (Some(w), Some(h)) => filters.push(format!("scale={w}:{h}:force_original_aspect_ratio=decrease:force_divisible_by=2:reset_sar=1,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2")),
            (Some(w), None) => filters.push(format!("scale={w}:-2:reset_sar=1")),
            (None, Some(h)) => filters.push(format!("scale=-2:{h}:reset_sar=1")),
            _ if !self.info.width.is_multiple_of(2) || !self.info.height.is_multiple_of(2) => filters.push("pad=ceil(iw/2)*2:ceil(ih/2)*2".into()),
            _ => {}
        }
        filters.push(format!("format={pixel}"));
        filters.join(",")
    }

    fn video_args(&self, args: &mut Vec<String>, engine: Engine, decode: Decode) {
        if self.remux {
            add(args, ["-c:v", "copy"]);
            return;
        }
        let hw = engine != Engine::Cpu && self.codec != Codec::Legacy;
        if decode != Decode::Cuda {
            let pixel = match (hw, self.hdr) {
                (true, true) => "p010le",
                (true, false) => "nv12",
                (false, true) => "yuv420p10le",
                (false, false) => "yuv420p",
            };
            add(
                args,
                [
                    "-vf",
                    &self.filter(decode == Decode::Vulkan, pixel),
                    "-pix_fmt",
                    pixel,
                ],
            );
        }
        if let Some(fps) = self.settings.fps {
            add(args, ["-r", &fps.to_string()]);
        }
        if self.tone_map() {
            add(
                args,
                [
                    "-colorspace",
                    "bt709",
                    "-color_primaries",
                    "bt709",
                    "-color_trc",
                    "bt709",
                    "-color_range",
                    "tv",
                ],
            );
        }
        if let Some(rate) = self.kbps {
            add(args, ["-b:v", &format!("{rate}k")]);
            if self.settings.target_bytes.is_some() {
                add(
                    args,
                    [
                        "-maxrate",
                        &format!("{}k", rate * 103 / 100),
                        "-bufsize",
                        &format!("{}k", rate * 2),
                    ],
                );
            }
        }
        if self.codec == Codec::Legacy {
            let encoder = match self.target {
                "mpeg" | "vob" => "mpeg2video",
                "ogv" => "libtheora",
                "avi" => "mpeg4",
                _ => "wmv2",
            };
            add(args, ["-c:v", encoder]);
            if self.kbps.is_none() {
                add(args, ["-q:v", if self.target == "ogv" { "7" } else { "4" }]);
            }
            return;
        }
        if hw {
            let name = match self.codec {
                Codec::Hevc => "hevc",
                Codec::Web => "av1",
                _ => "h264",
            };
            match engine {
                Engine::Nvidia => {
                    add(
                        args,
                        [
                            "-c:v",
                            &format!("{name}_nvenc"),
                            "-preset",
                            "p3",
                            "-rc",
                            "vbr",
                            "-spatial-aq",
                            "1",
                            "-multipass",
                            "qres",
                        ],
                    );
                    if self.kbps.is_none() {
                        add(args, ["-cq", "23", "-b:v", "0"]);
                    }
                }
                Engine::Intel => {
                    add(args, ["-c:v", &format!("{name}_qsv"), "-preset", "fast"]);
                    if self.kbps.is_none() {
                        add(args, ["-global_quality", "23"]);
                    }
                }
                Engine::Amd => {
                    add(
                        args,
                        ["-c:v", &format!("{name}_amf"), "-quality", "balanced"],
                    );
                    if self.kbps.is_none() {
                        add(args, ["-rc", "cqp", "-qp_i", "21", "-qp_p", "23"]);
                    }
                }
                Engine::Cpu => unreachable!(),
            }
        } else if self.codec == Codec::Web {
            add(
                args,
                [
                    "-c:v",
                    "libvpx-vp9",
                    "-cpu-used",
                    "4",
                    "-row-mt",
                    "1",
                    "-tile-columns",
                    "2",
                ],
            );
            if self.kbps.is_none() {
                add(args, ["-crf", "30", "-b:v", "0"]);
            }
        } else {
            let encoder = if self.hdr { "libx265" } else { "libx264" };
            add(args, ["-c:v", encoder, "-preset", "veryfast"]);
            if self.kbps.is_none() {
                add(args, ["-crf", "22"]);
            }
        }
        if self.codec == Codec::Avc {
            add(args, ["-profile:v", "high"]);
        }
        if self.codec == Codec::Hevc {
            add(args, ["-profile:v", "main10"]);
        }
    }

    fn args(&self, input: &Path, output: &Path, engine: Engine, decode: Decode) -> Vec<String> {
        let mut args = common_args();
        match decode {
            Decode::Cuda => add(
                &mut args,
                ["-hwaccel", "cuda", "-hwaccel_output_format", "cuda"],
            ),
            Decode::Vulkan => add(
                &mut args,
                [
                    "-init_hw_device",
                    "vulkan=vk:0",
                    "-filter_hw_device",
                    "vk",
                    "-hwaccel",
                    "vulkan",
                    "-hwaccel_output_format",
                    "vulkan",
                ],
            ),
            Decode::D3d => add(&mut args, ["-hwaccel", "d3d11va"]),
            Decode::Software => {}
        }
        add(&mut args, ["-i", &input.to_string_lossy(), "-map", "0:V:0"]);
        self.video_args(&mut args, engine, decode);
        if self.settings.mute || !self.info.audio {
            add(&mut args, ["-an"]);
        } else {
            add(&mut args, ["-map", "0:a:0?"]);
            if matches!(self.target, "m2ts" | "mts" | "vob") {
                add(&mut args, ["-c:a", "ac3", "-ar", "48000", "-b:a", "384k"]);
            } else if self.codec != Codec::Legacy {
                if self.info.aac && self.settings.target_bytes.is_none() && self.codec != Codec::Web
                {
                    add(&mut args, ["-c:a", "copy"]);
                } else {
                    let encoder = if self.codec == Codec::Web {
                        "libopus"
                    } else {
                        "aac"
                    };
                    add(
                        &mut args,
                        [
                            "-c:a",
                            encoder,
                            "-ac",
                            "2",
                            "-b:a",
                            &format!("{}k", self.audio_kbps),
                        ],
                    );
                }
            }
        }
        if matches!(self.target, "mts" | "m2ts") {
            add(&mut args, ["-f", "mpegts", "-mpegts_m2ts_mode", "1"]);
        }
        if matches!(self.target, "mp4" | "mov" | "m4v" | "f4v") {
            if self.target == "m4v" {
                add(&mut args, ["-f", "mp4"]);
            }
            if self.codec == Codec::Hevc {
                add(&mut args, ["-tag:v", "hvc1"]);
            }
            add(&mut args, ["-movflags", "+faststart"]);
        }
        args.push(output.to_string_lossy().into_owned());
        args
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Decode {
    Cuda,
    Vulkan,
    D3d,
    Software,
}

fn add<const N: usize>(args: &mut Vec<String>, values: [&str; N]) {
    args.extend(values.map(String::from));
}

fn common_args() -> Vec<String> {
    // -y can only replace a failed attempt in the job's private staging directory.
    [
        "-y",
        "-nostdin",
        "-hide_banner",
        "-nostats",
        "-progress",
        "pipe:1",
        "-protocol_whitelist",
        "file,pipe",
    ]
    .map(String::from)
    .into()
}

fn failure(stderr: &str) -> String {
    let detail = stderr
        .lines()
        .find(|line| {
            let s = line.to_ascii_lowercase();
            [
                "no space left",
                "permission denied",
                "invalid data",
                "not supported",
                "incorrect",
                "unknown encoder",
                "could not open",
                "error while",
            ]
            .iter()
            .any(|key| s.contains(key))
        })
        .unwrap_or("Try a different format or adjust the video settings.");
    format!(
        "Could not export. {}",
        detail.chars().take(190).collect::<String>()
    )
}

pub async fn export(
    cfg: &Config,
    input: &Path,
    target: &str,
    stage: &Path,
    settings: VideoSettings,
    notify: impl Fn(Event) + Send + Sync,
) -> Result<PathBuf, String> {
    let fmt = formats::matrix()
        .media
        .get(target)
        .ok_or("Choose a media format.")?;
    let bin = ffmpeg(cfg)?;
    let input = std::path::absolute(input).map_err(|e| e.to_string())?;
    let video = fmt.kind == "video";
    let info = if video {
        Some(probe(&bin, &input).await?)
    } else {
        None
    };
    let mut name = input
        .file_stem()
        .ok_or("The input file has no name.")?
        .to_os_string();
    if settings.target_bytes.is_some() {
        name.push(if settings.share_sdr {
            " (share SDR)"
        } else if info.as_ref().is_some_and(|v| v.hdr) {
            " (compressed HDR)"
        } else {
            " (compressed)"
        });
    }
    name.push(&fmt.extension);
    let output = std::path::absolute(stage.join(name)).map_err(|e| e.to_string())?;
    let run = async |args: Vec<String>| {
        let mut parser = media::FfmpegProgress::default();
        process::run_streaming(&bin, &args, stage, cfg.media_timeout, &[], |line| {
            if let Some(fraction) = parser.feed(line) {
                notify(Event::Progress(fraction));
            }
        })
        .await
        .map_err(|e| e.message)
    };

    let Some(info) = info else {
        let mut args = common_args();
        add(&mut args, ["-i", &input.to_string_lossy(), "-map", "0:a:0"]);
        let source = formats::extension_of(&input);
        if matches!(
            (source.as_ref(), target),
            (".aac" | ".m4a" | ".m4b", "aac" | "m4a" | "m4b")
        ) {
            add(&mut args, ["-c:a", "copy"]);
            args.push(output.to_string_lossy().into_owned());
            if run(args.clone()).await?.ok() {
                return Ok(output);
            }
            args.truncate(args.len() - 3);
        }
        args.push(output.to_string_lossy().into_owned());
        let result = run(args).await?;
        return if result.ok() {
            Ok(output)
        } else {
            Err(failure(&result.stderr))
        };
    };

    let size = input.metadata().map_err(|e| e.to_string())?.len();
    let same = formats::extension_of(&input) == fmt.extension;
    let mut plan = Plan::new(&info, target, settings, size, same)?;
    if plan.remux {
        notify(Event::Encoding(plan.label(Engine::Cpu)));
        if run(plan.args(&input, &output, Engine::Cpu, Decode::Software))
            .await?
            .ok()
            && plan.validate(&bin, &output).await.is_ok()
        {
            return Ok(output);
        }
        plan.remux = false;
    }

    // Decoder and encoder support vary independently. Retry without GPU filters
    // before falling back to a software encoder. Keep every attempt private.
    for (index, engine) in Engine::available().into_iter().enumerate() {
        let attempts: &[Decode] = match engine {
            Engine::Cpu => &[Decode::Software],
            _ if plan.codec == Codec::Legacy && index > 0 => continue,
            _ if plan.codec == Codec::Legacy
                && (plan.tone_map()
                    || plan.settings.width.is_some()
                    || plan.settings.height.is_some()) =>
            {
                &[Decode::Vulkan, Decode::D3d]
            }
            _ if plan.codec == Codec::Legacy => &[Decode::D3d],
            Engine::Nvidia if plan.can_use_cuda() => &[Decode::Cuda, Decode::Software],
            _ => &[Decode::Vulkan, Decode::Software],
        };
        for &decode in attempts {
            notify(Event::Encoding(plan.label(engine)));
            let result = run(plan.args(&input, &output, engine, decode)).await?;
            if !result.ok() {
                if engine == Engine::Cpu || result.stderr.contains("No space left") {
                    return Err(failure(&result.stderr));
                }
                continue;
            }
            if let Some(limit) = settings.target_bytes {
                let actual = || {
                    output
                        .metadata()
                        .map(|m| m.len())
                        .map_err(|e| e.to_string())
                };
                let bytes = actual()?;
                if bytes > limit {
                    notify(Event::Encoding(
                        "Refining bitrate to fit the target size".into(),
                    ));
                    let ratio = limit as f64 / bytes as f64;
                    plan.kbps = plan.kbps.map(|v| (f64::from(v) * ratio * 0.91) as u32);
                    let retry = run(plan.args(&input, &output, engine, decode)).await?;
                    if !retry.ok() {
                        return Err(failure(&retry.stderr));
                    }
                    if actual()? > limit {
                        return Err(
                            "Could not fit the full clip. Choose a larger target size.".into()
                        );
                    }
                }
            }
            match plan.validate(&bin, &output).await {
                Ok(()) => return Ok(output),
                Err(e) if engine == Engine::Cpu => return Err(e),
                Err(_) => continue,
            }
        }
    }
    Err("No compatible video encoder was available.".into())
}

#[cfg(test)]
mod tests;
