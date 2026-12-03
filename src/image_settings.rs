use crate::{
    backend::PhotoSettings,
    paint::*,
    video_settings::{Action, Editor},
};
use macroquad::prelude::*;

pub enum PanelEditor {
    Video(Editor),
    Photo(PhotoEditor),
}
impl PanelEditor {
    pub fn keys(&mut self) -> Option<Action> {
        match self {
            Self::Video(e) => e.keys(),
            Self::Photo(e) => e.keys(),
        }
    }
    pub fn paint(&mut self, r: Rect, f: &Fonts, ui: &mut Interaction, on: bool) -> Option<Action> {
        match self {
            Self::Video(e) => e.paint(r, f, ui, on),
            Self::Photo(e) => e.paint(r, f, ui, on),
        }
    }
}
pub struct PhotoEditor {
    fields: [String; 2],
    focus: usize,
    replace: bool,
    error: Option<&'static str>,
}
impl PhotoEditor {
    pub fn new(v: PhotoSettings) -> Self {
        Self {
            fields: [v.quality.to_string(), format!("{:06X}", v.background)],
            focus: 0,
            replace: true,
            error: None,
        }
    }
    fn apply(&mut self) -> Option<Action> {
        let Ok(q @ 1..=100) = self.fields[0].parse::<u8>() else {
            self.error = Some("Enter a quality from 1 to 100.");
            return None;
        };
        if self.fields[1].len() != 6 {
            self.error = Some("Enter a six-digit hex color.");
            return None;
        }
        Some(Action::Photo(PhotoSettings {
            quality: q,
            background: u32::from_str_radix(&self.fields[1], 16).ok()?,
        }))
    }
    fn keys(&mut self) -> Option<Action> {
        if is_key_pressed(KeyCode::Escape) {
            return Some(Action::Close);
        }
        if is_key_pressed(KeyCode::Tab) {
            self.focus = (self.focus
                + if is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift) {
                    3
                } else {
                    1
                })
                % 4;
            self.replace = true
        }
        if self.focus < 2 {
            let field = &mut self.fields[self.focus];
            if is_key_pressed(KeyCode::Backspace) || is_key_pressed(KeyCode::Delete) {
                if self.replace {
                    field.clear()
                } else {
                    field.pop();
                }
                self.replace = false;
                self.error = None
            }
            while let Some(c) = get_char_pressed() {
                if c.is_ascii_digit() || self.focus == 1 && c.is_ascii_hexdigit() {
                    if self.replace {
                        field.clear();
                        self.replace = false
                    }
                    if field.len() < [3, 6][self.focus] {
                        field.push(c.to_ascii_uppercase());
                        self.error = None
                    }
                }
            }
        }
        if is_key_pressed(KeyCode::Enter) || self.focus >= 2 && is_key_pressed(KeyCode::Space) {
            if self.focus == 2 {
                *self = Self::new(Default::default())
            } else {
                return self.apply();
            }
        }
        None
    }
    fn paint(&mut self, r: Rect, f: &Fonts, ui: &mut Interaction, on: bool) -> Option<Action> {
        let x = r.x + 22.;
        let right = r.right() - 22.;
        let w = right - x;
        f.text("Image settings", x, r.y + 42., 24, true, rgb(0xf0edf7));
        let mut button = |id: &str, label: &str, b: Rect, selected: bool, primary: bool| {
            let (hot, click) = ui.hit(id, b, on);
            let fill = if primary {
                mix(rgb(0xc2aaff), rgb(0xd8cbff), hot)
            } else {
                mix(rgb(0x211e2a), rgb(0x393044), hot)
            };
            boxy(
                b,
                8.,
                if selected {
                    rgb(0xb498d1)
                } else {
                    rgb(0x493e55)
                },
                fill,
            );
            f.center(
                label,
                b.center().x,
                b.center().y + 5.,
                14,
                true,
                if primary {
                    rgb(0x251b30)
                } else {
                    rgb(0xe3deeb)
                },
            );
            click
        };
        let close = button(
            "photo-close",
            "×",
            Rect::new(right - 28., r.y + 18., 28., 28.),
            false,
            false,
        );
        for (i, label) in ["JPEG quality", "Background color"].iter().enumerate() {
            let y = r.y + 70. + i as f32 * 76.;
            f.text(label, x, y + 14., 15, true, rgb(0xe3deeb));
            let b = Rect::new(x, y + 23., w, 36.);
            let value = if i == 1 {
                format!("#{}", self.fields[i])
            } else {
                self.fields[i].clone()
            };
            if button(label, &value, b, self.focus == i, false) {
                self.focus = i;
                self.replace = true
            }
            if i == 1 {
                if let Ok(color) = u32::from_str_radix(&self.fields[1], 16) {
                    rr(Rect::new(b.x + 9., b.y + 9., 18., 18.), 4., rgb(color))
                }
            }
        }
        for (i, (label, hex)) in [("Black", "000000"), ("White", "FFFFFF")]
            .iter()
            .enumerate()
        {
            if button(
                label,
                label,
                Rect::new(x + i as f32 * 77., r.y + 215., 70., 28.),
                self.fields[1] == *hex,
                false,
            ) {
                self.fields[1] = hex.to_string();
                self.focus = 1;
                self.replace = true;
                self.error = None
            }
        }
        f.text(
            "Transparent pixels blend into this color.",
            x,
            r.y + 266.,
            13,
            false,
            rgb(0xb6a9c4),
        );
        if let Some(err) = self.error {
            f.text(err, x, r.bottom() - 74., 12, false, rgb(0xffb6a4))
        }
        let y = r.bottom() - 62.;
        if button(
            "photo-reset",
            "Reset",
            Rect::new(x, y, 68., 40.),
            self.focus == 2,
            false,
        ) {
            *self = Self::new(Default::default())
        }
        let apply = button(
            "photo-apply",
            "Apply settings",
            Rect::new(x + 78., y, w - 78., 40.),
            self.focus == 3,
            true,
        );
        if close {
            Some(Action::Close)
        } else if apply {
            self.apply()
        } else {
            None
        }
    }
}
