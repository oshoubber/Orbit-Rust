use crate::{
    backend::{self, Event, Job, Target, VideoSettings},
    image_settings::PanelEditor as Editor,
    paint::*,
    platform,
    video_settings::Action,
};
use macroquad::prelude::*;
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
};

#[derive(PartialEq, Clone, Copy)]
enum Menu {
    Format,
    Destination,
}
enum Pick {
    Source,
    Folder,
}
struct Picker {
    kind: Pick,
    result: Receiver<Option<PathBuf>>,
}
#[derive(Clone, Copy)]
struct Layout {
    w: f32,
    h: f32,
    scale: f32,
    center: Vec2,
    diam: f32,
    panel: Rect,
    stack: bool,
}
impl Layout {
    fn new() -> Self {
        let (sw, sh) = (screen_width().max(1.), screen_height().max(1.));
        let stack = sw / sh < 1.1;
        let scale = if stack {
            (sw / 450.).min(sh / 790.)
        } else {
            (sw / 940.).min(sh / 620.)
        }
        .min(1.25);
        let (w, h) = (sw / scale, sh / scale);
        let (panel, center, diam) = if stack {
            let pw = (w - 52.).min(460.);
            let panel = Rect::new((w - pw) / 2., h - 423., pw, 360.);
            let height = panel.y - 70.;
            (
                panel,
                vec2(w / 2., 70. + height / 2.),
                (height * 0.98).min(w * 0.89).min(460.),
            )
        } else {
            // Leave space between the title and the right-aligned Advanced button.
            let pw = (w * 0.325).clamp(342., 430.);
            let margin = (w * 0.055).clamp(32., 85.);
            let panel = Rect::new(w - margin - pw, (h - 380.) * 0.5 + 6., pw, 380.);
            (
                panel,
                vec2((panel.x + margin * 0.45) * 0.5, h * 0.505),
                (panel.x * 0.87).min(h - 122.).min(650.),
            )
        };
        Self {
            w,
            h,
            scale,
            center,
            diam,
            panel,
            stack,
        }
    }
}

const PANEL_FADE_OUT: f64 = 0.14;
const PANEL_FADE_IN: f64 = 0.32;

#[derive(Default)]
struct PanelTransition {
    // Time at which the outgoing content is fully faded and the views switch.
    switch_at: f64,
    closing: bool,
}
impl PanelTransition {
    // -1 is fully visible export settings, 0 is the bare surface, +1 is the editor.
    fn position(&self, now: f64) -> f64 {
        let elapsed = now - self.switch_at;
        let duration = if elapsed < 0. {
            PANEL_FADE_OUT
        } else {
            PANEL_FADE_IN
        };
        let progress = (elapsed / duration).clamp(-1., 1.);
        if self.closing { -progress } else { progress }
    }
    fn close(&mut self, now: f64) {
        let position = self.position(now);
        let duration = if position > 0. {
            PANEL_FADE_OUT
        } else {
            PANEL_FADE_IN
        };
        self.switch_at = now + position * duration;
        self.closing = true;
    }
}

