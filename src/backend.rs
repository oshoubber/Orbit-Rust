use converter_core::{Config, ConvertOptions, formats, media, progress::Progress};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{self, Receiver},
    },
    time::Instant,
};

/// Configure the upstream resolver before the window or export workers start.
pub fn use_packaged_ffmpeg() {
    let Some(path) = std::env::current_exe().ok().and_then(|exe| {
        Some(
            exe.parent()?
                .join("engines")
                .join("ffmpeg")
                .join("ffmpeg.exe"),
        )
    }) else {
        return;
    };
    if path.is_file() && std::env::var_os("CONVERTER_BIN_FFMPEG").is_none() {
        // This Windows-only app sets the process-local override during startup.
        unsafe {
            std::env::set_var("CONVERTER_BIN_FFMPEG", path);
        }
    }
}

#[derive(Clone)]
pub struct Target {
    pub id: String,
    pub label: String,
    pub ext: String,
}

#[derive(Clone, Copy, Default, PartialEq)]
pub struct VideoSettings {
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps: Option<f64>,
    pub mbps: Option<f64>,
    pub mute: bool,
}

pub fn is_video(path: &Path) -> bool {
    let ext = formats::extension_of(path);
    formats::matrix()
        .media
        .get(ext.trim_start_matches('.'))
        .is_some_and(|f| f.kind == "video")
}

pub fn targets(path: &Path) -> Vec<Target> {
    let ext = formats::extension_of(path);
    let matrix = formats::matrix();
    if media::is_media_extension(&ext) {
        let mut ids = media::media_targets_for(&ext);
        if is_video(path) {
            ids.push(ext.trim_start_matches('.'));
            ids.sort_unstable();
        }
        return ids
            .into_iter()
            .map(|id| {
                let f = &matrix.media[id];
                Target {
                    id: id.into(),
                    label: f.label.clone(),
                    ext: f.extension.clone(),
                }
            })
            .collect();
    }
    formats::targets_for(&ext)
        .iter()
        .filter_map(|id| matrix.targets.get(id))
        .map(|f| Target {
            id: f.id.clone(),
            label: f.label.clone(),
            ext: f.extension.clone(),
        })
        .collect()
}

pub enum Event {
    Progress(f32),
    Done(Result<PathBuf, String>),
}
pub struct Job {
    pub started: Instant,
    pub events: Receiver<Event>,
    pub fraction: Option<f32>,
}

pub fn start(input: PathBuf, target: String, dest: Option<PathBuf>, video: VideoSettings) -> Job {
    let (tx, events) = mpsc::channel();
    std::thread::spawn(move || {
        let progress = tx.clone();
        let result = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())
            .and_then(|rt| {
                rt.block_on(export(&input, &target, dest.as_deref(), video, move |v| {
                    let _ = progress.send(Event::Progress(v));
                }))
            });
        let _ = tx.send(Event::Done(result));
    });
    Job {
        started: Instant::now(),
        events,
        fraction: None,
    }
}

async fn export(
    input: &Path,
    target: &str,
    destination: Option<&Path>,
    video: VideoSettings,
    on_progress: impl Fn(f32) + Send + Sync + 'static,
) -> Result<PathBuf, String> {
    let folder = destination
        .or_else(|| input.parent())
        .ok_or("The source folder could not be found.")?;
    // Produce the entire file before publishing it. A concurrent export cannot overwrite an existing file.
    let stage = tempfile::Builder::new()
        .prefix(".orbit-")
        .tempdir_in(folder)
        .map_err(|e| format!("Cannot write to this folder: {e}"))?;
    let cfg = Config {
        temp_root: stage.path().join("work"),
        ..Config::default()
    };
    let opts = ConvertOptions {
        out_dir: Some(stage.path().into()),
        ..Default::default()
    };
    let ext = formats::extension_of(input);
    let produced = if is_video(input)
        && (video != VideoSettings::default() || ext.trim_start_matches('.') == target)
    {
        export_video(&cfg, input, target, stage.path(), video, on_progress).await?
    } else if media::is_media_extension(&ext) {
        let cb = Arc::new(move |p| {
            if let Progress::Fraction(f) = p {
                on_progress(f);
            }
        });
        media::convert_media(&cfg, input, target, opts, cb)
            .await
            .map_err(|e| e.message)?
    } else {
        converter_core::convert_file(&cfg, input, target, opts)
            .await
            .map_err(|e| e.message)?
            .into_iter()
            .next()
            .ok_or("The engine returned no output file.")?
    };
    if produced.metadata().map_err(|e| e.to_string())?.len() == 0 {
        return Err("The engine returned an empty file.".into());
    }
    let name = produced.file_name().ok_or("The output has no filename.")?;
    let stem = produced.file_stem().unwrap_or(name).to_string_lossy();
    let suffix = produced
        .extension()
        .map(|s| format!(".{}", s.to_string_lossy()))
        .unwrap_or_default();
    let mut file = tempfile::TempPath::try_from_path(&produced).map_err(|e| e.to_string())?;
    for n in 0.. {
        let out = if n == 0 {
            folder.join(name)
        } else {
            folder.join(format!("{stem} ({n}){suffix}"))
        };
        match file.persist_noclobber(&out) {
            Ok(()) => return Ok(out),
            Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => file = e.path,
            Err(e) => return Err(format!("Could not save the result: {}", e.error)),
        }
    }
    unreachable!()
}

