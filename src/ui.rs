//! Native capture workspace. No remote fonts, analytics, or web content.
use crate::{controller::Controller, core::Capture, APP_NAME};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32 as C, FontId as F, Layout, Pos2, Rect, RichText as R,
    Sense, Stroke,
};
use std::{
    collections::BTreeSet,
    fs, io,
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Duration, Instant, SystemTime},
};

const PAPER: C = C::from_rgb(246, 246, 239);
const WHITE: C = C::from_rgb(253, 253, 248);
const INK: C = C::from_rgb(24, 32, 37);
const MUTED: C = C::from_rgb(76, 86, 90);
const LINE: C = C::from_rgb(199, 204, 194);
const DARK: C = C::from_rgb(19, 27, 32);
const STAGE: C = C::from_rgb(29, 40, 46);
const SOFT: C = C::from_rgb(180, 194, 191);
const LIME: C = C::from_rgb(195, 247, 122);
const FOCUS: C = C::from_rgb(26, 97, 164);
const LIGHT: C = C::from_rgb(235, 241, 231);

fn mono(s: impl Into<String>, size: f32, color: C) -> R {
    R::new(s).monospace().size(size).color(color)
}
fn txt(s: impl Into<String>, size: f32, color: C) -> R {
    R::new(s).size(size).color(color)
}
fn file_name(p: &Path) -> String {
    p.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}
fn folder_name(p: &Path) -> String {
    p.parent()
        .and_then(Path::file_name)
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Library".into())
}
fn date(when: SystemTime, format: &str) -> String {
    let d: chrono::DateTime<chrono::Local> = when.into();
    d.format(format).to_string()
}
fn action(ui: &mut egui::Ui, s: &str, fill: C, fg: C, stroke: C) -> egui::Response {
    ui.add(
        egui::Button::new(txt(s, 13., fg).strong())
            .fill(fill)
            .stroke(Stroke::new(1.0_f32, stroke))
            .corner_radius(4.)
            .min_size(vec2(0., 31.)),
    )
}
fn frame(color: C, margin: egui::Margin) -> egui::Frame {
    egui::Frame::new().fill(color).inner_margin(margin)
}
fn rule(ui: &mut egui::Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.), Sense::hover());
    ui.painter().rect_filled(r, 0., LINE);
}
fn mark(p: &egui::Painter, o: Pos2, size: f32, color: C) {
    let pt = |x: f32, y: f32| o + vec2(x * size / 32., y * size / 32.);
    let poly = |a: &[(f32, f32)]| {
        p.add(egui::Shape::convex_polygon(
            a.iter().map(|&(x, y)| pt(x, y)).collect(),
            color,
            Stroke::NONE,
        ));
    };
    poly(&[(2., 7.), (7., 2.), (7., 26.), (2., 31.)]);
    poly(&[(8., 3.), (27., 22.), (23., 26.), (8., 11.)]);
    poly(&[(25., 6.), (30., 1.), (30., 25.), (25., 30.)]);
}
fn icon_data() -> egui::IconData {
    let size = 64;
    let mut rgba = vec![0; size * size * 4];
    for y in 0..size {
        for x in 0..size {
            let x0 = (x as f32 - 8.) / 1.5;
            let y0 = (y as f32 - 8.) / 1.5;
            let l = (2.0..=7.0).contains(&x0) && y0 >= 9. - x0 && y0 <= 33. - x0;
            let r = (25.0..=30.0).contains(&x0) && y0 >= 31. - x0 && y0 <= 55. - x0;
            let d = (8.0..=26.0).contains(&x0) && y0 >= x0 - 5. && y0 <= x0 + 3.;
            let c = if l || r || d { LIME } else { DARK };
            rgba[(y * size + x) * 4..(y * size + x) * 4 + 4].copy_from_slice(&c.to_array());
        }
    }
    egui::IconData {
        rgba,
        width: size as u32,
        height: size as u32,
    }
}
pub fn run(mut controller: Controller, smoke: bool) -> eframe::Result<()> {
    let background_requested = !smoke && std::env::args_os().any(|a| a == "--background");
    let viewport = egui::ViewportBuilder::default()
        .with_visible(!background_requested)
        .with_inner_size([408., 540.])
        .with_min_inner_size([360., 465.])
        .with_icon(icon_data());
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        APP_NAME,
        options,
        Box::new(move |cc| {
            let mut s = (*cc.egui_ctx.style()).clone();
            let mut v = egui::Visuals::light();
            v.panel_fill = PAPER;
            v.window_fill = WHITE;
            v.extreme_bg_color = WHITE;
            v.override_text_color = Some(INK);
            v.selection.bg_fill = C::from_rgb(184, 218, 248);
            v.selection.stroke = Stroke::new(1.5_f32, FOCUS);
            v.widgets.hovered.bg_stroke = Stroke::new(1.5_f32, FOCUS);
            v.widgets.active.bg_stroke = Stroke::new(1.5_f32, FOCUS);
            s.visuals = v;
            s.spacing.button_padding = vec2(12., 6.);
            s.spacing.item_spacing = vec2(8., 7.);
            cc.egui_ctx.set_style(s);
            let tray_problem = if smoke {
                None
            } else {
                controller.tray(cc).err()
            };
            if background_requested && !controller.has_tray() {
                cc.egui_ctx
                    .send_viewport_cmd(egui::ViewportCommand::Visible(true));
                cc.egui_ctx.request_repaint();
            }
            let mut app = VaultUi::new(controller, smoke, cc.egui_ctx.clone());
            if let Some(e) = tray_problem {
                app.note(format!("Tray unavailable: {e}"));
            }
            Ok(Box::new(app))
        }),
    )
}

