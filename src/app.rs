use crate::{
    capture::Capture,
    gesture::{Event, Gestures, Settings, Signals},
    input,
};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, RichText, Stroke, Vec2};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
use tray_icon::{
    Icon, TrayIcon, TrayIconBuilder,
    menu::{Menu, MenuEvent, MenuItem},
};

const MINT: Color32 = Color32::from_rgb(69, 231, 189);
const BASE: Color32 = Color32::from_rgb(15, 22, 27);
const PANEL: Color32 = Color32::from_rgb(25, 36, 42);
const MUTED: Color32 = Color32::from_rgb(163, 185, 188);
#[derive(PartialEq, Clone, Copy)]
enum Page {
    Control,
    Practice,
    Settings,
}
#[derive(PartialEq, Clone, Copy)]
enum Mode {
    Practice,
    Desktop,
    Paused,
    Recentering,
}
fn prefs() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("VisionMouse/settings.json"))
}
pub fn logo() -> image::RgbaImage {
    image::load_from_memory(include_bytes!("../assets/window-icon.png"))
        .expect("embedded PNG")
        .resize(128, 128, image::imageops::FilterType::Lanczos3)
        .into_rgba8()
}
#[derive(Default)]
struct StableCenter {
    first: Option<([f32; 2], f64)>,
    samples: u32,
}
impl StableCenter {
    fn observe(&mut self, s: Signals, cfg: Settings, time: f64) -> Option<[f32; 2]> {
        if s.eyes.iter().any(|v| *v < cfg.eye) || (cfg.mouth_pause && s.mouth >= cfg.mouth * 0.72) {
            *self = Self::default();
            return None;
        }
        let (anchor, start) = *self.first.get_or_insert((s.nose, time));
        if (anchor[0] - s.nose[0]).hypot(anchor[1] - s.nose[1]) > 0.012 {
            self.first = Some((s.nose, time));
            self.samples = 1;
            return None;
        }
        self.samples += 1;
        (self.samples >= 4 && time - start >= 0.22).then_some(s.nose)
    }
}
pub struct App {
    stable: StableCenter,
    cameras: Vec<nokhwa::utils::CameraInfo>,
    selected: Option<String>,
    restart_camera: bool,
    overlay_preview: bool,
    capture: Option<Capture>,
    stopping: bool,
    frame: Option<egui::TextureHandle>,
    brand: egui::TextureHandle,
    signals: Option<Signals>,
    last: Option<Instant>,
    start: Instant,
    latency: f32,
    loss_epoch: u64,
    gesture: Gestures,
    cfg: Settings,
    center: Option<[f32; 2]>,
    mode: Mode,
    page: Page,
    status: String,
    error: String,
    key_down: bool,
    show_camera: bool,
    overlay: bool,
    demo: Option<Instant>,
    cursor: [f32; 2],
    hits: u32,
    scroll: i32,
    action: String,
    tray: Option<TrayIcon>,
    quit: bool,
    previous: Mode,
}
impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ctx = &cc.egui_ctx;
        let mut v = egui::Visuals::dark();
        v.panel_fill = BASE;
        v.window_fill = PANEL;
        v.override_text_color = Some(Color32::from_rgb(220, 232, 232));
        v.widgets.inactive.bg_fill = Color32::from_rgb(42, 59, 65);
        v.selection.bg_fill = Color32::from_rgb(22, 108, 93);
        ctx.set_visuals(v);
        ctx.style_mut(|s| {
            s.spacing.button_padding = Vec2::new(14., 9.);
            s.spacing.item_spacing = Vec2::new(10., 9.);
        });
        let img = logo();
        let brand = ctx.load_texture(
            "VisionMouse",
            egui::ColorImage::from_rgba_unmultiplied([128, 128], img.as_raw()),
            Default::default(),
        );
        let menu = Menu::new();
        let show = MenuItem::with_id("show", "Show VisionMouse", true, None);
        let quit = MenuItem::with_id("quit", "Quit VisionMouse", true, None);
        let _ = menu.append_items(&[&show, &quit]);
        let tray = Icon::from_rgba(img.into_raw(), 128, 128)
            .ok()
            .and_then(|ico| {
                TrayIconBuilder::new()
                    .with_menu(Box::new(menu))
                    .with_icon(ico)
                    .with_tooltip("VisionMouse")
                    .build()
                    .ok()
            });
        let wake = ctx.clone();
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            wake.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            wake.send_viewport_cmd(egui::ViewportCommand::Focus);
            wake.data_mut(|d| d.insert_temp(egui::Id::new("tray-action"), event.id.0.clone()));
            wake.request_repaint();
        }));
        let cfg = prefs()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let devices = crate::capture::cameras();
        let camera_error = devices
            .as_ref()
            .err()
            .map(|e| format!("Camera list: {e}"))
            .unwrap_or_default();
        let cameras = devices.unwrap_or_default();
        let selected = cameras.first().map(|d| d.misc());
        Self {
            cameras,
            selected,
            restart_camera: false,
            overlay_preview: false,
            stable: Default::default(),
            capture: None,
            stopping: false,
            frame: None,
            brand,
            signals: None,
            last: None,
            start: Instant::now(),
            latency: 0.,
            loss_epoch: 0,
            gesture: Default::default(),
            cfg,
            center: None,
            mode: Mode::Practice,
            page: Page::Control,
            status: "Camera off".into(),
            error: camera_error,
            key_down: false,
            show_camera: true,
            overlay: false,
            demo: None,
            cursor: [0.5; 2],
            hits: 0,
            scroll: 0,
            action: "Waiting".into(),
            tray,
            quit: false,
            previous: Mode::Practice,
        }
    }
    fn disarm(&mut self) {
        if matches!(self.mode, Mode::Paused | Mode::Recentering) {
            self.center = None;
        }
        self.mode = Mode::Practice;
        self.previous = Mode::Practice;
        self.gesture = Default::default();
    }
    fn stop(&mut self) {
        if let Some(c) = &self.capture {
            c.stop();
            self.stopping = true;
        }
        self.disarm();
        self.frame = None;
        self.signals = None;
        self.center = None;
        self.last = None;
        self.status = "Camera off".into();
    }
    fn toggle_pause(&mut self) {
        self.gesture.clear_eye_history();
        if self.mode == Mode::Paused {
            self.mode = Mode::Recentering;
            self.stable = Default::default();
        } else {
            if self.mode != Mode::Recentering {
                self.previous = self.mode;
            }
            self.mode = Mode::Paused;
        }
    }
    fn poll(&mut self, ctx: &egui::Context) {
        if let Some(start) = self.demo {
            let t = start.elapsed().as_secs_f64() % 6.;
            let target = self.target();
            let dx = (target[0] - self.cursor[0]) * 600.;
            let dy = (target[1] - self.cursor[1]) * 300.;
            let distance = dx.hypot(dy);
            let mut s = Signals {
                nose: [0.5; 2],
                eyes: [0.45; 2],
                mouth: 0.,
            };
            if t < 2.5 && distance > 2. {
                let offset = 0.025 + (distance / 45000.).sqrt();
                s.nose = [0.5 + offset * dx / distance, 0.5 + offset * dy / distance];
            }
            if (2.6..2.76).contains(&t) || (2.9..3.06).contains(&t) {
                s.eyes = [0.; 2];
            }
            if (3.5..4.2).contains(&t) {
                s.eyes[1] = 0.;
            }
            if (4.4..4.7).contains(&t) || (5.3..5.6).contains(&t) {
                s.mouth = 1.;
            }
            self.signals = Some(s);
            self.process(s, self.start.elapsed().as_secs_f64());
            return;
        }
        let key = input::pause_key();
        if key && !self.key_down && self.signals.is_some() && self.center.is_some() {
            self.toggle_pause();
        }
        self.key_down = key;
        if self.stopping {
            if self.capture.as_ref().is_some_and(|c| c.finished()) {
                self.capture = None;
                self.stopping = false;
                if std::mem::take(&mut self.restart_camera) {
                    self.start_camera(ctx);
                }
            }
            return;
        }
        let frame = self
            .capture
            .as_ref()
            .and_then(|c| c.latest.lock().unwrap().take());
        if let Some(frame) = frame {
            match frame {
                Err(e) => {
                    self.stop();
                    self.error = e;
                    return;
                }
                Ok(f) => {
                    if self.loss_epoch != f.loss_epoch {
                        self.disarm();
                        self.loss_epoch = f.loss_epoch;
                    }
                    if self.last.is_some_and(|t| {
                        f.time.saturating_duration_since(t) > Duration::from_millis(500)
                    }) {
                        self.disarm();
                    }
                    self.last = Some(f.time);
                    self.latency = f.inference_ms;
                    if let Some(t) = &mut self.frame {
                        t.set(f.image, Default::default())
                    } else {
                        self.frame = Some(ctx.load_texture("camera", f.image, Default::default()));
                    }
                    self.signals = f.signals;
                    if f.time.elapsed() > Duration::from_millis(500) {
                        self.signals = None;
                    }
                    if let Some(s) = self.signals {
                        self.status = "Face detected".into();
                        self.process(s, f.time.duration_since(self.start).as_secs_f64());
                    } else {
                        self.disarm();
                        self.status = "Face lost".into();
                    }
                }
            }
        }
        if self
            .last
            .is_some_and(|t| t.elapsed() > Duration::from_millis(500))
        {
            self.disarm();
            self.signals = None;
            self.status = "Waiting for fresh frames".into();
        }
    }
    fn process(&mut self, s: Signals, time: f64) {
        if self.mode == Mode::Recentering {
            if let Some(new_center) = self.stable.observe(s, self.cfg, time) {
                self.center = Some(new_center);
                self.gesture = Default::default();
                self.mode = self.previous;
            }
            return;
        }
        if let Some(center) = self.center {
            for event in self.gesture.update(s, center, self.cfg, time) {
                if event == Event::Pause {
                    self.toggle_pause();
                    continue;
                }
                if self.mode == Mode::Paused {
                    continue;
                }
                self.action = match event {
                    Event::Move(..) => "Moving",
                    Event::Click => "Left click",
                    Event::RightClick => "Right click",
                    Event::Scroll(v) => {
                        if v > 0 {
                            "Scroll up"
                        } else {
                            "Scroll down"
                        }
                    }
                    Event::Pause => "Paused",
                }
                .into();
                if self.mode == Mode::Desktop && self.demo.is_none() {
                    if !input::send(event) {
                        self.disarm();
                        self.error =
                            "Windows could not deliver input. Desktop control stopped.".into();
                        break;
                    }
                } else {
                    match event {
                        Event::Move(x, y) => {
                            self.cursor[0] = (self.cursor[0] + x / 600.).clamp(0., 1.);
                            self.cursor[1] = (self.cursor[1] + y / 300.).clamp(0., 1.);
                        }
                        Event::Click => {
                            let t = self.target();
                            if (self.cursor[0] - t[0]).abs() < 0.09
                                && (self.cursor[1] - t[1]).abs() < 0.13
                            {
                                self.hits += 1;
                            }
                        }
                        Event::Scroll(d) => self.scroll = (self.scroll - d / 120).clamp(0, 12),
                        _ => {}
                    }
                }
            }
        }
    }
    fn target(&self) -> [f32; 2] {
        [[0.65, 0.45], [0.28, 0.68], [0.75, 0.27]][(self.hits % 3) as usize]
    }
    fn state(&self) -> &str {
        if self.demo.is_some() {
            if self.mode == Mode::Paused {
                "Gesture demo · paused"
            } else {
                "Gesture demo · simulated input"
            }
        } else if self.signals.is_none() {
            &self.status
        } else {
            match self.mode {
                Mode::Paused => "Paused",
                Mode::Recentering => "Hold still to set your new center",
                Mode::Desktop => "Desktop control active",
                Mode::Practice => {
                    if self.center.is_some() {
                        "Practice mode"
                    } else {
                        "Ready to calibrate"
                    }
                }
            }
        }
    }
    fn start_camera(&mut self, ctx: &egui::Context) {
        if let Some(device) = self.selected.clone() {
            self.error.clear();
            self.status = "Opening camera…".into();
            self.capture = Some(Capture::start(ctx.clone(), device));
        }
    }
    fn camera_selector(&mut self, ui: &mut egui::Ui) {
        let old = self.selected.clone();
        ui.horizontal_wrapped(|ui| {
            let label = self
                .cameras
                .iter()
                .find(|c| Some(c.misc()) == self.selected)
                .map(|c| c.human_name())
                .unwrap_or_else(|| "No camera available".into());
            egui::ComboBox::from_label("Camera")
                .selected_text(label)
                .show_ui(ui, |ui| {
                    for c in &self.cameras {
                        ui.selectable_value(
                            &mut self.selected,
                            Some(c.misc()),
                            format!("{} ({})", c.human_name(), c.index()),
                        );
                    }
                });
            if ui.button("Refresh cameras").clicked() {
                match crate::capture::cameras() {
                    Ok(devices) => {
                        self.cameras = devices;
                        if !self.cameras.iter().any(|c| Some(c.misc()) == self.selected) {
                            self.selected = self.cameras.first().map(|d| d.misc());
                        }
                    }
                    Err(e) => self.error = format!("Could not refresh cameras: {e}"),
                }
            }
        });
        if old != self.selected && self.capture.is_some() {
            self.stop();
            self.restart_camera = self.selected.is_some();
        }
    }
    fn controls(&mut self, ui: &mut egui::Ui) {
        if self.demo.is_some() {
            if ui.button("Exit demo").clicked() {
                self.demo = None;
                self.stop();
                self.page = Page::Control;
                self.hits = 0;
                self.scroll = 0;
                self.action = "Waiting".into();
            }
            return;
        }
        ui.horizontal_wrapped(|ui| {
            if self.capture.is_none() {
                if ui
                    .add_enabled_ui(self.selected.is_some(), |ui| primary(ui, "Start camera"))
                    .inner
                {
                    self.start_camera(ui.ctx());
                }
                if self.capture.is_none() && ui.button("Try gesture demo").clicked() {
                    self.disarm();
                    self.demo = Some(Instant::now());
                    self.cursor = [0.5; 2];
                    self.center = Some([0.5; 2]);
                    self.hits = 0;
                    self.scroll = 0;
                    self.page = Page::Practice;
                }
                return;
            } else if ui
                .add_enabled(!self.stopping, egui::Button::new("Stop camera"))
                .clicked()
            {
                self.stop();
            }
            if ui
                .add_enabled(
                    self.signals.is_some(),
                    egui::Button::new(if self.center.is_some() {
                        "Recenter"
                    } else {
                        "Set neutral position"
                    }),
                )
                .clicked()
            {
                self.disarm();
                self.center = self.signals.map(|s| s.nose);
                self.cursor = [0.5; 2];
                self.page = Page::Practice;
            }
            if ui
                .add_enabled(
                    matches!(self.mode, Mode::Practice | Mode::Desktop)
                        && self.center.is_some()
                        && self.signals.is_some(),
                    egui::Button::new(if self.mode == Mode::Desktop {
                        "Practice only"
                    } else {
                        "Enable desktop control"
                    }),
                )
                .clicked()
            {
                if self.mode == Mode::Desktop {
                    self.mode = Mode::Practice;
                    self.page = Page::Practice;
                } else {
                    self.mode = Mode::Desktop;
                    self.page = Page::Control;
                }
                self.gesture = Default::default();
            }
            if ui
                .add_enabled(
                    self.signals.is_some() && self.center.is_some(),
                    egui::Button::new(if self.mode == Mode::Paused {
                        "Resume · F8"
                    } else {
                        "Pause · F8"
                    }),
                )
                .clicked()
            {
                self.toggle_pause();
            }
        });
    }
    fn camera(&self, ui: &mut egui::Ui) {
        let size = Vec2::new(
            ui.available_width(),
            (ui.available_width() * 0.44).clamp(175., 310.),
        );
        let (r, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        let p = ui.painter();
        p.rect_filled(r, 12., Color32::from_rgb(11, 19, 23));
        if let Some(t) = &self.frame {
            let fit = (size.x / t.size_vec2().x).min(size.y / t.size_vec2().y);
            p.image(
                t.id(),
                egui::Rect::from_center_size(r.center(), t.size_vec2() * fit),
                egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
                Color32::WHITE,
            );
        } else {
            let c = r.center() - Vec2::new(0., 16.);
            for radius in [38., 62., 86.] {
                p.circle_stroke(
                    c,
                    radius,
                    Stroke::new(1.0_f32, Color32::from_rgb(34, 52, 57)),
                );
            }
            p.image(
                self.brand.id(),
                egui::Rect::from_center_size(c, Vec2::splat(78.)),
                egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
                Color32::WHITE,
            );
            p.text(
                c + Vec2::new(0., 70.),
                Align2::CENTER_CENTER,
                "Camera preview",
                FontId::proportional(16.),
                MUTED,
            );
        }
    }
    fn practice(&self, ui: &mut egui::Ui) {
        ui.label("Move the mint pointer onto the target and blink twice to select it.");
        let (r, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 180.), egui::Sense::hover());
        let p = ui.painter();
        p.rect_filled(r, 12., PANEL);
        // A page of horizontal rules makes each practice scroll step visible.
        let page = ui.painter().with_clip_rect(r.shrink(10.));
        for row in 0..22 {
            let y = r.top() + 18. + (row - self.scroll) as f32 * 25.;
            let width = if row % 3 == 0 { 0.32 } else { 0.62 };
            page.line_segment(
                [
                    Pos2::new(r.left() + 16., y),
                    Pos2::new(r.left() + r.width() * width, y),
                ],
                Stroke::new(2.0_f32, Color32::from_rgb(43, 58, 65)),
            );
        }
        let pos = |xy: [f32; 2]| r.left_top() + Vec2::new(r.width() * xy[0], r.height() * xy[1]);
        let t = pos(self.target());
        p.circle_stroke(t, 18., Stroke::new(2.0_f32, MUTED));
        p.circle_filled(t, 5., MUTED);
        p.circle_filled(pos(self.cursor), 7., MINT);
        ui.columns(3, |cols| {
            for (col, (name, value)) in cols.iter_mut().zip([
                ("Targets selected", self.hits.to_string()),
                ("Scroll position", self.scroll.to_string()),
                ("Last gesture", self.action.clone()),
            ]) {
                egui::Frame::new()
                    .fill(PANEL)
                    .corner_radius(8)
                    .inner_margin(12)
                    .show(col, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.colored_label(MUTED, name);
                        ui.heading(value);
                    });
            }
        });
        self.meters(ui);
    }
    fn meters(&self, ui: &mut egui::Ui) {
        if let Some(s) = self.signals {
            ui.add_space(6.);
            ui.heading("Gesture signals");
            for (label, v, t) in [
                ("Left eye", s.eyes[0], self.cfg.eye),
                ("Right eye", s.eyes[1], self.cfg.eye),
                ("Mouth", s.mouth, self.cfg.mouth),
            ] {
                let meter = ui.add(
                    egui::ProgressBar::new((v / 0.8).clamp(0., 1.))
                        .text(format!("{label}    {v:.2}   /   threshold {t:.2}")),
                );
                let x = meter.rect.left() + meter.rect.width() * t / 0.8;
                ui.painter()
                    .vline(x, meter.rect.y_range(), Stroke::new(2.0_f32, MINT));
            }
        }
    }
    fn settings(&mut self, ui: &mut egui::Ui) {
        let cfg = &mut self.cfg;
        ui.checkbox(&mut cfg.mouth_pause, "Pause with mouth gesture");
        for (label, val, range) in [
            ("Pointer speed", &mut cfg.speed, 0.3..=2.5),
            ("Responsiveness", &mut cfg.smoothing, 0.1..=0.9),
            ("Eye closure threshold", &mut cfg.eye, 0.06..=0.38),
            ("Mouth opening threshold", &mut cfg.mouth, 0.08..=0.8),
        ] {
            ui.add(egui::Slider::new(val, range).text(label));
        }
        self.meters(ui);
        if ui.button("Save settings").clicked() {
            let result = (|| -> anyhow::Result<()> {
                let path = prefs().ok_or_else(|| anyhow::anyhow!("Missing settings directory"))?;
                std::fs::create_dir_all(path.parent().unwrap())?;
                let temp = path.with_extension(format!("{}.tmp", std::process::id()));
                std::fs::write(&temp, serde_json::to_vec_pretty(&self.cfg)?)?;
                std::fs::rename(temp, path)?;
                Ok(())
            })();
            self.error = result.map_or_else(
                |e| format!("Save failed: {e}"),
                |_| "Settings saved.".into(),
            );
        }
    }
}
fn primary(ui: &mut egui::Ui, s: &str) -> bool {
    ui.add(egui::Button::new(RichText::new(s).strong().color(BASE)).fill(MINT))
        .clicked()
}
impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if ctx
            .data_mut(|d| d.remove_temp::<String>(egui::Id::new("tray-action")))
            .as_deref()
            == Some("quit")
        {
            self.quit = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if !self.quit
            && self.tray.is_some()
            && self.capture.is_some()
            && ctx.input(|i| i.viewport().close_requested())
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
        self.poll(ctx);
        ctx.request_repaint_after(Duration::from_millis(45));
        egui::SidePanel::left("nav")
            .exact_width(162.)
            .resizable(false)
            .frame(egui::Frame::new().fill(PANEL).inner_margin(16))
            .show(ctx, |ui| {
                ui.image((self.brand.id(), Vec2::splat(48.)));
                ui.heading("VisionMouse");
                ui.add_space(26.);
                for (p, title) in [
                    (Page::Control, "Control room"),
                    (Page::Practice, "Practice"),
                    (Page::Settings, "Settings"),
                ] {
                    if ui
                        .selectable_label(self.page == p, RichText::new(title).size(16.))
                        .clicked()
                    {
                        self.page = p;
                        if p == Page::Practice {
                            self.disarm();
                        }
                    }
                }
                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    if self.tray.is_some() && ui.button("Minimize").clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                    }
                    ui.checkbox(&mut self.overlay, "Status overlay");
                });
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BASE).inner_margin(24))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.label(RichText::new(self.state()).color(MINT).strong());
                    ui.heading(
                        RichText::new(match self.page {
                            Page::Control => "Control room",
                            Page::Practice => "Practice",
                            Page::Settings => "Tracking settings",
                        })
                        .size(32.),
                    );
                    if !self.error.is_empty() {
                        ui.label(&self.error);
                    }
                    ui.add_space(8.);
                    match self.page {
                        Page::Control => {
                            if self.demo.is_none() {
                                self.camera_selector(ui);
                            }
                            ui.checkbox(&mut self.show_camera, "Camera preview");
                            if self.show_camera {
                                self.camera(ui);
                            }
                            ui.add_space(4.);
                            ui.label(
                                "Face the camera comfortably, then set your neutral position.",
                            );
                            self.controls(ui);
                            ui.separator();
                            ui.heading("Gesture guide");
                            egui::Grid::new("guide").spacing([26., 8.]).show(ui, |ui| {
                                for (a, b) in [
                                    ("Move", "Lean away from center"),
                                    ("Left click", "Blink twice"),
                                    ("Right click", "Close both eyes for 0.8 seconds"),
                                    ("Scroll", "Close one eye"),
                                    (
                                        "Pause or resume",
                                        if self.cfg.mouth_pause {
                                            "Open your mouth or press F8"
                                        } else {
                                            "Press F8"
                                        },
                                    ),
                                ] {
                                    ui.strong(a);
                                    ui.label(b);
                                    ui.end_row();
                                }
                            });
                        }
                        Page::Practice => {
                            self.practice(ui);
                            self.controls(ui);
                        }
                        Page::Settings => {
                            self.settings(ui);
                            ui.separator();
                            if self.signals.is_some() {
                                ui.label(format!("Frame processing   {:.0} ms", self.latency));
                            }
                            self.controls(ui);
                        }
                    }
                })
            });
        if self.overlay {
            let label = self.state().to_owned();
            let action = self.action.clone();
            ctx.show_viewport_immediate(
                egui::ViewportId::from_hash_of("overlay"),
                egui::ViewportBuilder::default()
                    .with_title("VisionMouse status")
                    .with_inner_size(if self.overlay_preview {
                        [270., 290.]
                    } else {
                        [245., 105.]
                    })
                    .with_always_on_top()
                    .with_resizable(false)
                    .with_active(false),
                |ctx, _| {
                    if ctx.input(|i| i.viewport().close_requested()) {
                        self.overlay = false;
                    }
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.colored_label(MINT, &label);
                        ui.label(&action);
                        ui.checkbox(&mut self.overlay_preview, "Show camera preview");
                        if self.overlay_preview {
                            if let Some(frame) = &self.frame {
                                let size = frame.size_vec2();
                                ui.image((
                                    frame.id(),
                                    size * (ui.available_width() / size.x).min(180. / size.y),
                                ));
                            } else {
                                ui.label("Waiting for camera");
                            }
                        }
                    });
                },
            );
        }
    }
}

