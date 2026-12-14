use crate::{backend::VideoSettings, paint::*};
use macroquad::prelude::*;

const SIZES: &[(u32, u32)] = &[
    (640, 360),
    (854, 480),
    (1280, 720),
    (1920, 1080),
    (2560, 1440),
    (3840, 2160),
    (7680, 4320),
];
const RATES: &[f64] = &[
    15., 23.976, 24., 25., 29.97, 30., 48., 50., 59.94, 60., 120., 240.,
];
const BITRATES: &[f64] = &[0.5, 1., 2., 4., 6., 8., 12., 16., 25., 40., 60., 100.];

pub enum Action {
    Apply(VideoSettings),
    Photo(crate::backend::PhotoSettings),
    Close,
}
pub struct Editor {
    fields: [String; 4],
    mute: bool,
    focus: usize,
    replace: bool,
    error: Option<&'static str>,
    audio_anim: f32,
}
impl Editor {
    pub fn new(v: VideoSettings) -> Self {
        Self {
            fields: [
                v.width.map(|x| x.to_string()),
                v.height.map(|x| x.to_string()),
                v.fps.map(|x| x.to_string()),
                v.mbps.map(|x| x.to_string()),
            ]
            .map(Option::unwrap_or_default),
            mute: v.mute,
            focus: 0,
            replace: true,
            error: None,
            audio_anim: if v.mute { 0. } else { 1. },
        }
    }
    fn step(&mut self, i: usize, up: bool) {
        let value = self.fields[i].parse::<f64>().ok();
        if i < 2 {
            let area = self.fields[0]
                .parse::<u32>()
                .ok()
                .zip(self.fields[1].parse::<u32>().ok())
                .map(|(w, h)| u64::from(w) * u64::from(h));
            let pair = if up {
                SIZES
                    .iter()
                    .find(|&&(w, h)| area.is_none_or(|a| u64::from(w * h) > a))
            } else {
                SIZES
                    .iter()
                    .rev()
                    .find(|&&(w, h)| area.is_none_or(|a| u64::from(w * h) < a))
            };
            self.fields[0] = pair.map(|p| p.0.to_string()).unwrap_or_default();
            self.fields[1] = pair.map(|p| p.1.to_string()).unwrap_or_default();
            self.focus = i;
            self.error = None;
            self.replace = true;
            return;
        }
        let choices = if i == 2 { RATES } else { BITRATES };
        let next = if up {
            choices.iter().find(|&&v| value.is_none_or(|x| v > x))
        } else {
            choices.iter().rev().find(|&&v| value.is_none_or(|x| v < x))
        };
        self.fields[i] = next.map(ToString::to_string).unwrap_or_default();
        self.focus = i;
        self.replace = true;
        self.error = None;
    }
    fn apply(&mut self) -> Option<Action> {
        match parse_fields(&self.fields, self.mute) {
            Ok(settings) => Some(Action::Apply(settings)),
            Err((i, error)) => {
                self.focus = i;
                self.replace = true;
                self.error = Some(error);
                None
            }
        }
    }
    pub fn keys(&mut self) -> Option<Action> {
        if is_key_pressed(KeyCode::Escape) {
            return Some(Action::Close);
        }
        if is_key_pressed(KeyCode::Tab) {
            let back = is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift);
            self.focus = (self.focus + if back { 6 } else { 1 }) % 7;
            self.replace = true;
        }
        if self.focus < 4 {
            let i = self.focus;
            if is_key_pressed(KeyCode::Right) || is_key_pressed(KeyCode::Up) {
                self.step(i, true);
            }
            if is_key_pressed(KeyCode::Left) || is_key_pressed(KeyCode::Down) {
                self.step(i, false);
            }
            if is_key_pressed(KeyCode::Delete) || is_key_pressed(KeyCode::Backspace) {
                if self.replace || is_key_pressed(KeyCode::Delete) {
                    self.fields[i].clear();
                } else {
                    self.fields[i].pop();
                }
                self.replace = false;
                self.error = None;
            }
            while let Some(ch) = get_char_pressed() {
                if !(ch.is_ascii_digit() || ch == '.' && i >= 2) {
                    continue;
                }
                if self.replace {
                    self.fields[i].clear();
                    self.replace = false;
                }
                if self.fields[i].len() < 9 && (ch != '.' || !self.fields[i].contains('.')) {
                    self.fields[i].push(ch);
                    self.error = None;
                }
            }
        } else {
            while get_char_pressed().is_some() {}
        }
        if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::Space) && self.focus >= 4 {
            match self.focus {
                4 => self.mute = !self.mute,
                5 => *self = Self::new(VideoSettings::default()),
                _ => return self.apply(),
            }
        }
        None
    }
    pub fn paint(
        &mut self,
        r: Rect,
        fonts: &Fonts,
        ui: &mut Interaction,
        interactive: bool,
    ) -> Option<Action> {
        let x = r.x + 22.;
        let right = r.right() - 22.;
        fonts.text("Video settings", x, r.y + 42., 24, true, rgb(0xf0edf7));
        let close = Rect::new(right - 28., r.y + 18., 28., 28.);
        let (v, exit) = ui.hit("video-close", close, interactive);
        rr(close, 8., mix(rgb(0x211e2a), rgb(0x393044), v));
        let c = close.center();
        draw_line(c.x - 4., c.y - 4., c.x + 4., c.y + 4., 1.5, rgb(0xcac2d6));
        draw_line(c.x + 4., c.y - 4., c.x - 4., c.y + 4., 1.5, rgb(0xcac2d6));
        fonts.text("Resolution", x, r.y + 69., 15, true, rgb(0xe3deeb));
        let preset = self.fields[0]
            .parse::<u32>()
            .ok()
            .zip(self.fields[1].parse::<u32>().ok());
        let label = if let Some((w, h)) = preset.filter(|pair| SIZES.contains(pair)) {
            format!("{w} × {h}")
        } else if self.fields[..2].iter().all(String::is_empty) {
            "Source".into()
        } else {
            "Custom".into()
        };
        let chip = Rect::new(right - 113., r.y + 50., 113., 25.);
        boxy(chip, 7., rgb(0x413a4d), rgb(0x201d29));
        fonts.center(
            &label,
            chip.center().x,
            chip.y + 17.,
            12,
            true,
            rgb(0xcebedf),
        );
        for up in [false, true] {
            let side = Rect::new(
                if up { chip.right() - 22. } else { chip.x },
                chip.y,
                22.,
                25.,
            );
            let (hot, click) = ui.hit(
                if up { "size-next" } else { "size-prev" },
                side,
                interactive,
            );
            let c = side.center();
            let d = if up { 1. } else { -1. };
            let col = mix(rgb(0xa899b8), WHITE, hot);
            draw_line(c.x - 2. * d, c.y - 3., c.x + 2. * d, c.y, 1.5, col);
            draw_line(c.x + 2. * d, c.y, c.x - 2. * d, c.y + 3., 1.5, col);
            if click {
                self.step(0, up);
            }
        }
        let gap = 20.;
        let fw = (right - x - gap) / 2.;
        for (i, name) in ["Width", "Height"].into_iter().enumerate() {
            let field = Rect::new(x + i as f32 * (fw + gap), r.y + 81., fw, 38.);
            let (hot, click) = ui.hit(name, field, interactive);
            if click {
                self.focus = i;
                self.replace = true;
            }
            boxy(
                field,
                8.,
                mix(
                    rgb(0x413a4d),
                    rgb(0xa18abb),
                    if self.focus == i { 1. } else { hot },
                ),
                rgb(0x201d29),
            );
            fonts.text(name, field.x + 8., field.y + 15., 11, false, rgb(0xb6a9c4));
            let value = if self.fields[i].is_empty() {
                if self.fields[1 - i].is_empty() {
                    "Source"
                } else {
                    "Auto"
                }
            } else {
                &self.fields[i]
            };
            fonts.text(
                &fonts.fit(value, fw - 38., 14, true),
                field.x + 8.,
                field.y + 31.,
                14,
                true,
                rgb(0xeee6f8),
            );
            fonts.text(
                "px",
                field.right() - 22.,
                field.y + 30.,
                11,
                false,
                rgb(0xaa9db8),
            );
        }
        fonts.center("×", x + fw + gap / 2., r.y + 106., 14, false, rgb(0xb7aac7));
        for (row, (name, detail, unit)) in [
            ("Frame rate", "Frames per second", "fps"),
            ("Video bitrate", "Target average", "Mbps"),
        ]
        .into_iter()
        .enumerate()
        {
            let i = row + 2;
            let y = r.y + 137. + row as f32 * 49.;
            let field_w = ((r.w - 44.) * 0.53).clamp(135., 190.);
            let field = Rect::new(right - field_w, y, field_w, 39.);
            fonts.text(name, x, y + 15., 15, true, rgb(0xe3deeb));
            fonts.text(detail, x, y + 32., 12, false, rgb(0xa69db4));
            let middle = Rect::new(field.x + 24., y, field.w - 48., 39.);
            let (hover, edit) = ui.hit(&format!("video-field-{i}"), middle, interactive);
            if edit {
                self.focus = i;
                self.replace = true;
            }
            boxy(
                field,
                9.,
                mix(
                    rgb(0x413a4d),
                    rgb(0xa18abb),
                    if i == self.focus { 1. } else { hover },
                ),
                rgb(0x201d29),
            );
            for (dir, up) in [(0, false), (1, true)] {
                let side = Rect::new(if up { field.right() - 24. } else { field.x }, y, 24., 39.);
                let (v, clicked) = ui.hit(&format!("video-step-{i}-{dir}"), side, interactive);
                let c = side.center();
                let d = if up { 1. } else { -1. };
                let col = mix(rgb(0x9e91ae), WHITE, v);
                draw_line(c.x - 2. * d, c.y - 4., c.x + 2. * d, c.y, 1.4, col);
                draw_line(c.x + 2. * d, c.y, c.x - 2. * d, c.y + 4., 1.4, col);
                if clicked {
                    self.step(i, up);
                }
            }
            let value = if self.fields[i].is_empty() {
                if i == 3 {
                    "Auto".into()
                } else {
                    "Source".into()
                }
            } else {
                format!("{} {unit}", self.fields[i])
            };
            fonts.center(
                &fonts.fit(&value, middle.w, 14, true),
                middle.center().x,
                y + 25.,
                14,
                true,
                rgb(0xece4f6),
            );
        }
        let y = r.y + 240.;
        fonts.text("Include audio", x, y + 17., 15, true, rgb(0xe3deeb));
        let switch = Rect::new(right - 40., y, 40., 22.);
        let (v, toggle) = ui.hit(
            "video-audio",
            Rect::new(x, y - 4., right - x, 32.),
            interactive,
        );
        if toggle {
            self.focus = 4;
            self.mute = !self.mute;
        }
        ease(&mut self.audio_anim, if self.mute { 0. } else { 1. }, 17.);
        boxy(
            switch,
            11.,
            if self.focus == 4 {
                rgb(0xddcafa)
            } else {
                rgb(0x6d607f)
            },
            mix(rgb(0x35303e), rgb(0xaf91d6), self.audio_anim),
        );
        draw_circle(
            switch.x + 11. + 18. * self.audio_anim,
            y + 11.,
            7.,
            mix(rgb(0xeae2f4), WHITE, v),
        );
        if r.h > 410. {
            fonts.text(
                "Hardware acceleration",
                x,
                r.y + 297.,
                14,
                true,
                rgb(0xe3deeb),
            );
            fonts.text("Auto", right - 32., r.y + 297., 14, true, rgb(0xcbb2f4));
            fonts.text(
                "Uses your GPU when supported.",
                x,
                r.y + 318.,
                13,
                false,
                rgb(0xb6a9c4),
            );
        }
        if let Some(err) = self.error {
            fonts.text(err, x, r.bottom() - 75., 12, false, rgb(0xffb6a4));
        } else if self.fields[..2].iter().all(|v| !v.is_empty()) {
            fonts.text(
                "Different proportions add padding.",
                x,
                r.bottom() - 75.,
                12,
                false,
                rgb(0xb6a9c4),
            );
        }
        let by = r.bottom() - 62.;
        let reset = Rect::new(x, by, 68., 40.);
        let done = Rect::new(reset.right() + 10., by, right - reset.right() - 10., 40.);
        let (v, reset_click) = ui.hit("video-reset", reset, interactive);
        boxy(
            reset,
            9.,
            if self.focus == 5 {
                rgb(0xb498d1)
            } else {
                rgb(0x443b50)
            },
            mix(rgb(0x211d2b), rgb(0x322b40), v),
        );
        fonts.center("Reset", reset.center().x, by + 26., 14, true, rgb(0xcfc5df));
        if reset_click {
            *self = Self::new(VideoSettings::default());
        }
        let (v, done_click) = ui.hit("video-done", done, interactive);
        boxy(
            done,
            9.,
            if self.focus == 6 {
                WHITE
            } else {
                rgb(0xc4aff9)
            },
            mix(rgb(0xc2aaff), rgb(0xd7c8ff), v),
        );
        fonts.center(
            "Apply settings",
            done.center().x,
            by + 26.,
            15,
            true,
            rgb(0x251b30),
        );
        if exit {
            return Some(Action::Close);
        }
        if done_click {
            return self.apply();
        }
        None
    }
}

