use super::*;

#[test]
#[ignore = "requires CONVERTER_BIN_FFMPEG set to the bundled FFmpeg"]
fn media_round_trip() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(check_formats());
}

async fn check_formats() {
    let cfg = Config::default();
    let bin = ffmpeg(&cfg).unwrap();
    let root = tempfile::tempdir().unwrap();
    let stage = tempfile::tempdir_in(root.path()).unwrap();
    let source = root.path().join("sample video.mp4");
    let synthetic = [
        "-loglevel",
        "error",
        "-f",
        "lavfi",
        "-i",
        concat!(
            "testsrc2=size=640x360:rate=30,format=yuv420p10le,",
            "setparams=color_primaries=bt2020:colorspace=bt2020nc:color_trc=smpte2084"
        ),
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=110:sample_rate=48000",
        "-t",
        "2",
        "-c:v",
        "libx265",
        "-preset",
        "ultrafast",
        "-pix_fmt",
        "yuv420p10le",
        "-c:a",
        "aac",
        &source.to_string_lossy(),
    ]
    .map(String::from);
    process::run(&bin, &synthetic, root.path(), Duration::from_secs(30))
        .await
        .unwrap()
        .require_ok("sample")
        .unwrap();
    let info = probe(&bin, &source).await.unwrap();
    assert!(info.hdr && info.audio);
    for target in crate::backend::targets(&source) {
        let id = target.id.as_str();
        let settings = VideoSettings {
            width: Some(480),
            height: Some(270),
            ..Default::default()
        };
        let file = export(&cfg, &source, id, stage.path(), settings, |event| {
            if let Event::Encoding(label) = event {
                println!("{id}: {label}");
            }
        })
        .await
        .unwrap_or_else(|e| panic!("{id}: {e}"));
        let result = probe(&bin, &file).await.unwrap();
        assert_eq!(result.hdr, supports_hdr(id), "{id}: {result:?}");
        assert_eq!((result.width, result.height), (480, 270), "{id}");
        assert!(result.audio, "{id}: missing audio");
        let args = [
            "-loglevel",
            "error",
            "-xerror",
            "-i",
            &file.to_string_lossy(),
            "-f",
            "null",
            "-",
        ]
        .map(String::from);
        process::run(&bin, &args, stage.path(), Duration::from_secs(30))
            .await
            .unwrap()
            .require_ok(id)
            .unwrap();
    }
    let remux = export(
        &cfg,
        &source,
        "mkv",
        stage.path(),
        VideoSettings::default(),
        |_| {},
    )
    .await
    .unwrap();
    let result = probe(&bin, &remux).await.unwrap();
    assert!(result.hdr && result.audio && result.codec == "hevc");
    assert_eq!((result.width, result.height), (640, 360));

    let audio = root.path().join("sound.wav");
    let args = [
        "-i",
        &source.to_string_lossy(),
        "-vn",
        &audio.to_string_lossy(),
    ]
    .map(String::from);
    process::run(&bin, &args, root.path(), Duration::from_secs(30))
        .await
        .unwrap()
        .require_ok("audio sample")
        .unwrap();
    for target in formats::matrix()
        .media
        .values()
        .filter(|fmt| fmt.kind == "audio")
    {
        let id = target.id.as_str();
        let file = export(
            &cfg,
            &audio,
            id,
            stage.path(),
            VideoSettings::default(),
            |_| {},
        )
        .await
        .unwrap_or_else(|e| panic!("{id}: {e}"));
        let check = [
            "-loglevel",
            "error",
            "-xerror",
            "-i",
            &file.to_string_lossy(),
            "-map",
            "0:a:0",
            "-f",
            "null",
            "-",
        ]
        .map(String::from);
        process::run(&bin, &check, stage.path(), Duration::from_secs(30))
            .await
            .unwrap()
            .require_ok(id)
            .unwrap();
    }
    for id in ["mp4", "mkv", "mov", "webm"] {
        let settings = VideoSettings {
            target_bytes: Some(110_000),
            ..Default::default()
        };
        let file = export(&cfg, &source, id, stage.path(), settings, |_| {})
            .await
            .unwrap_or_else(|e| panic!("{id}: {e}"));
        assert!(file.metadata().unwrap().len() <= 110_000);
        let result = probe(&bin, &file).await.unwrap();
        assert!(result.hdr && result.audio);
        assert!((result.seconds - info.seconds).abs() < 0.1);
    }
    for share_sdr in [false, true] {
        let settings = VideoSettings {
            share_sdr,
            mute: true,
            fps: Some(24.),
            ..Default::default()
        };
        let plan = Plan::new(&info, "mp4", settings, 100_000_000, true).unwrap();
        let out = stage.path().join("software.mp4");
        let args = plan.args(&source, &out, Engine::Cpu, Decode::Software);
        process::run(&bin, &args, stage.path(), Duration::from_secs(30))
            .await
            .unwrap()
            .require_ok("software")
            .unwrap();
        let result = probe(&bin, &out).await.unwrap();
        assert_eq!(result.hdr, !share_sdr);
        assert_eq!(result.fps, 24.);
        assert!(!result.audio);
        if share_sdr {
            assert!(result.yuv8 && result.codec == "h264");
        } else {
            assert!(result.yuv10 && result.codec == "hevc");
        }
    }
}

