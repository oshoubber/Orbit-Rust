use macroquad::miniquad::{
    BlendFactor, BlendState, BlendValue, Equation, UniformDesc, UniformType,
};
use macroquad::prelude::*;
use std::collections::HashMap;

pub fn rgb(n: u32) -> Color {
    Color::from_rgba((n >> 16) as u8, (n >> 8) as u8, n as u8, 255)
}
pub fn alpha(mut c: Color, a: f32) -> Color {
    c.a = a;
    c
}
pub fn mix(a: Color, b: Color, t: f32) -> Color {
    Color::new(
        a.r + (b.r - a.r) * t,
        a.g + (b.g - a.g) * t,
        a.b + (b.b - a.b) * t,
        a.a + (b.a - a.a) * t,
    )
}
pub fn ease(v: &mut f32, target: f32, rate: f32) {
    *v += (target - *v) * (1.0 - (-get_frame_time().min(0.08) * rate).exp());
}
pub fn rr(r: Rect, rad: f32, c: Color) {
    let rad = rad.min(r.w * 0.5).min(r.h * 0.5);
    draw_rectangle(r.x + rad, r.y, r.w - 2. * rad, r.h, c);
    draw_rectangle(r.x, r.y + rad, rad, r.h - 2. * rad, c);
    draw_rectangle(r.right() - rad, r.y + rad, rad, r.h - 2. * rad, c);
    for (x, y, angle) in [
        (r.x + rad, r.y + rad, 180.),
        (r.right() - rad, r.y + rad, 270.),
        (r.right() - rad, r.bottom() - rad, 0.),
        (r.x + rad, r.bottom() - rad, 90.),
    ] {
        draw_arc(x, y, 64, 0., angle, rad, 90., c);
    }
}
pub fn inset(r: Rect, n: f32) -> Rect {
    Rect::new(r.x + n, r.y + n, r.w - n * 2., r.h - n * 2.)
}
pub fn boxy(r: Rect, rad: f32, border: Color, fill: Color) {
    rr(r, rad, border);
    rr(inset(r, 1.), rad - 1., fill);
}
pub struct Fonts {
    regular: Option<Font>,
    semibold: Option<Font>,
    pub layout_scale: f32,
}
impl Fonts {
    pub fn new() -> Self {
        let dir = std::path::PathBuf::from(
            std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into()),
        )
        .join("Fonts");
        let load = |name: &str| {
            std::fs::read(dir.join(name))
                .ok()
                .and_then(|b| load_ttf_font_from_bytes(&b).ok())
                .map(|mut font| {
                    // The glyph mask already contains antialiasing. Sample it once per display pixel.
                    font.set_filter(FilterMode::Nearest);
                    font
                })
        };
        Self {
            regular: load("segoeui.ttf"),
            semibold: load("seguisb.ttf"),
            layout_scale: 1.,
        }
    }
    fn font(&self, bold: bool) -> Option<&Font> {
        if bold {
            self.semibold.as_ref()
        } else {
            self.regular.as_ref()
        }
    }
    pub fn width(&self, s: &str, size: u16, bold: bool) -> f32 {
        let raster_size = (size as f32 * self.layout_scale).round().max(1.) as u16;
        measure_text(s, self.font(bold), raster_size, 1.).width / self.layout_scale
    }
    pub fn text(&self, s: &str, x: f32, base: f32, size: u16, bold: bool, c: Color) {
        let raster_size = (size as f32 * self.layout_scale).round().max(1.) as u16;
        let pixels = self.layout_scale * screen_dpi_scale();
        draw_text_ex(
            s,
            (x * pixels).round() / pixels,
            (base * pixels).round() / pixels,
            TextParams {
                font: self.font(bold),
                font_size: raster_size,
                font_scale: 1. / self.layout_scale,
                color: c,
                ..Default::default()
            },
        );
    }
    pub fn center(&self, s: &str, x: f32, base: f32, size: u16, bold: bool, c: Color) {
        self.text(s, x - self.width(s, size, bold) * 0.5, base, size, bold, c)
    }
    pub fn fit(&self, s: &str, max: f32, size: u16, bold: bool) -> String {
        if self.width(s, size, bold) <= max {
            return s.to_owned();
        }
        let mut out = String::new();
        let limit = max - self.width("…", size, bold);
        for ch in s.chars() {
            out.push(ch);
            if self.width(&out, size, bold) > limit {
                out.pop();
                break;
            }
        }
        out.push('…');
        out
    }
}

