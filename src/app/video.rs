use super::*;

impl App {
    pub(super) fn change_mode(&mut self, compress: bool) {
        if !self.video_source || self.compress == compress {
            return;
        }
        let Some(path) = self.input.as_ref() else {
            return;
        };
        let current = self.options.get(self.selected).map(|t| t.id.clone());
        self.options = backend::targets(path);
        if compress {
            self.options
                .retain(|target| encoding::compression_format(&target.id));
        }
        self.selected = self
            .options
            .iter()
            .position(|t| Some(&t.id) == current.as_ref())
            .or_else(|| self.options.iter().position(|t| t.id == "mp4"))
            .unwrap_or(0);
        self.compress = compress;
        self.focus = 5;
        self.menu_anim = 0.;
        self.output = None;
        self.error = None;
    }
    pub(super) fn hdr_choice(&self) -> bool {
        self.info.as_ref().is_some_and(|i| i.hdr)
            && self
                .options
                .get(self.selected)
                .is_some_and(|t| encoding::supports_hdr(&t.id))
    }
    pub(super) fn target_size(&self) -> Option<u64> {
        self.size_mb
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && *v > 0.)
            .map(|n| (n * 1e6).round() as u64)
    }
    pub(super) fn estimate(&self) -> Result<encoding::Budget, &'static str> {
        let info = self.info.as_ref().ok_or("Waiting for video details")?;
        let bytes = self.target_size().ok_or("Enter a target size in MB.")?;
        encoding::budget(info, bytes, self.input_size, self.share_sdr)
    }
    pub(super) fn can_export(&self) -> bool {
        !self.options.is_empty()
            && (!self.video_source || self.info.is_some())
            && (!self.compress || self.estimate().is_ok())
    }
    pub(super) fn step_size(&mut self, up: bool) {
        let current = self.size_mb.parse::<f64>().unwrap_or_default();
        let step = if current >= 100. {
            25.
        } else if current >= 10. {
            5.
        } else if current >= 1. {
            1.
        } else {
            0.1
        };
        let value = if up { current + step } else { current - step };
        self.size_mb = format!("{}", (value * 100.).round().max(1.) / 100.);
        self.focus = 6;
        self.replace_size = true;
        self.output = None;
        self.error = None;
    }
    // Both switches use a sliding background. Text stays on the same pixels.
    pub(super) fn segments(&mut self, area: Rect, range: bool, enabled: bool) {
        let (active, motion, focus, labels) = if range {
            (self.share_sdr, &mut self.range_anim, 7, ["HDR", "SDR"])
        } else {
            (
                self.compress,
                &mut self.mode_anim,
                5,
                ["Convert", "Compress"],
            )
        };
        ease(motion, active as u8 as f32, 16.);
        let focused = self.key_focus && self.focus == focus;
        let edge = if focused {
            rgb(0xbba0f5)
        } else {
            rgb(0x393449)
        };
        boxy(area, 10., edge, rgb(0x101019));
        let w = (area.w - 6.) * 0.5;
        let indicator = Rect::new(area.x + 3. + w * *motion, area.y + 3., w, area.h - 6.);
        let color = if range { rgb(0x2a263b) } else { rgb(0x39304e) };
        boxy(
            indicator,
            7.,
            if range { rgb(0x49405c) } else { rgb(0x584678) },
            color,
        );
        for (i, label) in labels.iter().enumerate() {
            let hit = Rect::new(area.x + 3. + w * i as f32, area.y + 3., w, area.h - 6.);
            let (hover, click) = self.ui.hit(label, hit, enabled);
            let amount = if i == 0 { 1. - *motion } else { *motion };
            rr(hit, 7., alpha(rgb(0xc9abff), hover * 0.09));
            let ink = mix(rgb(0xa59bb9), rgb(0xf1eaff), amount.max(0.72 * hover));
            let size = if range { 13 } else { 15 };
            self.fonts
                .center(label, hit.center().x, hit.center().y + 5., size, true, ink);
            if click {
                let right = i == 1;
                self.focus = focus;
                if right != active {
                    if range {
                        self.share_sdr = right;
                        self.output = None;
                        self.error = None;
                    } else {
                        self.change_mode(right);
                    }
                }
                return;
            }
        }
    }

    pub(super) fn size_field(&mut self, area: Rect, enabled: bool) {
        self.fonts
            .text("Target size", area.x, area.y - 10., 14, true, rgb(0xc7c1d3));
        let value = Rect::new(area.x + 25., area.y, area.w - 50., area.h);
        let (hover, click) = self.ui.hit("budget", value, enabled);
        if click {
            self.focus = 6;
            self.replace_size = true;
        }
        let focused = self.focus == 6 && enabled;
        let border = if self.info.is_some() && self.estimate().is_err() {
            rgb(0xde9285)
        } else if focused {
            rgb(0xbba7ee)
        } else {
            mix(rgb(0x3d3949), rgb(0x9480bd), hover)
        };
        boxy(area, 9., border, mix(rgb(0x1c1b26), rgb(0x252130), hover));
        let text = format!("{} MB", self.size_mb);
        let size = if self.fonts.width(&text, 15, true) > value.w - 6. {
            13
        } else {
            15
        };
        let start = value.center().x - self.fonts.width(&text, size, true) * 0.5;
        let width = self.fonts.width(&self.size_mb, size, true);
        if focused {
            if self.replace_size {
                rr(
                    Rect::new(start - 2., area.y + 11., width + 4., 22.),
                    4.,
                    rgb(0x564275),
                );
            } else {
                let fade = 0.58 + 0.42 * (get_time() as f32 * 6.).cos();
                draw_rectangle(
                    start + width,
                    area.y + 12.,
                    1.3,
                    20.,
                    alpha(rgb(0xe5d8ff), fade),
                );
            }
        }
        self.fonts
            .text(&text, start, area.y + 28., size, true, rgb(0xece6fa));
        for up in [false, true] {
            let side = Rect::new(if up { value.right() } else { area.x }, area.y, 25., area.h);
            let (v, click) = self
                .ui
                .hit(if up { "larger" } else { "smaller" }, side, enabled);
            let c = side.center();
            let ink = mix(rgb(0xb1a4cc), WHITE, v);
            rr(inset(side, 3.), 6., alpha(rgb(0xb99ce0), v * 0.12));
            draw_line(c.x - 4.5, c.y, c.x + 4.5, c.y, 1.5, ink);
            if up {
                draw_line(c.x, c.y - 4.5, c.x, c.y + 4.5, 1.5, ink);
            }
            if click {
                self.step_size(up);
            }
        }
    }

    pub(super) fn video_details(&mut self, row: Rect, enabled: bool) {
        let Some(info) = self.info.as_ref() else {
            self.fonts.center(
                if self.probe.is_some() {
                    "Reading video…"
                } else {
                    "Video unavailable"
                },
                row.center().x,
                row.y + 28.,
                14,
                false,
                rgb(0xafa6bf),
            );
            return;
        };
        let target = self
            .options
            .get(self.selected)
            .map_or("", |t| t.id.as_str());
        let hdr = info.hdr && encoding::supports_hdr(target) && !self.share_sdr;
        let codec = match target {
            "webm" => {
                if hdr {
                    "10-bit HDR"
                } else {
                    "WebM"
                }
            }
            _ if hdr => "HEVC 10-bit",
            "mp4" | "mov" | "m4v" | "mkv" | "f4v" | "flv" | "ts" | "mts" | "m2ts" => "H.264",
            _ => "SDR",
        };
        let (summary, ink) = if self.compress {
            match self.estimate() {
                Ok(b) => {
                    let fps = if b.fps > 0. {
                        format!("  ·  {} fps", b.fps)
                    } else {
                        String::new()
                    };
                    (
                        format!("{} × {}{fps}  ·  {codec}", b.width, b.height),
                        rgb(0xbeb2d6),
                    )
                }
                Err(msg) => (msg.to_owned(), rgb(0xffb4a2)),
            }
        } else {
            let resolution = match (self.video.width, self.video.height) {
                (Some(w), Some(h)) => format!("{w} × {h}"),
                (Some(w), None) => format!("{w} × Auto"),
                (None, Some(h)) => format!("Auto × {h}"),
                _ => format!("{} × {}", info.width, info.height),
            };
            let fps = self.video.fps.unwrap_or(info.fps);
            let rate = if fps > 0. {
                format!("  ·  {fps} fps")
            } else {
                String::new()
            };
            (format!("{resolution}{rate}  ·  {codec}"), rgb(0xbeb2d6))
        };
        if self.hdr_choice() {
            self.segments(row, true, enabled);
            let now = get_time();
            let right = self.ui.mouse.x >= row.center().x;
            if !enabled || !row.contains(self.ui.mouse) {
                self.range_hover = None;
            } else if let Some((side, start)) = self.range_hover.filter(|(s, _)| *s == right) {
                let fade = ((now - start - 0.32) / 0.14).clamp(0., 1.) as f32;
                if fade > 0. {
                    let lines = if side {
                        [
                            "Tone maps HDR to SDR for playback",
                            "on a wider range of devices.",
                        ]
                    } else {
                        [
                            "Preserves HDR highlights and color.",
                            "Requires HDR playback support.",
                        ]
                    };
                    let tip = Rect::new(row.x, row.y - 64. + 4. * (1. - fade), row.w, 56.);
                    boxy(
                        tip,
                        9.,
                        alpha(rgb(0x695980), fade),
                        alpha(rgb(0x24202f), fade),
                    );
                    for (i, text) in lines.iter().enumerate() {
                        self.fonts.center(
                            text,
                            tip.center().x,
                            tip.y + 22. + i as f32 * 18.,
                            13,
                            false,
                            alpha(rgb(0xeee8ff), fade),
                        );
                    }
                }
            } else {
                self.range_hover = Some((right, now));
            }
        } else {
            self.range_hover = None;
            let (text, color) = if info.hdr {
                (
                    "SDR only · HDR will be tone mapped".to_owned(),
                    rgb(0xffc19f),
                )
            } else {
                ("Standard dynamic range".to_owned(), rgb(0xcac1da))
            };
            rr(row, 8., rgb(0x1c1b26));
            self.fonts
                .center(&text, row.center().x, row.center().y + 5., 13, true, color);
        }
        self.fonts.center(
            &self.fonts.fit(&summary, row.w, 13, false),
            row.center().x,
            row.bottom() + 18.,
            13,
            false,
            ink,
        );
    }
}