pub struct App {
    fonts: Fonts,
    mark: Texture2D,
    caption: crate::caption::Controls,
    mat: Material,
    ui: Interaction,
    input: Option<PathBuf>,
    input_size: u64,
    options: Vec<Target>,
    video_source: bool,
    photo: backend::PhotoSettings,
    video: VideoSettings,
    editor: Option<Editor>,
    panel_transition: PanelTransition,
    selected: usize,
    dest: Option<PathBuf>,
    output: Option<PathBuf>,
    error: Option<String>,
    picker: Option<Picker>,
    job: Option<Job>,
    menu: Option<Menu>,
    display_menu: Menu,
    menu_anim: f32,
    scroll: usize,
    active: usize,
    format_prefix: String,
    last_format_key: f64,
    time: f32,
    speed: f32,
    orbit: f32,
    rotation: f32,
    reach: Vec2,
    hot: f32,
    reveal: f32,
    pulse: f32,
    echo: f32,
    focus: i32,
    key_focus: bool,
    completion: f32,
}
impl App {
    pub fn new() -> Self {
        Self {
            fonts: Fonts::new(),
            mark: Texture2D::from_file_with_format(
                include_bytes!("../assets/orbit.png"),
                Some(ImageFormat::Png),
            ),
            caption: Default::default(),
            mat: material(),
            ui: Interaction::new(),
            input: None,
            input_size: 0,
            options: vec![],
            video_source: false,
            photo: Default::default(),
            video: Default::default(),
            editor: None,
            panel_transition: PanelTransition::default(),
            selected: 0,
            dest: None,
            output: None,
            error: None,
            picker: None,
            job: None,
            menu: None,
            display_menu: Menu::Format,
            menu_anim: 0.,
            scroll: 0,
            active: 0,
            format_prefix: String::new(),
            last_format_key: 0.,
            time: 0.,
            speed: 1.,
            orbit: 0.,
            rotation: 0.,
            reach: Vec2::ZERO,
            hot: 0.,
            reveal: 0.,
            pulse: 0.,
            echo: 1.,
            focus: 0,
            key_focus: false,
            completion: 0.,
        }
    }
    pub fn load(&mut self, path: PathBuf) {
        if self.job.is_some() {
            return;
        }
        self.menu = None;
        self.output = None;
        self.error = None;
        self.options = backend::targets(&path);
        self.video_source = path.is_file() && backend::is_video(&path);
        self.video = VideoSettings::default();
        self.photo = Default::default();
        self.editor = None;
        if self.focus == 4 {
            self.focus = 0;
        }
        self.selected = 0;
        self.input_size = path.metadata().map(|m| m.len()).unwrap_or(0);
        if !path.is_file() {
            self.error = Some("Choose a file to convert.".into());
            self.options.clear();
        } else if self.options.is_empty() {
            self.error = Some("This file type has no supported export formats.".into());
        }
        self.input = Some(path);
        self.pulse = 0.045;
        self.echo = 0.;
    }
    fn pick(&mut self, kind: Pick) {
        if self.picker.is_some() || self.job.is_some() {
            return;
        }
        let (tx, result) = mpsc::channel();
        let source = matches!(kind, Pick::Source);
        let here = self
            .dest
            .clone()
            .or_else(|| self.input.as_ref()?.parent().map(Path::to_path_buf));
        std::thread::spawn(move || {
            let mut dialog = rfd::FileDialog::new();
            if let Some(d) = here {
                dialog = dialog.set_directory(d);
            }
            let path = if source {
                dialog.set_title("Choose a file for Orbit").pick_file()
            } else {
                dialog.set_title("Choose export folder").pick_folder()
            };
            let _ = tx.send(path);
        });
        self.picker = Some(Picker { kind, result });
    }
    fn toggle(&mut self, menu: Menu) {
        if self.menu == Some(menu) {
            self.menu = None;
            return;
        }
        self.menu = Some(menu);
        self.focus = if menu == Menu::Format { 1 } else { 2 };
        self.display_menu = menu;
        self.format_prefix.clear();
        self.menu_anim = 0.;
        self.active = if menu == Menu::Format {
            self.selected
        } else if self.dest.is_some() {
            1
        } else {
            0
        };
        self.scroll = self.active.saturating_sub(2);
    }
    fn format_key(&mut self, ch: char) {
        let now = get_time();
        if now - self.last_format_key > 1.2 {
            self.format_prefix.clear();
        }
        self.last_format_key = now;
        let ch = ch.to_ascii_lowercase();
        let repeated = self.format_prefix.len() == 1 && self.format_prefix.starts_with(ch);
        if !repeated {
            self.format_prefix.push(ch);
        }
        let start = if repeated { self.active + 1 } else { 0 };
        if let Some(index) = prefix_match(&self.options, &self.format_prefix, start) {
            self.active = index;
            self.scroll = index.saturating_sub(1);
            self.key_focus = true;
        } else {
            // A mistyped character must not prevent the rest of a valid prefix matching.
            self.format_prefix.pop();
        }
    }
    fn choose(&mut self, n: usize) {
        match self.menu {
            Some(Menu::Format) => {
                self.selected = n;
                self.output = None;
                self.error = None;
            }
            Some(Menu::Destination) => match n {
                0 => self.dest = None,
                1 => {
                    if let Some(d) = dirs::desktop_dir() {
                        self.dest = Some(d)
                    } else {
                        self.pick(Pick::Folder)
                    }
                }
                _ => self.pick(Pick::Folder),
            },
            None => {}
        }
        self.menu = None;
    }
    fn export(&mut self) {
        if self.job.is_some() {
            return;
        }
        let (Some(p), Some(t)) = (&self.input, self.options.get(self.selected)) else {
            return;
        };
        self.job = Some(backend::start(
            p.clone(),
            t.id.clone(),
            self.dest.clone(),
            self.video,
            self.photo,
        ));
        self.output = None;
        self.error = None;
        self.menu = None;
        self.pulse = 0.04;
        self.echo = 0.;
    }
    fn update(&mut self) {
        if let Some(p) = self.picker.as_ref() {
            match p.result.try_recv() {
                Ok(v) => {
                    let p = self.picker.take().unwrap();
                    if let Some(v) = v {
                        match p.kind {
                            Pick::Source => self.load(v),
                            Pick::Folder => {
                                self.dest = Some(v);
                                self.output = None;
                            }
                        }
                    }
                }
                Err(TryRecvError::Disconnected) => self.picker = None,
                _ => {}
            }
        }
        if let Some(j) = self.job.as_mut() {
            let done = loop {
                match j.events.try_recv() {
                    Ok(Event::Progress(v)) => j.fraction = Some(v.clamp(0., 0.99)),
                    Ok(Event::Done(v)) => break Some(v),
                    Err(TryRecvError::Empty) => break None,
                    Err(_) => {
                        break Some(Err("The export worker stopped before finishing.".into()));
                    }
                }
            };
            if let Some(result) = done {
                self.job = None;
                match result {
                    Ok(path) => {
                        self.output = Some(path);
                        self.echo = 0.;
                        self.pulse = 0.04;
                    }
                    Err(e) => self.error = Some(e),
                }
            }
        }
        let mut drops = platform::drops();
        if self.job.is_none() && !drops.is_empty() {
            if drops.len() == 1 {
                self.load(drops.remove(0));
            } else {
                self.error = Some("Drop one file at a time to choose its export format.".into());
            }
        }
        if is_mouse_button_pressed(MouseButton::Left) {
            self.key_focus = false;
        }
        if let Some(editor) = &mut self.editor {
            if self.panel_transition.closing {
                while get_char_pressed().is_some() {}
            } else if let Some(action) = editor.keys() {
                self.finish_editor(action);
            }
            return;
        }
        let ctrl = is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl);
        while let Some(ch) = get_char_pressed() {
            if self.picker.is_some() || self.job.is_some() || ctrl || !ch.is_ascii_alphanumeric() {
                continue;
            }
            if self.menu.is_none() && self.key_focus && self.focus == 1 && !self.options.is_empty()
            {
                self.toggle(Menu::Format);
            }
            if self.menu == Some(Menu::Format) {
                self.format_key(ch);
            }
        }
        if self.picker.is_some() || self.job.is_some() {
            return;
        }
        if ctrl && is_key_pressed(KeyCode::O) {
            self.menu = None;
            self.pick(Pick::Source);
            return;
        }
        if self.menu.is_some() {
            let count = if self.menu == Some(Menu::Format) {
                self.options.len()
            } else {
                3
            };
            if is_key_pressed(KeyCode::Down) {
                self.active = (self.active + 1).min(count.saturating_sub(1));
            }
            if is_key_pressed(KeyCode::Up) {
                self.active = self.active.saturating_sub(1);
            }
            if is_key_pressed(KeyCode::Down) || is_key_pressed(KeyCode::Up) {
                self.key_focus = true;
                self.format_prefix.clear();
                self.scroll = self
                    .scroll
                    .min(self.active)
                    .max(self.active.saturating_sub(3));
            }
            if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::Space) {
                self.choose(self.active);
            }
            if is_key_pressed(KeyCode::Escape) || is_key_pressed(KeyCode::Tab) {
                self.menu = None;
            }
        } else {
            if is_key_pressed(KeyCode::Tab) {
                let back = is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift);
                let count = if self.video_source || self.jpeg_settings() {
                    5
                } else {
                    4
                };
                self.focus = (self.focus + if back { count - 1 } else { 1 }) % count;
                self.key_focus = true;
            }
            if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::Space) {
                match self.focus {
                    0 => self.pick(Pick::Source),
                    1 if !self.options.is_empty() => self.toggle(Menu::Format),
                    2 => self.toggle(Menu::Destination),
                    4 if self.video_source || self.jpeg_settings() => self.open_editor(),
                    3 => {
                        if let Some(out) = &self.output {
                            platform::reveal(out)
                        } else {
                            self.export()
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    pub fn frame(&mut self) {
        self.update();
        let l = Layout::new();
        self.fonts.layout_scale = l.scale;
        // Camera2D already inverts Y when drawing directly to a window.
        let camera = Camera2D {
            target: vec2(l.w / 2., l.h / 2.),
            zoom: vec2(2. / l.w, 2. / l.h),
            ..Default::default()
        };
        set_camera(&camera);
        self.ui.begin();
        self.ui.mouse /= l.scale;
        clear_background(rgb(0x0b0c13));
        self.chrome(l);
        self.hero(l);
        self.panel(l);
        self.footer(l);
        crate::caption::client_cursor(self.ui.pointer);
        set_default_camera();
    }
    fn chrome(&mut self, l: Layout) {
        let edge = if l.stack { 24. } else { l.w * 0.045 };
        draw_texture_ex(
            &self.mark,
            edge - 3.,
            17.,
            WHITE,
            DrawTextureParams {
                dest_size: Some(vec2(40., 40.)),
                ..Default::default()
            },
        );
        self.fonts
            .text("Orbit", edge + 47., 46., 29, true, rgb(0xf2f1fa));
        draw_line(edge + 124., 26., edge + 124., 47., 1., rgb(0x35333f));
        self.fonts
            .text("File converter", edge + 140., 43., 15, false, rgb(0xb1acbd));
        self.caption.paint(l.w, l.scale);
        draw_rectangle(edge, 72., l.w - 2. * edge, 1., rgb(0x282834));
    }
    fn hero(&mut self, l: Layout) {
        let dt = get_frame_time().min(0.08);
        let c = l.center;
        let d = l.diam;
        let zone = Rect::new(c.x - d * 0.42, c.y - d * 0.42, d * 0.84, d * 0.84);
        let free = self.job.is_none() && self.menu.is_none() && self.picker.is_none();
        let near = (self.ui.mouse - c).length() < d * 0.43 && self.menu.is_none();
        let (_, clicked) = self.ui.hit("orb", zone, free);
        ease(&mut self.hot, near as u8 as f32, 8.);
        ease(
            &mut self.speed,
            if self.job.is_some() { 4.8 } else { 1. },
            if self.job.is_some() { 5. } else { 2.1 },
        );
        ease(&mut self.completion, self.output.is_some() as u8 as f32, 6.);
        self.time += dt * self.speed;
        self.reveal = (self.reveal + dt / 1.1).min(1.);
        self.echo = (self.echo + dt / 1.2).min(1.);
        ease(&mut self.pulse, 0., 4.);
        self.rotation += dt * (0.30 * self.hot + (self.speed - 1.) * 0.55);
        let p = (self.ui.mouse - c) * vec2(1., -1.) / d;
        if near && self.job.is_none() {
            let delta = p.y.atan2(p.x) - self.orbit;
            self.orbit += delta.sin().atan2(delta.cos()) * (1. - (-dt * 6.).exp());
        } else {
            self.orbit -= dt * self.speed;
        }
        self.reach +=
            (p.normalize_or_zero() * 0.048 * self.hot - self.reach) * (1. - (-dt * 8.).exp());
        self.mat
            .set_uniform("motion", (self.time, self.rotation, self.orbit, self.hot));
        let grow = 1. - (1. - self.reveal).powi(3);
        self.mat.set_uniform(
            "touch",
            (
                self.reach.x,
                self.reach.y,
                (0.62 + 0.38 * grow) * (1. + self.pulse),
                self.echo,
            ),
        );
        gl_use_material(&self.mat);
        draw_rectangle(c.x - d / 2., c.y - d / 2., d, d, WHITE);
        gl_use_default_material();
        let compact = d < 340.;
        let title_size = if compact { 27 } else { 38 };
        let y = c.y;
        if let Some(j) = &self.job {
            let label = j
                .fraction
                .map(|f| format!("{:.0}%", 100. * f))
                .unwrap_or_else(|| format!("{}s", j.started.elapsed().as_secs()));
            draw_arc(
                c.x,
                y - 12.,
                90,
                34.,
                get_time() as f32 * 180.,
                2.,
                110.,
                rgb(0xcbbcff),
            );
            self.fonts
                .center(&label, c.x, y - 5., 22, true, rgb(0xf3f0ff));
            self.fonts
                .center("Exporting", c.x, y + 54., title_size, true, rgb(0xf3f0ff));
        } else {
            let finished = self.output.is_some();
            let badge = if compact { 34. } else { 46. };
            let by = y - if compact { 62. } else { 79. };
            boxy(
                Rect::new(c.x - badge / 2., by, badge, badge),
                13.,
                mix(rgb(0x474054), rgb(0x839b99), self.completion),
                rgb(0x211e2d),
            );
            icon(
                if finished {
                    Icon::Check
                } else if self.input.is_some() {
                    Icon::File
                } else {
                    Icon::Upload
                },
                c.x - badge * 0.27,
                by + badge * 0.23,
                badge * 0.54,
                if finished {
                    rgb(0x98e7c9)
                } else {
                    rgb(0xd9cefb)
                },
            );
            let title = if finished {
                "Complete"
            } else if self.input.is_some() && !self.options.is_empty() {
                "Ready to export"
            } else {
                "Drop a file"
            };
            self.fonts
                .center(title, c.x, y + 7., title_size, true, rgb(0xf5f3fb));
            let label = if finished {
                "Choose another file"
            } else if self.input.is_some() {
                "Replace file"
            } else {
                "Browse files"
            };
            let bw = self.fonts.width(label, 14, true) + 46.;
            let r = Rect::new(c.x - bw / 2., y + 22., bw, 32.);
            let (v, button) = self.ui.hit("browse", r, free);
            boxy(
                r,
                16.,
                mix(
                    rgb(0x423a56),
                    rgb(0xa694d0),
                    v.max(if self.key_focus && self.focus == 0 {
                        0.8
                    } else {
                        0.
                    }),
                ),
                mix(rgb(0x201d2b), rgb(0x322b42), v),
            );
            self.fonts
                .text(label, r.x + 15., r.y + 21., 14, true, rgb(0xdad3e8));
            icon(Icon::Open, r.right() - 26., r.y + 10., 12., rgb(0xb0a4c5));
            if clicked || button {
                self.pick(Pick::Source);
            }
        }
    }
    fn jpeg_settings(&self) -> bool {
        self.input.as_deref().is_some_and(backend::photo_input)
            && self
                .options
                .get(self.selected)
                .is_some_and(|t| t.id == "jpg-image")
    }
    fn open_editor(&mut self) {
        self.menu = None;
        self.menu_anim = 0.;
        self.focus = 4;
        self.panel_transition = PanelTransition {
            switch_at: get_time() + PANEL_FADE_OUT,
            closing: false,
        };
        self.editor = Some(if self.jpeg_settings() {
            Editor::Photo(crate::image_settings::PhotoEditor::new(self.photo))
        } else {
            Editor::Video(crate::video_settings::Editor::new(self.video))
        });
    }
    fn finish_editor(&mut self, action: Action) {
        if let Action::Photo(settings) = action {
            if self.photo != settings {
                self.output = None;
                self.error = None;
            }
            self.photo = settings;
        }
        if let Action::Apply(settings) = action {
            if settings != self.video {
                self.output = None;
                self.error = None;
            }
            self.video = settings;
        }
        self.panel_transition.close(get_time());
        self.focus = 4;
    }
    fn panel(&mut self, l: Layout) {
        let r = l.panel;
        rr(Rect::new(r.x + 1., r.y + 7., r.w, r.h), 20., rgb(0x090a10));
        let surface = rgb(0x16161f);
        boxy(r, 20., rgb(0x393744), surface);
        let position = self.panel_transition.position(get_time());
        let closing = self.panel_transition.closing;
        if closing && position <= -1. {
            self.editor = None;
        }
        if self.editor.is_none() {
            self.export_settings(l, true);
            return;
        }

        // Fade the contents through the panel surface. Glyphs stay on their
        // final display pixels for the whole transition, including at high DPI.
        if position < 0. {
            self.export_settings(l, false);
        } else if let Some(editor) = &mut self.editor {
            if let Some(action) = editor.paint(r, &self.fonts, &mut self.ui, !closing) {
                self.finish_editor(action);
            }
        }
        let cover = 1. - position.abs();
        if cover > 0. {
            let t = cover.min(1.) as f32;
            let content = inset(r, 10.);
            draw_rectangle(
                content.x,
                content.y,
                content.w,
                content.h,
                alpha(surface, t * t * (3. - 2. * t)),
            );
        }
    }
    fn export_settings(&mut self, l: Layout, interactive: bool) {
        let r = l.panel;
        let pad = 24.;
        let x = r.x + pad;
        let w = r.w - 2. * pad;
        self.fonts
            .text("Export settings", x, r.y + 45., 25, true, rgb(0xf0edf7));
        if self.video_source || self.jpeg_settings() {
            let area = Rect::new(r.right() - pad - 88., r.y + 21., 88., 30.);
            let (v, open) = self.ui.hit(
                "advanced-video",
                area,
                interactive && self.job.is_none() && self.picker.is_none() && self.menu.is_none(),
            );
            let changed = if self.jpeg_settings() {
                self.photo != Default::default()
            } else {
                self.video != VideoSettings::default()
            };
            boxy(
                area,
                8.,
                if self.key_focus && self.focus == 4 || changed {
                    rgb(0xa68ac7)
                } else {
                    rgb(0x463b52)
                },
                mix(rgb(0x251f30), rgb(0x393044), v),
            );
            icon(Icon::Sliders, area.x + 8., area.y + 9., 13., rgb(0xcbb4df));
            self.fonts.text(
                "Advanced",
                area.x + 25.,
                area.y + 20.,
                12,
                true,
                rgb(0xe0d2eb),
            );
            if open {
                self.open_editor();
            }
        }
        let source = Rect::new(x, r.y + 65., w, 53.);
        let free = self.job.is_none() && self.picker.is_none();
        let enabled = interactive && free && self.menu.is_none();
        let (s, click) = self.ui.hit("source", source, enabled);
        boxy(
            source,
            10.,
            mix(rgb(0x353341), rgb(0x6c5b88), s),
            mix(rgb(0x1e1d29), rgb(0x282433), s),
        );
        let fx = source.x + 11.;
        rr(Rect::new(fx, source.y + 10., 32., 32.), 8., rgb(0x302a40));
        icon(Icon::File, fx + 7., source.y + 17., 18., rgb(0xc4aafa));
        let fname = self
            .input
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "No file selected".into());
        self.fonts.text(
            &self.fonts.fit(&fname, w - 85., 15, true),
            fx + 43.,
            source.y + 23.,
            15,
            true,
            rgb(0xe0dce9),
        );
        if let Some(path) = &self.input {
            let format = source_format(path);
            let badge = self.fonts.fit(&format, (w - 175.).max(60.), 12, true);
            let bw = self.fonts.width(&badge, 12, true) + 14.;
            let left = fx + 43.;
            rr(Rect::new(left, source.y + 29., bw, 18.), 5., rgb(0x393044));
            self.fonts
                .text(&badge, left + 7., source.y + 42., 12, true, rgb(0xe7caff));
            self.fonts.text(
                &file_size(self.input_size),
                left + bw + 9.,
                source.y + 42.,
                12,
                false,
                rgb(0xbbb2c5),
            );
        } else {
            self.fonts.text(
                "Choose or drop a file",
                fx + 43.,
                source.y + 41.,
                12,
                false,
                rgb(0xa39aaf),
            );
        }
        icon(
            Icon::Replace,
            source.right() - 28.,
            source.y + 19.,
            15.,
            rgb(0x92899d),
        );
        if click {
            self.pick(Pick::Source);
        }
        let format = Rect::new(x, r.y + 157., w, 44.);
        let dest = Rect::new(x, r.y + 238., w, 44.);
        self.fonts
            .text("Output format", x, format.y - 10., 14, true, rgb(0xc7c1d3));
        self.fonts
            .text("Save to", x, dest.y - 10., 14, true, rgb(0xc7c1d3));
        let label = self
            .options
            .get(self.selected)
            .map(|t| t.label.clone())
            .unwrap_or_else(|| "Select a format".into());
        let dest_name = self
            .dest
            .as_ref()
            .map(|p| {
                p.file_name()
                    .unwrap_or(p.as_os_str())
                    .to_string_lossy()
                    .into_owned()
            })
            .unwrap_or_else(|| "Same folder as source".into());
        let has_formats = !self.options.is_empty();
        for (kind, rect, label, on, idx) in [
            (Menu::Format, format, label, has_formats, 1),
            (Menu::Destination, dest, dest_name, true, 2),
        ] {
            let open = self.menu == Some(kind);
            let id = if idx == 1 { "format" } else { "destination" };
            let (hover, clicked) = self.ui.hit(
                id,
                rect,
                interactive && free && on && (self.menu.is_none() || open),
            );
            let bright = hover.max(if open || self.key_focus && self.focus == idx {
                1.
            } else {
                0.
            });
            boxy(
                rect,
                9.,
                mix(rgb(0x3d3949), rgb(0x9480bd), bright),
                mix(rgb(0x1c1b26), rgb(0x252130), hover),
            );
            let ink = if on { rgb(0xe5dfef) } else { rgb(0x948c9f) };
            icon(
                if idx == 1 { Icon::File } else { Icon::Folder },
                x + 12.,
                rect.y + 13.,
                17.,
                rgb(0xaba2bb),
            );
            self.fonts.text(
                &self.fonts.fit(&label, w - 74., 15, false),
                x + 39.,
                rect.y + 28.,
                15,
                false,
                ink,
            );
            let pos = vec2(rect.right() - 21., rect.y + 22.);
            let anim = if self.display_menu == kind {
                self.menu_anim
            } else {
                0.
            };
            let dy = 3. * (1. - 2. * anim);
            draw_line(pos.x - 5., pos.y - dy * 0.5, pos.x, pos.y + dy, 1.5, ink);
            draw_line(pos.x, pos.y + dy, pos.x + 5., pos.y - dy * 0.5, 1.5, ink);
            if clicked {
                self.toggle(kind);
            }
        }
        let button = Rect::new(x, r.bottom() - pad - 43., w, 43.);
        let ready = has_formats && free;
        let (v, clicked) = self.ui.hit(
            "export",
            button,
            interactive && ready && self.menu.is_none(),
        );
        let fill = mix(
            if ready { rgb(0xc2aaff) } else { rgb(0x51445f) },
            if ready { rgb(0xd9c9ff) } else { rgb(0x63566e) },
            v,
        );
        if v > 0.01 {
            rr(inset(button, -2. * v), 12., alpha(rgb(0xb48df3), v * 0.18));
        }
        boxy(
            button,
            10.,
            if self.key_focus && self.focus == 3 {
                WHITE
            } else {
                mix(fill, rgb(0xe1ceff), 0.12)
            },
            fill,
        );
        let text = if self.job.is_some() {
            "Exporting…"
        } else if self.output.is_some() {
            "Show exported file"
        } else {
            "Export file"
        };
        self.fonts.center(
            text,
            button.center().x - 10.,
            button.y + 28.,
            16,
            true,
            if ready { rgb(0x251a35) } else { rgb(0xc1b1cc) },
        );
        let iw = self.fonts.width(text, 16, true);
        icon(
            Icon::Arrow,
            button.center().x + iw * 0.5 - 1.,
            button.y + 14.,
            15.,
            if ready { rgb(0x30203d) } else { rgb(0xc1b1cc) },
        );
        if clicked {
            if let Some(p) = &self.output {
                platform::reveal(p);
            } else {
                self.export();
            }
        }
        self.popup(
            if self.display_menu == Menu::Format {
                format
            } else {
                dest
            },
            l,
        );
    }
    fn popup(&mut self, anchor: Rect, l: Layout) {
        let opened = self.menu.is_some();
        ease(&mut self.menu_anim, if opened { 1. } else { 0. }, 24.);
        if self.menu_anim < 0.015 {
            return;
        }
        let format = self.display_menu == Menu::Format;
        let labels: Vec<(String, String)> = if format {
            self.options
                .iter()
                .map(|v| (v.label.clone(), v.ext.clone()))
                .collect()
        } else {
            vec![
                ("Same folder as source".into(), String::new()),
                ("Desktop".into(), String::new()),
                ("Choose folder…".into(), String::new()),
            ]
        };
        let rows = labels.len().min(5);
        if rows == 0 {
            return;
        }
        let height = rows as f32 * 32. + 12.;
        let top = if anchor.bottom() + height + 8. < l.h - 34. {
            anchor.bottom() + 5.
        } else {
            anchor.y - height - 5.
        };
        let y = top + (1. - self.menu_anim) * 9.;
        let r = Rect::new(anchor.x, y, anchor.w, height);
        let a = self.menu_anim;
        rr(
            Rect::new(r.x + 2., r.y + 5., r.w, r.h),
            11.,
            alpha(rgb(0x06060c), a * 0.9),
        );
        boxy(r, 11., alpha(rgb(0x766489), a), alpha(rgb(0x22202c), a));
        if r.contains(self.ui.mouse) && opened {
            let wheel = mouse_wheel().1;
            if wheel != 0. {
                let step = if wheel > 0. { -1 } else { 1 };
                self.scroll = (self.scroll as isize + step)
                    .clamp(0, labels.len().saturating_sub(rows) as isize)
                    as usize;
            }
        }
        self.scroll = self.scroll.min(labels.len() - rows);
        let mut pick = None;
        for (slot, (name, ext)) in labels.iter().skip(self.scroll).take(rows).enumerate() {
            let n = slot + self.scroll;
            let line = Rect::new(r.x + 5., r.y + 6. + slot as f32 * 32., r.w - 10., 31.);
            let (hover, clicked) = self.ui.hit(&format!("option-{format}-{n}"), line, opened);
            let selected = if format {
                n == self.selected
            } else {
                match &self.dest {
                    None => n == 0,
                    Some(d) => n == 1 && Some(d.clone()) == dirs::desktop_dir(),
                }
            };
            let active = self.active == n;
            let v = hover.max(if active && self.key_focus {
                1.
            } else if active {
                0.32
            } else {
                0.
            });
            rr(line, 6., alpha(mix(rgb(0x22202c), rgb(0x443951), v), a));
            if active && self.key_focus {
                rr(
                    Rect::new(line.x + 2., line.y + 7., 2., line.h - 14.),
                    1.,
                    alpha(rgb(0xd8b9ff), a),
                );
            }
            self.fonts.text(
                &self.fonts.fit(name, line.w - 86., 14, selected),
                line.x + 11.,
                line.y + 21.,
                14,
                selected,
                alpha(rgb(0xece6f4), a),
            );
            if !ext.is_empty() {
                let ew = self.fonts.width(ext, 12, false);
                self.fonts.text(
                    ext,
                    line.right() - 30. - ew,
                    line.y + 20.,
                    12,
                    false,
                    alpha(rgb(0xb1a5c0), a),
                );
            }
            if selected {
                icon(
                    Icon::Check,
                    line.right() - 24.,
                    line.y + 9.,
                    14.,
                    alpha(rgb(0xcbb1ff), a),
                );
            }
            if clicked {
                pick = Some(n);
            }
        }
        if labels.len() > rows {
            let span = height - 16.;
            let bar = span * rows as f32 / labels.len() as f32;
            let off = (span - bar) * self.scroll as f32 / (labels.len() - rows) as f32;
            rr(
                Rect::new(r.right() - 4., r.y + 8. + off, 2., bar),
                1.,
                alpha(rgb(0x9b87af), a),
            );
        }
        if let Some(i) = pick {
            self.choose(i);
        } else if opened
            && is_mouse_button_pressed(MouseButton::Left)
            && !r.contains(self.ui.mouse)
            && !anchor.contains(self.ui.mouse)
        {
            self.menu = None;
        }
    }
    fn footer(&self, l: Layout) {
        let edge = if l.stack { 24. } else { l.w * 0.045 };
        let y = l.h - 28.;
        draw_rectangle(edge, y - 22., l.w - edge * 2., 1., rgb(0x282834));
        let (msg, color) = if let Some(e) = &self.error {
            (e.clone(), rgb(0xffb6a4))
        } else if let Some(o) = &self.output {
            (format!("Exported  ·  {}", o.display()), rgb(0x9bd9bd))
        } else if self.job.is_some() {
            ("Export in progress".into(), rgb(0xc8b3fa))
        } else if self.input.is_some() {
            ("Ready to export".into(), rgb(0xb8a9ce))
        } else {
            ("Waiting for a file".into(), rgb(0xa9a3b7))
        };
        draw_circle(edge + 3., y + 2., 3., color);
        let remaining = if l.stack {
            l.w - 70.
        } else {
            l.w - edge * 2. - 165.
        };
        self.fonts.text(
            &self.fonts.fit(&msg, remaining, 13, false),
            edge + 16.,
            y + 7.,
            13,
            false,
            color,
        );
        if self.error.is_some()
            && self.fonts.width(&msg, 13, false) > remaining
            && self.ui.mouse.y > y - 22.
        {
            let words: Vec<_> = msg.split_whitespace().collect();
            let mut lines = vec![String::new()];
            for word in words {
                let line = lines.last_mut().unwrap();
                let next = format!("{} {}", line, word);
                if self.fonts.width(&next, 14, false) > remaining && !line.is_empty() {
                    lines.push(word.into());
                } else {
                    *line = next.trim_start().into();
                }
            }
            let top = y - 30. - lines.len() as f32 * 19.;
            boxy(
                Rect::new(edge, top, remaining + 22., lines.len() as f32 * 19. + 16.),
                8.,
                rgb(0x68505c),
                rgb(0x29212b),
            );
            for (i, line) in lines.iter().enumerate() {
                self.fonts.text(
                    line,
                    edge + 10.,
                    top + 19. + i as f32 * 19.,
                    14,
                    false,
                    color,
                );
            }
        }
        if !l.stack {
            self.fonts.text(
                "Open file",
                l.w - edge - 125.,
                y + 7.,
                13,
                false,
                rgb(0xa69eaf),
            );
            boxy(
                Rect::new(l.w - edge - 65., y - 10., 65., 24.),
                6.,
                rgb(0x393440),
                rgb(0x191822),
            );
            self.fonts.center(
                "Ctrl + O",
                l.w - edge - 32.5,
                y + 7.,
                12,
                false,
                rgb(0xb5aac1),
            );
        }
    }
}
fn prefix_match(options: &[Target], prefix: &str, start: usize) -> Option<usize> {
    (0..options.len())
        .map(|offset| (start + offset) % options.len())
        .find(|&i| {
            let opt = &options[i];
            [&*opt.label, opt.ext.trim_start_matches('.')]
                .iter()
                .any(|value| {
                    value
                        .get(..prefix.len())
                        .is_some_and(|s| s.eq_ignore_ascii_case(prefix))
                })
        })
}

fn source_format(path: &Path) -> String {
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    for ext in ["tar.gz", "tar.bz2", "tar.xz", "tar.zst"] {
        if name.ends_with(&format!(".{ext}")) {
            return ext.to_ascii_uppercase();
        }
    }
    path.extension()
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string_lossy().to_uppercase())
        .unwrap_or_else(|| "No extension".into())
}

fn file_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / 1048576.)
    } else {
        format!("{:.2} GB", bytes as f64 / 1073741824.)
    }
}