type PreviewResult = (PathBuf, Result<egui::ColorImage, String>);
#[derive(Default)]
struct Viewer {
    queue: Option<mpsc::SyncSender<PathBuf>>,
    results: Option<mpsc::Receiver<PreviewResult>>,
    target: Option<PathBuf>,
    deferred: Option<PathBuf>,
    tex: Option<egui::TextureHandle>,
    problem: Option<String>,
}
impl Viewer {
    fn new(ctx: egui::Context) -> Self {
        let (send, recv) = mpsc::sync_channel::<PathBuf>(1);
        let (tx, rx) = mpsc::channel();
        // Exactly one worker: fast keyboard browsing never spawns unbounded
        // decoders. Images are local PNGs and are subject to pixel/byte caps.
        std::thread::spawn(move || {
            while let Ok(mut p) = recv.recv() {
                while let Ok(next) = recv.try_recv() {
                    p = next;
                }
                let result = thumbnail(&p);
                if tx.send((p, result)).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
        Self {
            queue: Some(send),
            results: Some(rx),
            ..Default::default()
        }
    }
    fn show(&mut self, path: Option<&Path>, ctx: &egui::Context) {
        if self.target.as_deref() != path {
            self.target = path.map(Path::to_owned);
            self.tex = None;
            self.problem = None;
            self.deferred = self.target.clone();
        }
        if let (Some(q), Some(p)) = (&self.queue, self.deferred.take()) {
            match q.try_send(p) {
                Ok(()) => {}
                Err(mpsc::TrySendError::Full(p)) => {
                    self.deferred = Some(p);
                    ctx.request_repaint_after(Duration::from_millis(25));
                }
                Err(mpsc::TrySendError::Disconnected(_)) => {
                    self.problem = Some("The preview service stopped.".into())
                }
            }
        }
        if let Some(rx) = &self.results {
            while let Ok((p, result)) = rx.try_recv() {
                if self.target.as_ref() != Some(&p) {
                    continue;
                }
                match result {
                    Ok(img) => {
                        self.tex = Some(ctx.load_texture(
                            "selected-capture",
                            img,
                            egui::TextureOptions::LINEAR,
                        ));
                        self.problem = None;
                    }
                    Err(err) => {
                        self.problem = Some(err);
                        self.tex = None;
                    }
                }
            }
        }
    }
}
fn thumbnail(path: &Path) -> Result<egui::ColorImage, String> {
    use image::ImageReader;
    let fail = |e: io::Error| {
        if e.kind() == io::ErrorKind::NotFound {
            "This file is no longer here.".to_owned()
        } else {
            "The image could not be opened.".to_owned()
        }
    };
    let file = fs::File::open(path).map_err(fail)?;
    if file.metadata().map_err(fail)?.len() > 96 * 1024 * 1024 {
        return Err("This image is too large for an in-app preview.".into());
    }
    let mut r = ImageReader::new(io::BufReader::new(file))
        .with_guessed_format()
        .map_err(fail)?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    limits.max_alloc = Some(256 * 1024 * 1024);
    r.limits(limits);
    let image = r
        .decode()
        .map_err(|_| "This image could not be safely previewed.".to_owned())?;
    let rgba = image.thumbnail(1720, 1200).into_rgba8();
    Ok(egui::ColorImage::from_rgba_unmultiplied(
        [rgba.width() as _, rgba.height() as _],
        rgba.as_raw(),
    ))
}

pub struct VaultUi {
    ctrl: Controller,
    records: Vec<Capture>,
    visible: Vec<usize>,
    apps: Vec<String>,
    current: Option<PathBuf>,
    filter: String,
    app: Option<String>,
    viewer: Viewer,
    message: Option<(String, Instant)>,
    rename: Option<(PathBuf, String, String)>,
    focus_rename: bool,
    consent: bool,
    folder_choice: bool,
    smoke: bool,
    smoke_frames: u32,
    smoke_requested: bool,
    smoke_start: Instant,
    smoke_png: Option<PathBuf>,
    move_to_row: bool,
    expanded: bool,
    settings: bool,
    startup_state: Option<bool>,
    hide_on_start: bool,
    hidden: bool,
    quitting: bool,
    monitoring_approved: bool,
}
impl VaultUi {
    fn new(ctrl: Controller, smoke: bool, ctx: egui::Context) -> Self {
        let smoke_png = if smoke {
            std::env::var_os("NEXUS_SMOKE_PNG")
                .map(PathBuf::from)
                .filter(|p| {
                    p.is_absolute()
                        && p.parent()
                            .and_then(|q| fs::canonicalize(q).ok())
                            .zip(fs::canonicalize(std::env::temp_dir()).ok())
                            .is_some_and(|(dir, tmp)| dir.starts_with(tmp))
                        && p.extension()
                            .and_then(|s| s.to_str())
                            .is_some_and(|e| e.eq_ignore_ascii_case("png"))
                        && !p.exists()
                })
        } else {
            None
        };
        let hide_on_start = !smoke && ctrl.has_tray() && ctrl.launch_in_background();
        let monitoring_approved = ctrl.active();
        let mut app = Self {
            ctrl,
            records: vec![],
            visible: vec![],
            apps: vec![],
            current: None,
            filter: String::new(),
            app: None,
            viewer: Viewer::new(ctx),
            message: None,
            rename: None,
            focus_rename: false,
            consent: false,
            folder_choice: false,
            smoke,
            smoke_frames: 0,
            smoke_requested: false,
            smoke_start: Instant::now(),
            smoke_png,
            move_to_row: false,
            expanded: false,
            settings: false,
            startup_state: None,
            hide_on_start,
            hidden: false,
            quitting: false,
            monitoring_approved,
        };
        app.reload(true);
        app
    }
    fn note(&mut self, s: impl Into<String>) {
        self.message = Some((s.into(), Instant::now()));
    }
    fn selected(&self) -> Option<&Capture> {
        let path = self.current.as_ref()?;
        self.records.iter().find(|r| &r.path == path)
    }
    fn reload(&mut self, follow: bool) {
        let was_first = self.current.is_none()
            || self
                .records
                .first()
                .is_some_and(|r| Some(&r.path) == self.current.as_ref());
        match self.ctrl.records() {
            Ok(rows) => {
                self.records = rows;
                self.apps = self
                    .records
                    .iter()
                    .map(|r| r.app.clone())
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect();
                if self.app.as_ref().is_some_and(|a| !self.apps.contains(a)) {
                    self.app = None;
                }
                if follow && was_first {
                    self.current = None;
                }
                self.refilter();
            }
            Err(e) => self.note(format!("Could not load the library: {e}")),
        }
    }
    fn refilter(&mut self) {
        let words: Vec<_> = self
            .filter
            .split_whitespace()
            .map(str::to_lowercase)
            .collect();
        self.visible = self
            .records
            .iter()
            .enumerate()
            .filter_map(|(i, r)| {
                if self.app.as_ref().is_some_and(|a| a != &r.app) {
                    return None;
                }
                let s = format!("{} {}", file_name(&r.path), r.app).to_lowercase();
                words.iter().all(|w| s.contains(w)).then_some(i)
            })
            .collect();
        if !self
            .visible
            .iter()
            .any(|i| Some(&self.records[*i].path) == self.current.as_ref())
        {
            self.current = self.visible.first().map(|i| self.records[*i].path.clone());
        }
    }
    fn toggle(&mut self) {
        if self.smoke {
            return;
        }
        match self.ctrl.toggle() {
            Ok(true) => {
                self.monitoring_approved = true;
                self.note("Monitoring started. New image captures will be saved locally.");
            }
            Ok(false) => self.note("Monitoring paused. Your existing images are unchanged."),
            Err(e) => self.note(format!("Could not change monitoring: {e}")),
        }
    }
    fn open_current(&mut self, folder: bool) {
        let result = if let Some(r) = self.selected() {
            if folder {
                self.ctrl.open_folder(Some(r))
            } else {
                self.ctrl.open_file(r)
            }
        } else {
            return;
        };
        if let Err(e) = result {
            self.note(format!("Could not open: {e}"))
        }
    }
    fn rename_current(&mut self) {
        self.focus_rename = true;
        if let Some(row) = self.selected() {
            self.rename = Some((
                row.path.clone(),
                row.path
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                String::new(),
            ))
        }
    }
    fn next(&mut self, delta: isize) {
        let Some(at) = self
            .visible
            .iter()
            .position(|i| Some(&self.records[*i].path) == self.current.as_ref())
        else {
            return;
        };
        let next = at
            .saturating_add_signed(delta)
            .min(self.visible.len().saturating_sub(1));
        self.current = Some(self.records[self.visible[next]].path.clone());
        self.move_to_row = true;
    }
    fn header(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("brand-bar")
            .exact_height(if self.expanded { 63. } else { 53. })
            .frame(frame(DARK, egui::Margin::symmetric(20, 0)))
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(32., 33.), Sense::hover());
                    mark(ui.painter(), r.min, 32., LIME);
                    ui.add_space(2.);
                    ui.label(txt(APP_NAME, 26., LIGHT).strong());
                    if self.expanded && ui.available_width() > 680. {
                        ui.add_space(13.);
                        ui.label(mono("/   CAPTURE WORKSPACE", 11., SOFT));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let on = self.ctrl.active();
                        let b = action(
                            ui,
                            if on {
                                "Pause monitoring"
                            } else {
                                "Start monitoring"
                            },
                            if on { STAGE } else { LIME },
                            if on { LIGHT } else { DARK },
                            if on { MUTED } else { LIME },
                        );
                        if b.clicked() {
                            if on {
                                self.toggle()
                            } else {
                                self.folder_choice = self.ctrl.watch_folder();
                                self.consent = true
                            }
                        }
                        if self.expanded
                            && ui
                                .add(egui::Button::new(txt("Compact", 12., LIGHT)).frame(false))
                                .on_hover_text("Return to compact utility")
                                .clicked()
                        {
                            self.set_expanded(ctx, false);
                        }
                        if self.expanded && ui.available_width() > 160. {
                            ui.add_space(4.);
                            ui.label(txt(
                                if on {
                                    "Monitoring on"
                                } else {
                                    "Monitoring off"
                                },
                                12.,
                                SOFT,
                            ));
                        }
                    });
                });
            });
    }
    fn footer(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("status-bar")
            .exact_height(30.)
            .frame(frame(DARK, egui::Margin::symmetric(12, 0)))
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    let on = self.ctrl.active();
                    let (r, _) = ui.allocate_exact_size(vec2(8., 10.), Sense::hover());
                    ui.painter()
                        .circle_filled(r.center(), 3., if on { LIME } else { SOFT });
                    let note = self
                        .message
                        .as_ref()
                        .filter(|(_, t)| t.elapsed() < Duration::from_secs(9))
                        .map(|(s, _)| s.as_str())
                        .unwrap_or(if on {
                            "Watching · Local only"
                        } else {
                            "Paused · Local only"
                        })
                        .to_owned();
                    let reserve = if self.ctrl.has_tray() { 145. } else { 86. };
                    ui.allocate_ui_with_layout(
                        vec2((ui.available_width() - reserve).max(58.), 20.),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.add(egui::Label::new(txt(&note, 11., LIGHT)).truncate())
                                .on_hover_text(note);
                        },
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(egui::Button::new(txt("Settings", 11., LIGHT)).frame(false))
                            .on_hover_text("Startup, monitoring, and app options")
                            .clicked()
                        {
                            self.startup_state = if self.ctrl.has_tray() {
                                match self.ctrl.startup_enabled() {
                                    Ok(v) => Some(v),
                                    Err(e) => {
                                        self.note(format!("Could not read startup setting: {e}"));
                                        None
                                    }
                                }
                            } else {
                                None
                            };
                            self.settings = true;
                        }
                        if self.ctrl.has_tray()
                            && ui
                                .add(egui::Button::new(txt("Hide", 11., LIME)).frame(false))
                                .on_hover_text(
                                    "Hide in system tray; monitoring stays in its current state",
                                )
                                .clicked()
                        {
                            self.hide(ctx);
                        }
                    });
                });
            });
    }

    /// Small default surface: monitoring controls, the selected capture, and a
    /// short scrollable history. Search and full-size viewing remain a click away.
    fn compact(&mut self, ctx: &egui::Context) {
        let path = self.current.clone();
        self.viewer.show(path.as_deref(), ctx);
        egui::CentralPanel::default()
            .frame(frame(PAPER, egui::Margin::symmetric(16, 12)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(mono(
                        if self.current == self.records.first().map(|r| r.path.clone()) {
                            "LATEST CAPTURE"
                        } else {
                            "SELECTED CAPTURE"
                        },
                        10.,
                        MUTED,
                    ));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(mono(format!("{} SAVED", self.records.len()), 10., MUTED));
                    });
                });
                let name = path
                    .as_deref()
                    .map(file_name)
                    .unwrap_or_else(|| "Ready when you are".into());
                ui.add(egui::Label::new(txt(&name, 20., INK).strong()).truncate())
                    .on_hover_text(&name);
                let desc = self
                    .selected()
                    .map(|r| {
                        format!(
                            "Folder: {}  /  {} × {}  /  {}",
                            folder_name(&r.path),
                            r.width,
                            r.height,
                            date(r.created_at, "%H:%M")
                        )
                    })
                    .unwrap_or_else(|| "Take a snip with Win + Shift + S.".into());
                ui.add(egui::Label::new(txt(&desc, 12., MUTED)).truncate()).on_hover_text(&desc);
                let h = (ui.available_height() * 0.41).clamp(95., 158.);
                let (r, res) =
                    ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
                paint_compact_stage(ui, r, &self.viewer, self.current.is_some());
                if res.double_clicked() && self.current.is_some() {
                    self.open_current(false)
                }
                ui.horizontal(|ui| {
                    ui.spacing_mut().button_padding.x = 8.;
                    ui.add_enabled_ui(self.current.is_some(), |ui| {
                        if action(ui, "Open", DARK, LIGHT, DARK)
                            .on_hover_text("Open selected image")
                            .clicked()
                        {
                            self.open_current(false)
                        }
                        if action(ui, "Rename", PAPER, INK, LINE)
                            .on_hover_text("Rename capture (F2)")
                            .clicked()
                        {
                            self.rename_current()
                        }
                        if action(ui, "Folder", PAPER, INK, LINE)
                            .on_hover_text("Open selected capture's folder")
                            .clicked()
                        {
                            self.open_current(true)
                        }
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(txt("Library", 12., FOCUS).strong()).frame(false),
                            )
                            .on_hover_text("Expand into searchable library")
                            .clicked()
                        {
                            self.set_expanded(ctx, true)
                        }
                    });
                });
                rule(ui);
                ui.horizontal(|ui| {
                    ui.label(mono("AUTO-FILED BY APP", 10., MUTED));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(txt("Open library folder", 11., FOCUS))
                                    .frame(false),
                            )
                            .clicked()
                        {
                            if let Err(e) = self.ctrl.open_folder(None) {
                                self.note(format!("Could not open library: {e}"))
                            }
                        }
                    });
                });
                if self.records.is_empty() {
                    ui.add_space(5.);
                    ui.label(txt("Nothing saved yet.", 14., INK).strong());
                    ui.label(txt(
                        "Start monitoring to automatically save new screenshots in their app folders.",
                        12.,
                        MUTED,
                    ));
                } else {
                    let row = 35.;
                    let h = ui.available_height().max(35.);
                    egui::ScrollArea::vertical()
                        .id_salt("compact-history")
                        .max_height(h)
                        .auto_shrink([false, false])
                        .show_rows(ui, row, self.records.len(), |ui, range| {
                            let mut chosen = None;
                            for i in range {
                                let c = &self.records[i];
                                let on = Some(&c.path) == self.current.as_ref();
                                let (r, resp) = ui.allocate_exact_size(
                                    vec2(ui.available_width(), row),
                                    Sense::click(),
                                );
                                let p = ui.painter();
                                p.rect_filled(
                                    r,
                                    3.,
                                    if on {
                                        C::from_rgb(226, 236, 220)
                                    } else if resp.hovered() {
                                        WHITE
                                    } else {
                                        PAPER
                                    },
                                );
                                if on {
                                    p.rect_filled(
                                        Rect::from_min_size(r.min, vec2(3., r.height())),
                                        1.,
                                        C::from_rgb(53, 101, 66),
                                    );
                                }
                                let name = file_name(&c.path);
                                let stamp = date(c.created_at, "%H:%M");
                                let clipped = ui.painter().with_clip_rect(Rect::from_min_max(
                                    r.min + vec2(7., 0.),
                                    r.max - vec2(45., 0.),
                                ));
                                clipped.text(
                                    r.min + vec2(11., 3.),
                                    Align2::LEFT_TOP,
                                    &name,
                                    F::proportional(13.),
                                    INK,
                                );
                                clipped.text(
                                    r.min + vec2(11., 18.),
                                    Align2::LEFT_TOP,
                                    format!("Folder: {}", folder_name(&c.path)),
                                    F::proportional(10.),
                                    MUTED,
                                );
                                p.text(
                                    r.right_center() - vec2(8., 0.),
                                    Align2::RIGHT_CENTER,
                                    stamp,
                                    F::monospace(10.),
                                    MUTED,
                                );
                                resp.widget_info(|| {
                                    egui::WidgetInfo::selected(
                                        egui::WidgetType::SelectableLabel,
                                        true,
                                        on,
                                        &name,
                                    )
                                });
                                if resp.clicked() || resp.double_clicked() {
                                    chosen = Some((c.path.clone(), resp.double_clicked()));
                                }
                                resp.on_hover_text(name);
                            }
                            if let Some((path, open)) = chosen {
                                self.current = Some(path);
                                if open {
                                    self.open_current(false);
                                }
                            }
                        });
                }
            });
    }
    fn set_expanded(&mut self, ctx: &egui::Context, expanded: bool) {
        if self.expanded == expanded {
            return;
        }
        self.expanded = expanded;
        if expanded {
            ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(vec2(730., 490.)));
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(vec2(1120., 700.)));
        } else {
            self.filter.clear();
            self.app = None;
            self.refilter();
            ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(vec2(360., 465.)));
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(vec2(408., 540.)));
        }
    }

    fn library(&mut self, ctx: &egui::Context) {
        let ww = ctx.screen_rect().width();
        egui::SidePanel::left("library").resizable(false).exact_width((ww*0.30).clamp(230.,360.)).frame(frame(WHITE,egui::Margin::symmetric(15,15))).show(ctx,|ui|{
            ui.label(mono("01  /  WORKSPACE",10.,MUTED));ui.add_space(1.);
            ui.horizontal(|ui|{ui.label(txt("Library",27.,INK).strong());ui.with_layout(Layout::right_to_left(Align::Center),|ui|{ui.label(mono(format!("{:02} FILES",self.records.len()),11.,MUTED));});});
            ui.add_space(8.);
            let res=ui.add(egui::TextEdit::singleline(&mut self.filter).id(egui::Id::new("vault-search")).hint_text(txt("Search filename or app",13.,MUTED)).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(10,8)));
            if res.changed(){self.refilter()}
            ui.horizontal(|ui|{
                ui.spacing_mut().interact_size.y=27.; let before=self.app.clone();
                egui::ComboBox::from_id_salt("app-filter").width(ui.available_width().min(210.)).selected_text(self.app.as_deref().unwrap_or("All applications")).show_ui(ui,|ui|{
                    ui.selectable_value(&mut self.app,None,"All applications");for app in &self.apps{ui.selectable_value(&mut self.app,Some(app.clone()),app);}
                });
                if before!=self.app{self.refilter();}
                if (!self.filter.is_empty()||self.app.is_some())&&ui.small_button("Clear").clicked(){self.filter.clear();self.app=None;self.refilter();}
            });
            ui.add_space(6.);rule(ui);ui.add_space(4.);
            ui.label(mono("RECENT CAPTURES",10.,MUTED));
            let h=(ui.available_height()-50.).max(65.);
            ui.allocate_ui_with_layout(vec2(ui.available_width(),h),Layout::top_down(Align::Min),|ui|{
                if self.visible.is_empty(){ui.add_space(12.);ui.label(txt(if self.records.is_empty(){"No captures yet"}else{"No matches"},16.,INK).strong());
                    ui.label(txt(if self.records.is_empty(){"Start monitoring, then use Win + Shift + S to take your first snip."}else{"Try a different app or clear the search."},13.,MUTED));}
                else{
                    let row=55.;let gap=ui.spacing().item_spacing.y;
                    let seek=if self.move_to_row{self.visible.iter().position(|i|Some(&self.records[*i].path)==self.current.as_ref())}else{None};
                    let mut scroll=egui::ScrollArea::vertical().id_salt("capture-scroll").max_height(h).auto_shrink([false,true]);
                    if let Some(i)=seek{scroll=scroll.vertical_scroll_offset(((i as f32*(row+gap))-h*0.5).max(0.));}
                    self.move_to_row=false;
                    let mut opened=false;
                    scroll.show_rows(ui,row,self.visible.len(),|ui,range|{for k in range{
                        let record=&self.records[self.visible[k]];let selected=Some(&record.path)==self.current.as_ref();
                        let (r,resp)=ui.allocate_exact_size(vec2(ui.available_width(),row),Sense::click());
                        let p=ui.painter();
                        p.rect_filled(r,3.,if selected{C::from_rgb(226,236,220)}else if resp.hovered(){PAPER}else{WHITE});
                        if selected{p.rect_filled(Rect::from_min_size(r.min,vec2(3.,r.height())),1.,C::from_rgb(53,101,66));}
                        let name=file_name(&record.path);
                        let sub=format!("Folder: {}   ·   {}",folder_name(&record.path),date(record.created_at,"%d %b, %H:%M"));
                        let left=r.left()+11.;let cp=ui.painter().with_clip_rect(r.shrink2(vec2(7.,1.)));
                        cp.text(pos2(left,r.top()+9.),Align2::LEFT_TOP,&name,F::proportional(15.),INK);
                        cp.text(pos2(left,r.top()+31.),Align2::LEFT_TOP,&sub,F::proportional(12.),MUTED);
                        resp.widget_info(||egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel,true,selected,&name));
                        if resp.clicked()||resp.double_clicked(){self.current=Some(record.path.clone());}
                        if resp.double_clicked(){opened=true;}
                        resp.on_hover_text(name);
                    }});
                    if opened{self.open_current(false);}
                }
            });
            ui.with_layout(Layout::bottom_up(Align::Min),|ui|{
                if action(ui,"Open library folder",WHITE,INK,LINE).clicked(){if let Err(e)=self.ctrl.open_folder(None){self.note(format!("Could not open library: {e}"))}}
            });
        });
    }
    fn inspector(&mut self, ctx: &egui::Context) {
        let path = self.current.clone();
        self.viewer.show(path.as_deref(), ctx);
        egui::CentralPanel::default()
            .frame(frame(PAPER, egui::Margin::symmetric(20, 17)))
            .show(ctx, |ui| {
                ui.label(mono("02  /  IMAGE INSPECTOR", 10., MUTED));
                let name = path
                    .as_deref()
                    .map(file_name)
                    .unwrap_or_else(|| "Preview".into());
                ui.add(egui::Label::new(txt(&name, 24., INK).strong()).truncate())
                    .on_hover_text(&name);
                let desc = self
                    .selected()
                    .map(|r| {
                        format!(
                            "Folder: {}   /   {}   /   {} × {} px",
                            folder_name(&r.path),
                            date(r.created_at, "%d %b %Y, %H:%M"),
                            r.width,
                            r.height
                        )
                    })
                    .unwrap_or_else(|| "Select a capture to inspect its image and details.".into());
                ui.add(egui::Label::new(txt(&desc, 13., MUTED)).truncate())
                    .on_hover_text(&desc);
                ui.add_space(4.);
                let size = vec2(ui.available_width(), (ui.available_height() - 51.).max(95.));
                let (r, response) = ui.allocate_exact_size(size, Sense::click());
                paint_stage(
                    ui,
                    r,
                    &self.viewer,
                    self.current.is_some(),
                    self.records.is_empty(),
                );
                if response.double_clicked() && self.current.is_some() {
                    self.open_current(false)
                }
                ui.add_space(4.);
                let has = self.current.is_some();
                ui.add_enabled_ui(has, |ui| {
                    ui.horizontal(|ui| {
                        if action(ui, "Open image", DARK, LIGHT, DARK)
                            .on_hover_text("Open in your default image viewer")
                            .clicked()
                        {
                            self.open_current(false)
                        }
                        if action(ui, "Rename", PAPER, INK, LINE)
                            .on_hover_text("Rename this capture (F2)")
                            .clicked()
                        {
                            self.rename_current()
                        }
                        if action(ui, "Open folder", PAPER, INK, LINE).clicked() {
                            self.open_current(true)
                        }
                    });
                });
            });
    }
    fn hide(&mut self, ctx: &egui::Context) {
        if self.ctrl.has_tray() {
            self.settings = false;
            self.rename = None;
            self.consent = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            self.hidden = true;
        }
    }
    fn show(&mut self, ctx: &egui::Context) {
        // Native tray restore is explicit intent. Cancel any close event
        // carried forward from the hidden frame before re-showing the HWND.
        self.hide_on_start = false;
        self.hidden = false;
        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }
    fn quit(&mut self, ctx: &egui::Context) {
        self.quitting = true;
        self.hidden = false;
        self.hide_on_start = false;
        if self.ctrl.active() {
            let _ = self.ctrl.toggle();
        }
        // eframe consumes the Close viewport event on the following frame.
        // A tray-only/hidden window otherwise has no input to drive that frame.
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        ctx.request_repaint();
    }
    fn handle_lifecycle(&mut self, ctx: &egui::Context) {
        let mut restored = false;
        while let Some(cmd) = self.ctrl.tray_action() {
            match cmd {
                crate::tray::TrayAction::Show => {
                    self.show(ctx);
                    restored = true;
                }
                crate::tray::TrayAction::Toggle => {
                    self.show(ctx);
                    restored = true;
                    // Tray resumes only via the ordinary consent flow when
                    // the controller signals that prior consent is absent.
                    if !self.ctrl.active() {
                        self.folder_choice = self.ctrl.watch_folder();
                        self.consent = true;
                    }
                }
                crate::tray::TrayAction::Quit => {
                    self.quit(ctx);
                    return;
                }
            }
        }
        // A queued tray Show/Toggle takes precedence over a stale OS close.
        if restored {
            return;
        }
        if self.hide_on_start {
            self.hide_on_start = false;
            self.hide(ctx);
        }
        if !self.quitting && self.ctrl.has_tray() && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.hide(ctx);
        }
    }
    fn settings_dialog(&mut self, ctx: &egui::Context) {
        if !self.settings {
            return;
        }
        let mut close = false;
        let mut hide = false;
        let mut quit = false;
        egui::Modal::new(egui::Id::new("utility-settings")).show(ctx,|ui|{
            ui.set_max_width((ctx.screen_rect().width()-46.).min(400.));
            ui.label(mono("NEXUS / OPTIONS",10.,MUTED));ui.heading("Settings");
            let mut startup=self.startup_state.unwrap_or(false);
            if ui.add_enabled(self.startup_state.is_some(),egui::Checkbox::new(&mut startup,"Launch at Windows sign-in")).changed(){
                match self.ctrl.set_startup_enabled(startup){Ok(())=>self.startup_state=Some(startup),Err(e)=>self.note(format!("Startup setting failed: {e}"))}
            }
            let mut auto=self.ctrl.monitor_at_startup();
            // Enabling this requires fresh, explicit capture consent. Turning
            // it off is always allowed if the setting was previously on.
            if ui.add_enabled((startup&&(self.monitoring_approved||self.ctrl.active()))||auto,egui::Checkbox::new(&mut auto,"Resume capture at sign-in")).changed(){
                if let Err(e)=self.ctrl.set_monitor_at_startup(auto){self.note(format!("Auto-monitoring setting failed: {e}"));}
            }
            ui.label(txt("Starting the app and monitoring your images are separate choices. Launch-at-login will open in the tray.",12.,MUTED));
            if !self.monitoring_approved&&!self.ctrl.active()&&!auto{ui.label(txt("Start monitoring first to authorize automatic capture.",11.,MUTED));}
            rule(ui);
            if self.ctrl.has_tray(){ui.label(txt("Closing the window hides Nexus. The tray icon can restore it, change monitoring, or quit.",12.,MUTED));}
            else{ui.label(txt("System tray access is unavailable. Closing exits Nexus.",12.,MUTED));}
            ui.horizontal(|ui|{
                if ui.small_button("Software licenses").clicked(){if let Err(e)=self.ctrl.open_licenses(){self.note(format!("Could not open licenses: {e}"));}}
            });
            let note=self.message.as_ref().filter(|(_,t)|t.elapsed()<Duration::from_secs(9)).map(|(s,_)|s.clone());
            if let Some(n)=note{ui.label(txt(n,11.,MUTED));}
            ui.horizontal_wrapped(|ui|{
                close=action(ui,"Done",DARK,LIGHT,DARK).clicked();
                if self.ctrl.has_tray(){hide=action(ui,"Hide to tray",PAPER,INK,LINE).clicked();}
                quit=action(ui,"Quit Nexus",PAPER,INK,LINE).clicked();
            });
        });
        if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.settings = false;
        }
        if hide {
            self.hide(ctx);
        }
        if quit {
            self.quit(ctx);
        }
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        if self.consent {
            let mut ok = false;
            let mut cancel = false;
            egui::Modal::new(egui::Id::new("privacy-dialog")).show(ctx,|ui|{
                ui.set_max_width((ctx.screen_rect().width()-52.).min(420.));ui.label(mono("MONITORING PERMISSION",11.,MUTED));ui.heading("What gets saved?");
                ui.label("Nexus saves new images from your clipboard while monitoring is on. This includes Win + Shift + S snips and other copied images, which may be sensitive.");
                ui.checkbox(&mut self.folder_choice,"Also copy new PNG files from Pictures\\Screenshots"); ui.label(txt("Optional. Existing files are skipped. Your original screenshots are never moved or deleted.",12.,MUTED)); ui.add_space(5.); ui.label(mono("SAVED LOCALLY IN",10.,MUTED));
                ui.label(txt(self.ctrl.root_dir().display().to_string(),12.,MUTED));
                ui.add_space(6.);ui.horizontal(|ui|{ok=action(ui,"Start monitoring",DARK,LIGHT,DARK).clicked();cancel=action(ui,"Cancel",WHITE,INK,LINE).clicked();});
            });
            if ok {
                self.consent = false;
                if let Err(e) = self.ctrl.set_watch_folder(self.folder_choice) {
                    self.note(format!("Could not set capture sources: {e}"));
                    return;
                }
                self.toggle();
            }
            if cancel || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.consent = false;
            }
        }
        if let Some((path, mut name, mut error)) = self.rename.take() {
            let mut submit = false;
            let mut cancel = false;
            egui::Modal::new(egui::Id::new("rename-dialog")).show(ctx, |ui| {
                ui.set_min_width(320.);
                ui.heading("Rename capture");
                ui.label("Filename (leave off the .png extension)");
                let entry = ui.text_edit_singleline(&mut name);
                if std::mem::take(&mut self.focus_rename) {
                    entry.request_focus();
                }
                if !error.is_empty() {
                    ui.colored_label(C::from_rgb(145, 47, 33), &error);
                }
                ui.horizontal(|ui| {
                    submit = action(ui, "Save name", DARK, LIGHT, DARK).clicked();
                    cancel = action(ui, "Cancel", WHITE, INK, LINE).clicked();
                });
            });
            submit |= ctx.input(|i| i.key_pressed(egui::Key::Enter));
            cancel |= ctx.input(|i| i.key_pressed(egui::Key::Escape));
            if submit && !cancel {
                if let Some(r) = self.records.iter().find(|r| r.path == path) {
                    match self.ctrl.rename(r, name.trim()) {
                        Ok(new) => {
                            self.current = Some(new.path);
                            self.reload(false);
                            self.note("Capture renamed.");
                            return;
                        }
                        Err(e) => error = e.to_string(),
                    }
                } else {
                    self.note("This capture is no longer in the library.");
                    return;
                }
            }
            if !cancel {
                self.rename = Some((path, name, error));
            }
        }
    }
    fn smoke_frame(&mut self, ctx: &egui::Context) {
        if !self.smoke {
            return;
        }
        self.smoke_frames += 1;
        if let Some(path) = &self.smoke_png {
            let image = ctx.input(|i| {
                i.events.iter().find_map(|e| {
                    if let egui::Event::Screenshot { image, .. } = e {
                        Some(image.clone())
                    } else {
                        None
                    }
                })
            });
            if let Some(img) = image {
                if let Err(e) = save_smoke(path, &img) {
                    eprintln!("Could not save fixture preview: {e}");
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                return;
            }
            if !self.smoke_requested
                && self.smoke_frames >= 4
                && (self.current.is_none()
                    || self.viewer.tex.is_some()
                    || self.viewer.problem.is_some()
                    || self.smoke_start.elapsed() > Duration::from_secs(5))
            {
                self.smoke_requested = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
            }
            if self.smoke_start.elapsed() > Duration::from_secs(12) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        } else if self.smoke_frames >= 4 {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        ctx.request_repaint_after(Duration::from_millis(32));
    }
}
fn save_smoke(path: &Path, img: &egui::ColorImage) -> io::Result<()> {
    use image::ImageEncoder;
    let f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    let bytes: Vec<_> = img.pixels.iter().flat_map(|p| p.to_array()).collect();
    image::codecs::png::PngEncoder::new(io::BufWriter::new(f))
        .write_image(
            &bytes,
            img.size[0] as u32,
            img.size[1] as u32,
            image::ExtendedColorType::Rgba8,
        )
        .map_err(io::Error::other)
}
fn paint_compact_stage(ui: &egui::Ui, r: Rect, view: &Viewer, selected: bool) {
    let p = ui.painter().with_clip_rect(r);
    p.rect_filled(r, 4., STAGE);
    if let Some(t) = &view.tex {
        let safe = r.shrink(6.);
        let orig = t.size_vec2();
        let scale = (safe.width() / orig.x).min(safe.height() / orig.y).min(1.);
        let d = Rect::from_center_size(safe.center(), orig * scale);
        p.rect_filled(d, 0., C::from_rgb(201, 203, 197));
        p.image(
            t.id(),
            d,
            Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
            C::WHITE,
        );
        return;
    }
    let text = if view.problem.is_some() {
        "Preview unavailable"
    } else if selected {
        "Loading image…"
    } else {
        "Your next capture appears here"
    };
    let c = r.center();
    let box_rect = Rect::from_center_size(c - vec2(0., 16.), vec2(38., 28.));
    p.rect_stroke(
        box_rect,
        3.,
        Stroke::new(1.2_f32, SOFT),
        egui::StrokeKind::Inside,
    );
    p.add(egui::Shape::line(
        vec![
            box_rect.left_bottom() + vec2(4., -5.),
            box_rect.left_top() + vec2(15., 12.),
            box_rect.right_bottom() - vec2(7., 6.),
        ],
        Stroke::new(1.4_f32, LIME),
    ));
    p.text(
        c + vec2(0., 15.),
        Align2::CENTER_CENTER,
        text,
        F::proportional(12.),
        SOFT,
    );
}

fn paint_stage(ui: &egui::Ui, r: Rect, view: &Viewer, selected: bool, empty_library: bool) {
    let p = ui.painter().with_clip_rect(r);
    p.rect_filled(r, 3., STAGE);
    let label = if selected {
        "CAPTURE   /   PREVIEW"
    } else {
        "CAPTURE   /   STANDBY"
    };
    p.text(
        r.min + vec2(14., 12.),
        Align2::LEFT_TOP,
        label,
        F::monospace(10.),
        SOFT,
    );
    let safe = r.shrink2(vec2(19., 36.));
    if safe.width() < 10. || safe.height() < 10. {
        return;
    }
    if let Some(t) = &view.tex {
        let orig = t.size_vec2();
        let scale = (safe.width() / orig.x).min(safe.height() / orig.y).min(1.);
        let dest = Rect::from_center_size(safe.center(), orig * scale);
        p.rect_filled(
            dest.translate(vec2(0., 3.)).expand(2.),
            2.,
            C::from_rgb(12, 19, 23),
        );
        // A checker under transparent content is bounded to the preview rect.
        p.rect_filled(dest, 0., C::from_rgb(201, 203, 197));
        p.image(
            t.id(),
            dest,
            Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
            C::WHITE,
        );
        p.text(
            pos2(r.right() - 13., r.bottom() - 11.),
            Align2::RIGHT_BOTTOM,
            "FIT TO VIEW",
            F::monospace(9.),
            SOFT,
        );
        return;
    }
    let center = safe.center();
    // A subtle contact-sheet grid, still behind legible text.
    let mut x = r.left() + 17.;
    while x < r.right() - 10. {
        let mut y = r.top() + 41.;
        while y < r.bottom() - 13. {
            p.circle_filled(pos2(x, y), 0.9, C::from_rgb(48, 61, 65));
            y += 24.;
        }
        x += 24.;
    }
    let art = safe.height() > 170.;
    if art {
        let o = center + vec2(0., -24.);
        let a = Rect::from_center_size(o + vec2(-10., -7.), vec2(120., 72.));
        let b = a.translate(vec2(17., 13.));
        p.rect_filled(a, 4., STAGE);
        p.rect_stroke(
            a,
            4.,
            Stroke::new(1.2_f32, C::from_rgb(91, 108, 110)),
            egui::StrokeKind::Inside,
        );
        p.rect_filled(b, 3., C::from_rgb(42, 57, 61));
        p.rect_stroke(b, 3., Stroke::new(1.4_f32, SOFT), egui::StrokeKind::Inside);
        let points = vec![
            b.min + vec2(10., 57.),
            b.min + vec2(38., 30.),
            b.min + vec2(55., 46.),
            b.min + vec2(76., 25.),
            b.min + vec2(110., 57.),
        ];
        p.add(egui::Shape::line(points, Stroke::new(2.0_f32, SOFT)));
        p.circle_stroke(b.min + vec2(87., 16.), 5.5, Stroke::new(2.0_f32, LIME));
    }
    let y = center.y + if art { 48. } else { -8. };
    let (title, sub) = if view.problem.is_some() {
        ("Preview unavailable", view.problem.as_deref().unwrap_or(""))
    } else if selected {
        ("Loading preview", "Preparing a local image.")
    } else if empty_library {
        (
            "Ready for your first capture",
            "Start monitoring, then press Win + Shift + S.",
        )
    } else {
        (
            "No image selected",
            "Select a capture or change the search.",
        )
    };
    p.text(
        pos2(center.x, y),
        Align2::CENTER_CENTER,
        title,
        F::proportional(19.),
        LIGHT,
    );
    if r.height() > 115. {
        p.text(
            pos2(center.x, y + 25.),
            Align2::CENTER_CENTER,
            sub,
            F::proportional(12.),
            SOFT,
        );
    }
}
impl eframe::App for VaultUi {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.quitting {
            self.handle_lifecycle(ctx);
        }
        if self.quitting {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            ctx.request_repaint_after(Duration::from_millis(16));
            return;
        }
        let messages = self.ctrl.poll_updates();
        if !messages.is_empty() {
            self.reload(true);
            if let Some(last) = messages.last() {
                self.note(last.clone());
            }
        }
        if self.hidden {
            ctx.request_repaint_after(Duration::from_millis(800));
            return;
        }
        if self.rename.is_none() && !self.consent && !self.settings {
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F)) {
                self.set_expanded(ctx, true);
                ctx.memory_mut(|m| m.request_focus(egui::Id::new("vault-search")));
            }
            if !ctx.wants_keyboard_input() {
                if ctx.input(|i| i.key_pressed(egui::Key::F2)) {
                    self.rename_current();
                }
                if ctx.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
                    self.next(1);
                }
                if ctx.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
                    self.next(-1);
                }
            }
        }
        self.header(ctx);
        self.footer(ctx);
        if self.expanded && ctx.screen_rect().width() >= 700. {
            self.library(ctx);
            self.inspector(ctx);
        } else {
            self.compact(ctx);
        }
        self.dialogs(ctx);
        self.settings_dialog(ctx);
        self.smoke_frame(ctx);
        ctx.request_repaint_after(Duration::from_millis(if self.ctrl.active() {
            250
        } else {
            750
        }));
    }
}