fn hdr_input() -> Info {
    let mut input = Info::default();
    input.read("  Duration: 00:04:13.83, start: 0.000000, bitrate: 64614 kb/s");
    input.read("Stream #0:0[0x1](und): Video: hevc (Main 10) (hvc1 / 0x31637668), yuv420p10le(pc, bt2020nc/bt2020/smpte2084), 3440x1440 [SAR 1:1 DAR 43:18], 60 fps, 60 tbr");
    input.read("Stream #0:1(und): Audio: aac (LC), 48000 Hz, stereo, fltp");
    input
}

#[test]
fn pq_and_hlg_are_hdr_but_bit_depth_alone_is_not() {
    let info = hdr_input();
    assert!(info.hdr && info.audio && info.aac && info.yuv10);
    assert_eq!((info.width, info.height, info.fps), (3440, 1440, 60.));
    assert_eq!(info.seconds, 253.83);
    for (trc, expected) in [("arib-std-b67", true), ("bt709", false)] {
        let mut info = Info::default();
        info.read("Stream #0:0: Video: mjpeg, yuv420p, 200x200 (attached pic)");
        info.read(&format!(
            "Stream #0:1: Video: av1, yuv420p10le(tv, bt2020nc/bt2020/{trc}), 720x1280, 29.97 fps"
        ));
        assert_eq!(info.hdr, expected);
        assert_eq!(info.fps, 29.97);
    }
}

#[test]
fn compression_budget_keeps_aspect_and_reserves_audio() {
    let mut info = hdr_input();
    let source = 2_000_000_000;
    assert_eq!(info.suggested_mb(source), "400");
    let plan = budget(&info, 400_000_000, source, false).unwrap();
    assert_eq!((plan.width, plan.height, plan.fps), (3440, 1440, 60.));
    assert_eq!(plan.audio_kbps, 160);
    assert!((11_000..12_000).contains(&plan.video_kbps));
    let share = budget(&info, 400_000_000, source, true).unwrap();
    assert_eq!((share.width, share.height, share.fps), (2560, 1072, 60.));
    assert!(budget(&info, source, source, false).is_err());
    assert!(budget(&info, 1_000_000, source, false).is_err());
    info.width = 1080;
    info.height = 1920;
    info.fps = 23.976;
    info.audio = false;
    let small = budget(&info, 50_000_000, source, false).unwrap();
    assert_eq!(
        (small.width, small.height, small.fps, small.audio_kbps),
        (720, 1280, 23.976, 0)
    );
    info.seconds = 0.;
    assert!(budget(&info, 100_000_000, source, false).is_err());
}

#[test]
fn hdr_is_not_encoded_as_high_10_avc() {
    let info = hdr_input();
    for target in ["mp4", "mov", "m4v", "mkv", "ts", "mts", "m2ts", "webm"] {
        let plan = Plan::new(&info, target, VideoSettings::default(), 1000, true).unwrap();
        assert!(plan.hdr && !plan.tone_map());
        for engine in [Engine::Nvidia, Engine::Intel, Engine::Amd, Engine::Cpu] {
            let args = plan
                .args(
                    Path::new("in.mp4"),
                    Path::new("out"),
                    engine,
                    Decode::Software,
                )
                .join(" ");
            assert!(!args.contains("h264") && !args.contains("x264") && !args.contains("bt709"));
            assert!(args.contains("p010le") || args.contains("yuv420p10le"));
        }
    }
    let settings = VideoSettings {
        share_sdr: true,
        ..Default::default()
    };
    let plan = Plan::new(&info, "mp4", settings, 1000, true).unwrap();
    let args = plan
        .args(
            Path::new("in"),
            Path::new("out"),
            Engine::Nvidia,
            Decode::Vulkan,
        )
        .join(" ");
    for option in [
        "h264_nvenc",
        "libplacebo",
        "tonemapping=bt.2390",
        "-color_trc bt709",
        "-pix_fmt nv12",
        "+faststart",
    ] {
        assert!(args.contains(option), "{option} missing");
    }
    let args = plan
        .args(
            Path::new("in"),
            Path::new("out"),
            Engine::Cpu,
            Decode::Software,
        )
        .join(" ");
    assert!(
        args.contains("out_transfer=bt709")
            && args.contains("libx264")
            && args.contains("-pix_fmt yuv420p")
    );
}

#[test]
fn remux_only_when_no_video_changes_are_requested() {
    let info = hdr_input();
    let settings = VideoSettings::default();
    assert!(
        Plan::new(&info, "mkv", settings, 1000, false)
            .unwrap()
            .remux
    );
    assert!(!Plan::new(&info, "mp4", settings, 1000, true).unwrap().remux);
    for setting in [
        VideoSettings {
            width: Some(1280),
            ..settings
        },
        VideoSettings {
            fps: Some(30.),
            ..settings
        },
        VideoSettings {
            mbps: Some(12.),
            ..settings
        },
        VideoSettings {
            share_sdr: true,
            ..settings
        },
        VideoSettings {
            target_bytes: Some(10_000_000),
            ..settings
        },
    ] {
        assert!(
            !Plan::new(&info, "mov", setting, 30_000_000, false)
                .unwrap()
                .remux
        );
    }
}