async fn export_video(
    cfg: &Config,
    input: &Path,
    target: &str,
    stage: &Path,
    settings: VideoSettings,
    on_progress: impl Fn(f32) + Send,
) -> Result<PathBuf, String> {
    let fmt = formats::matrix()
        .media
        .get(target)
        .filter(|f| f.kind == "video")
        .ok_or("Choose a video output format.")?;
    let ffmpeg = converter_core::engines::resolve(
        converter_core::engines::tool("ffmpeg").unwrap(),
        cfg,
        None,
    )
    .ok_or("Orbit could not find the bundled FFmpeg executable.")?;
    let input = std::path::absolute(input).map_err(|e| e.to_string())?;
    let mut name = input
        .file_stem()
        .ok_or("The input file has no name.")?
        .to_os_string();
    name.push(&fmt.extension);
    let output = std::path::absolute(stage.join(name)).map_err(|e| e.to_string())?;
    let mut args: Vec<String> = ["-nostdin", "-nostats", "-progress", "pipe:1", "-i"]
        .map(String::from)
        .into();
    args.push(input.to_string_lossy().into_owned());
    if let Some(filter) = resolution_filter(settings.width, settings.height) {
        args.extend(["-vf".into(), filter]);
    }
    if let Some(fps) = settings.fps {
        args.extend(["-r".into(), fps.to_string()]);
    }
    if let Some(mbps) = settings.mbps {
        args.extend(["-b:v".into(), format!("{}k", (mbps * 1000.).round() as u64)]);
    }
    if settings.mute {
        args.push("-an".into());
    }
    args.push(output.to_string_lossy().into_owned());
    let mut parser = media::FfmpegProgress::default();
    converter_core::process::run_streaming(
        &ffmpeg,
        &args,
        stage,
        cfg.media_timeout,
        &[],
        move |line| {
            if let Some(fraction) = parser.feed(line) {
                on_progress(fraction);
            }
        },
    )
    .await
    .map_err(|err| err.message)?
    .require_ok("ffmpeg")
    .map_err(|err| err.message)?;
    Ok(output)
}

fn resolution_filter(width: Option<u32>, height: Option<u32>) -> Option<String> {
    match (width, height) {
        (None, None) => None,
        (Some(w), None) => Some(format!("scale={w}:-2:reset_sar=1")),
        (None, Some(h)) => Some(format!("scale=-2:{h}:reset_sar=1")),
        (Some(w), Some(h)) => Some(format!(
            "scale={w}:{h}:force_original_aspect_ratio=decrease:force_divisible_by=2:reset_sar=1,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mixed_format_exports_and_safe_names() {
        let root = tempfile::tempdir().unwrap();
        let input = root.path().join("sample.json");
        std::fs::write(&input, r#"[{"name":"Orbit","value":42}]"#).unwrap();
        assert!(targets(&input).iter().any(|t| t.id == "csv"));
        assert!(targets(Path::new("clip.mov")).iter().any(|t| t.id == "mp4"));
        assert!(
            targets(Path::new("sound.wav"))
                .iter()
                .any(|t| t.id == "flac")
        );
        assert!(targets(Path::new("none.unrecognized")).is_empty());
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let go = |dest: Option<&Path>| {
            rt.block_on(export(
                &input,
                "csv",
                dest,
                VideoSettings::default(),
                |_| {},
            ))
            .unwrap()
        };
        let first = go(None);
        assert_eq!(first, root.path().join("sample.csv"));
        assert!(std::fs::read_to_string(first).unwrap().contains("Orbit"));
        assert_eq!(go(None), root.path().join("sample (1).csv"));
        let other = tempfile::tempdir().unwrap();
        assert_eq!(go(Some(other.path())), other.path().join("sample.csv"));
    }
}