#[cfg(test)]
mod ui_tests {
    use super::*;
    use crate::core::Vault;
    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let p = std::env::temp_dir().join(format!("nexus-ui-tests-{}", uuid::Uuid::new_v4()));
            fs::create_dir(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn fixture(populated: bool) -> (Fixture, VaultUi, egui::Context) {
        let f = Fixture::new();
        let v = Vault::new(f.0.join("Nexus")).unwrap();
        if populated {
            crate::demo::seed(&v).unwrap();
        }
        let ctl = Controller::new(v, false).unwrap();
        let ctx = egui::Context::default();
        let a = VaultUi::new(ctl, false, ctx.clone());
        (f, a, ctx)
    }
    fn paint(
        a: &mut VaultUi,
        ctx: &egui::Context,
        events: Vec<egui::Event>,
        w: f32,
        h: f32,
    ) -> Vec<egui::epaint::ClippedShape> {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(w, h))),
                events,
                focused: true,
                ..Default::default()
            },
            |ctx| {
                a.header(ctx);
                a.footer(ctx);
                if a.expanded && ctx.screen_rect().width() >= 700. {
                    a.library(ctx);
                    a.inspector(ctx);
                } else {
                    a.compact(ctx);
                }
                a.dialogs(ctx);
                a.settings_dialog(ctx);
            },
        )
        .shapes
    }
    fn label(shapes: &[egui::epaint::ClippedShape], text: &str) -> Pos2 {
        fn find(s: &egui::Shape, t: &str) -> Option<Pos2> {
            match s {
                egui::Shape::Text(ts) if ts.galley.job.text == t => {
                    Some(ts.visual_bounding_rect().center())
                }
                egui::Shape::Vec(xs) => xs.iter().find_map(|s| find(s, t)),
                _ => None,
            }
        }
        shapes
            .iter()
            .find_map(|s| find(&s.shape, text))
            .unwrap_or_else(|| panic!("missing UI label: {text}"))
    }
    fn click(a: &mut VaultUi, ctx: &egui::Context, p: Pos2) {
        for pressed in [true, false] {
            let e = egui::Event::PointerButton {
                pos: p,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            paint(a, ctx, vec![egui::Event::PointerMoved(p), e], 408., 540.);
        }
    }
    #[test]
    fn start_prompts_for_consent_and_cancel_stays_off() {
        let (_fixture, mut a, ctx) = fixture(false);
        let shapes = paint(&mut a, &ctx, vec![], 408., 540.);
        assert!(!a.ctrl.active());
        assert!(!a.ctrl.watch_folder());
        click(&mut a, &ctx, label(&shapes, "Start monitoring"));
        assert!(a.consent);
        let shapes = paint(&mut a, &ctx, vec![], 408., 540.);
        label(&shapes, "What gets saved?");
        click(&mut a, &ctx, label(&shapes, "Cancel"));
        assert!(!a.consent);
        assert!(!a.ctrl.active());
        assert!(!a.ctrl.watch_folder());
    }
    #[test]
    fn narrow_library_finds_files_by_multiple_terms_and_keeps_actions_on_screen() {
        let (_fixture, mut a, ctx) = fixture(true);
        assert_eq!(a.visible.len(), 4);
        a.filter = "sTuDiO orBiT".into();
        a.refilter();
        assert_eq!(a.visible.len(), 1);
        assert_eq!(file_name(&a.selected().unwrap().path), "Orbit study.png");
        a.expanded = true;
        let shapes = paint(&mut a, &ctx, vec![], 730., 490.);
        let safe = Rect::from_min_size(Pos2::ZERO, vec2(730., 490.));
        for s in [
            "Open image",
            "Rename",
            "Open folder",
            "Start monitoring",
            "Open library folder",
        ] {
            assert!(
                safe.contains(label(&shapes, s)),
                "{s} clipped at minimum window size"
            );
        }
        a.filter = "nothing matches".into();
        a.refilter();
        assert!(a.selected().is_none());
        a.filter.clear();
        a.app = Some("Notebook".into());
        a.refilter();
        assert_eq!(a.visible.len(), 1);
        assert_eq!(a.selected().unwrap().app, "Notebook");
    }
    #[test]
    fn compact_default_keeps_core_actions_and_expands_library() {
        let (_fixture, mut a, ctx) = fixture(true);
        assert!(!a.expanded);
        let shapes = paint(&mut a, &ctx, vec![], 360., 465.);
        let safe = Rect::from_min_size(Pos2::ZERO, vec2(360., 465.));
        assert!(safe.contains(label(&shapes, "AUTO-FILED BY APP")));
        assert!(safe.contains(label(&shapes, "Folder: Studio")));
        for s in [
            "Open",
            "Rename",
            "Folder",
            "Start monitoring",
            "Library",
            "Settings",
            "Open library folder",
        ] {
            assert!(
                safe.contains(label(&shapes, s)),
                "{s} clipped in compact viewport"
            );
        }
        let shapes = paint(&mut a, &ctx, vec![], 408., 540.);
        click(&mut a, &ctx, label(&shapes, "Library"));
        assert!(a.expanded);
        let shapes = paint(&mut a, &ctx, vec![], 1120., 700.);
        assert!(
            Rect::from_min_size(Pos2::ZERO, vec2(1120., 700.)).contains(label(&shapes, "Compact"))
        );
    }
    #[test]
    fn demo_settings_do_not_authorize_startup() {
        let (_fixture, mut a, ctx) = fixture(false);
        let shapes = paint(&mut a, &ctx, vec![], 408., 540.);
        click(&mut a, &ctx, label(&shapes, "Settings"));
        assert!(a.settings);
        assert!(a.startup_state.is_none());
        assert!(!a.ctrl.monitor_at_startup());
        let shapes = paint(&mut a, &ctx, vec![], 408., 540.);
        click(&mut a, &ctx, label(&shapes, "Done"));
        assert!(!a.settings);
        assert!(!a.ctrl.active());
    }
    #[test]
    fn explicit_tray_restore_cancels_any_stale_close_before_unhiding() {
        let (_fixture, mut a, ctx) = fixture(false);
        a.hidden = true;
        a.hide_on_start = true;
        let mut input = egui::RawInput::default();
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .events
            .push(egui::ViewportEvent::Close);
        let out = ctx.run(input, |ctx| a.show(ctx));
        assert!(!a.hidden);
        assert!(!a.hide_on_start);
        let commands = &out.viewport_output[&egui::ViewportId::ROOT].commands;
        let cancel = commands
            .iter()
            .position(|c| matches!(c, egui::ViewportCommand::CancelClose))
            .unwrap();
        let show = commands
            .iter()
            .position(|c| matches!(c, egui::ViewportCommand::Visible(true)))
            .unwrap();
        assert!(cancel < show);
        assert!(!commands
            .iter()
            .any(|c| matches!(c, egui::ViewportCommand::Visible(false))));
    }
}