pub enum Icon {
    Upload,
    File,
    Folder,
    Arrow,
    Check,
    Replace,
    Open,
    Sliders,
}
pub fn icon(i: Icon, x: f32, y: f32, s: f32, c: Color) {
    let line = |p: &[(f32, f32)]| {
        for a in p.windows(2) {
            draw_line(
                x + a[0].0 * s,
                y + a[0].1 * s,
                x + a[1].0 * s,
                y + a[1].1 * s,
                (s * 0.08).max(1.35),
                c,
            );
        }
    };
    match i {
        Icon::Upload => {
            line(&[(0.18, 0.61), (0.18, 0.84), (0.82, 0.84), (0.82, 0.61)]);
            line(&[(0.5, 0.68), (0.5, 0.15)]);
            line(&[(0.26, 0.40), (0.5, 0.15), (0.74, 0.40)]);
        }
        Icon::File => {
            line(&[
                (0.22, 0.1),
                (0.59, 0.1),
                (0.80, 0.32),
                (0.80, 0.88),
                (0.22, 0.88),
                (0.22, 0.1),
            ]);
            line(&[(0.59, 0.1), (0.59, 0.34), (0.80, 0.34)]);
            line(&[(0.34, 0.61), (0.66, 0.61)]);
        }
        Icon::Folder => line(&[
            (0.09, 0.28),
            (0.39, 0.28),
            (0.49, 0.39),
            (0.9, 0.39),
            (0.9, 0.80),
            (0.09, 0.80),
            (0.09, 0.28),
        ]),
        Icon::Arrow => {
            line(&[(0.12, 0.5), (0.86, 0.5)]);
            line(&[(0.57, 0.22), (0.86, 0.5), (0.57, 0.78)]);
        }
        Icon::Open => {
            line(&[(0.22, 0.78), (0.78, 0.22)]);
            line(&[(0.30, 0.22), (0.78, 0.22), (0.78, 0.70)]);
        }
        Icon::Check => line(&[(0.12, 0.52), (0.39, 0.76), (0.89, 0.22)]),
        Icon::Replace => {
            line(&[(0.14, 0.34), (0.84, 0.34), (0.65, 0.15)]);
            line(&[(0.86, 0.67), (0.16, 0.67), (0.35, 0.86)]);
        }
        Icon::Sliders => {
            line(&[(0.12, 0.32), (0.88, 0.32)]);
            line(&[(0.12, 0.7), (0.88, 0.7)]);
            draw_circle(x + s * 0.37, y + s * 0.32, s * 0.12, c);
            draw_circle(x + s * 0.67, y + s * 0.70, s * 0.12, c);
        }
    }
}
pub struct Interaction {
    pub mouse: Vec2,
    pub pointer: bool,
    values: HashMap<String, f32>,
    armed: Option<String>,
}
impl Interaction {
    pub fn new() -> Self {
        Self {
            mouse: Vec2::ZERO,
            pointer: false,
            values: HashMap::new(),
            armed: None,
        }
    }
    pub fn begin(&mut self) {
        self.mouse = mouse_position().into();
        self.pointer = false;
        if is_mouse_button_pressed(MouseButton::Left) {
            self.armed = None;
        }
    }
    pub fn hit(&mut self, id: &str, r: Rect, enabled: bool) -> (f32, bool) {
        let hot = enabled && r.contains(self.mouse);
        self.pointer |= hot;
        if hot && is_mouse_button_pressed(MouseButton::Left) {
            self.armed = Some(id.into());
        }
        let v = self.values.entry(id.into()).or_default();
        ease(
            v,
            if hot && is_mouse_button_down(MouseButton::Left) {
                0.52
            } else if hot {
                1.
            } else {
                0.
            },
            15.,
        );
        (
            *v,
            hot && is_mouse_button_released(MouseButton::Left) && self.armed.as_deref() == Some(id),
        )
    }
}

pub fn material() -> Material {
    const VERT: &str = "#version 100\nattribute vec3 position; attribute vec2 texcoord; varying highp vec2 uv0; uniform mat4 Model; uniform mat4 Projection; void main(){uv0=texcoord;gl_Position=Projection*Model*vec4(position,1.0);}";
    load_material(
        ShaderSource::Glsl {
            vertex: VERT,
            fragment: include_str!("../assets/orb.frag"),
        },
        MaterialParams {
            pipeline_params: PipelineParams {
                color_blend: Some(BlendState::new(
                    Equation::Add,
                    BlendFactor::Value(BlendValue::SourceAlpha),
                    BlendFactor::OneMinusValue(BlendValue::SourceAlpha),
                )),
                ..Default::default()
            },
            uniforms: vec![
                UniformDesc::new("motion", UniformType::Float4),
                UniformDesc::new("touch", UniformType::Float4),
            ],
            ..Default::default()
        },
    )
    .expect("The Orb requires an OpenGL shader-capable Windows graphics driver")
}