fn parse_fields(fields: &[String; 4], mute: bool) -> Result<VideoSettings, (usize, &'static str)> {
    let mut result = VideoSettings {
        mute,
        ..Default::default()
    };
    for (i, dim) in [&mut result.width, &mut result.height]
        .into_iter()
        .enumerate()
    {
        if !fields[i].is_empty() {
            *dim = Some(
                fields[i]
                    .parse::<u32>()
                    .ok()
                    .filter(|v| (2..=16384).contains(v) && v % 2 == 0)
                    .ok_or((
                        i,
                        if i == 0 {
                            "Use an even width from 2 to 16384 px."
                        } else {
                            "Use an even height from 2 to 16384 px."
                        },
                    ))?,
            );
        }
    }
    if !fields[2].is_empty() {
        result.fps = Some(
            fields[2]
                .parse::<f64>()
                .ok()
                .filter(|v| (0.1..=240.).contains(v))
                .ok_or((2, "Enter a frame rate from 0.1 to 240 fps."))?,
        );
    }
    if !fields[3].is_empty() {
        result.mbps = Some(
            fields[3]
                .parse::<f64>()
                .ok()
                .filter(|v| (0.01..=1000.).contains(v))
                .ok_or((3, "Enter a bitrate from 0.01 to 1000 Mbps."))?,
        );
    }
    Ok(result)
}