#[cfg(test)]
mod resume_tests {
    use super::*;
    fn sample(x: f32, mouth: f32) -> Signals {
        Signals {
            nose: [x, 0.5],
            eyes: [0.4; 2],
            mouth,
        }
    }
    #[test]
    fn resuming_after_a_posture_change_waits_for_a_new_stable_center() {
        let mut center = StableCenter::default();
        let cfg = Settings::default();
        for (t, x, m) in [
            (0., 0.3, 0.6),
            (0.2, 0.4, 0.),
            (0.3, 0.65, 0.),
            (0.4, 0.65, 0.),
            (0.5, 0.65, 0.),
        ] {
            assert!(center.observe(sample(x, m), cfg, t).is_none());
        }
        let new_center = center.observe(sample(0.65, 0.), cfg, 0.6).unwrap();
        assert_eq!(new_center, [0.65, 0.5]);
        assert!(
            Gestures::default()
                .update(sample(0.65, 0.), new_center, cfg, 0.7)
                .is_empty()
        );
    }
    #[test]
    fn legacy_settings_enable_mouth_pause_and_disabled_gesture_does_not_pause() {
        let mut cfg: Settings = serde_json::from_str(r#"{"speed":1.2}"#).unwrap();
        assert!(cfg.mouth_pause);
        cfg.mouth_pause = false;
        assert!(
            !Gestures::default()
                .update(sample(0.5, 0.8), [0.5; 2], cfg, 0.)
                .contains(&Event::Pause)
        );
    }
}
