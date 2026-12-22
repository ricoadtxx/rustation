//! The 3D point cloud viewer widget.

mod camera;
mod cloud;
mod gpu;
mod load;
mod timeline;

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{
    self, Align2, Color32, Key, Mesh, PointerButton, Rect, RichText, Role, Sense, Shape, Stroke,
    StrokeKind, Ui, WidgetInfo, pos2, vec2,
};
use eframe::egui_wgpu::{self, wgpu};

use crate::style;
use crate::text::{Lang, Text};
use cloud::{CLASS_COLORS, HEIGHT_RAMP, INTENSITY_GREY, Info};
pub use cloud::{ColorMode, SegmentKind};

pub const DEFAULT_MAX_POINTS: usize = 5_000_000;
pub const MAX_POINTS_LIMIT: usize = 20_000_000;

/// Keyboard step in logical pixels of equivalent drag, and in scroll units.
const KEY_DRAG: f64 = 20.0;
const KEY_SCROLL: f64 = 100.0;
/// Gap between the view edge and the overlays.
const INSET: f32 = style::PANEL_GAP;
/// Below this size there is no room for the overlays.
const OVERLAY_MIN: egui::Vec2 = vec2(200.0, 150.0);
/// Flight lines listed in the legend before "...".
const LEGEND_LINES: usize = 12;

struct Scene {
    info: Info,
    chunks: Arc<gpu::Chunks>,
}

/// The window must use the wgpu renderer with `NativeOptions::depth_buffer = 32`.
pub struct Viewer {
    device: wgpu::Device,
    pipeline: Arc<gpu::Pipeline>,
    camera: camera::Camera,
    scene: Option<Scene>,
    load: Option<load::Load<gpu::Chunks>>,
    error: Option<load::Failure>,
    mode: Option<ColorMode>,
    single_pixel: bool,
    max_points: usize,
    /// The fit needs the widget's aspect ratio, known only while drawing.
    needs_fit: bool,
    /// The one segment shown, an index into `Info::segments`.
    selected: Option<usize>,
}

impl Viewer {
    pub fn new(rs: &egui_wgpu::RenderState) -> Self {
        Self {
            device: rs.device.clone(),
            pipeline: Arc::new(gpu::Pipeline::new(rs)),
            camera: camera::Camera::default(),
            scene: None,
            load: None,
            error: None,
            mode: None,
            single_pixel: false,
            max_points: DEFAULT_MAX_POINTS,
            needs_fit: false,
            selected: None,
        }
    }

    /// Applies from the next `load`.
    pub fn set_max_points(&mut self, max_points: usize) {
        self.max_points = max_points.clamp(1, MAX_POINTS_LIMIT);
    }

    /// Starts loading `path` in the background, replacing the current cloud.
    pub fn load(&mut self, ctx: &egui::Context, path: PathBuf) {
        self.clear();
        let (ctx, device) = (ctx.clone(), self.device.clone());
        self.load = Some(load::Load::start(
            path,
            self.max_points,
            move || ctx.request_repaint(),
            move |vertices| gpu::upload(&device, vertices),
        ));
    }

    /// Cancels any load and frees the current cloud.
    pub fn clear(&mut self) {
        self.load = None;
        self.scene = None;
        self.error = None;
        self.selected = None;
    }

    /// The last load ended in an error.
    pub fn failed(&self) -> bool {
        self.error.is_some()
    }

    fn poll(&mut self) {
        match self.load.as_ref().and_then(load::Load::poll) {
            None => return,
            Some(Ok((info, chunks))) => {
                self.scene = Some(Scene {
                    info,
                    chunks: Arc::new(chunks),
                });
                self.needs_fit = true;
            }
            Some(Err(message)) => self.error = Some(message),
        }
        self.load = None;
    }

    /// Fills the available space.
    pub fn ui(&mut self, ui: &mut Ui, lang: Lang) {
        self.poll();
        let size = ui.available_size().max(egui::Vec2::ZERO);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        response.widget_info(|| WidgetInfo::labeled(Role::Canvas, true, Text::View3d.get(lang)));
        let visible = rect
            .intersect(ui.ctx().viewport_rect())
            .intersect(ui.clip_rect());
        if !(visible.width() >= 1.0 && visible.height() >= 1.0) {
            return;
        }
        ui.painter().rect_filled(rect, 0.0, style::VIEW);
        self.input(ui, &response, rect);
        self.draw(ui, rect);
        if response.has_focus() {
            ui.painter().rect_stroke(
                rect,
                0.0,
                Stroke::new(style::FOCUS_WIDTH, style::ACCENT_TEXT),
                StrokeKind::Inside,
            );
        }
        self.status(ui, rect, lang);
        if rect.width() >= OVERLAY_MIN.x && rect.height() >= OVERLAY_MIN.y && self.scene.is_some() {
            let bar_bottom = self.view_bar(ui, rect, lang);
            self.legend(ui, rect, bar_bottom, lang);
        }
    }

    fn input(&mut self, ui: &Ui, response: &egui::Response, rect: Rect) {
        if response.clicked() || response.drag_started() {
            response.request_focus();
        }
        let height = f64::from(rect.height());
        let delta = response.drag_delta();
        let (dx, dy) = (f64::from(delta.x), f64::from(delta.y));
        if response.dragged_by(PointerButton::Primary) {
            self.camera.orbit(dx, dy);
        } else if response.dragged_by(PointerButton::Secondary)
            || response.dragged_by(PointerButton::Middle)
        {
            self.camera.pan(dx, dy, height);
        }
        if response.hovered() {
            let scroll = ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta.y));
            self.camera.zoom(f64::from(scroll));
        }
        if !response.has_focus() {
            return;
        }
        // Otherwise egui moves the focus with the arrow keys.
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                response.id,
                egui::EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    ..Default::default()
                },
            );
        });
        let (keys, shift, command) = ui.input(|i| {
            let n = |key| i.num_presses(key) as f64;
            (
                [
                    n(Key::ArrowRight) - n(Key::ArrowLeft),
                    n(Key::ArrowDown) - n(Key::ArrowUp),
                    n(Key::Plus) + n(Key::Equals) - n(Key::Minus),
                ],
                i.modifiers.shift,
                i.modifiers.command,
            )
        });
        let [x, y, zoom] = keys;
        if shift {
            self.camera.pan(x * KEY_DRAG, y * KEY_DRAG, height);
        } else {
            self.camera.orbit(x * KEY_DRAG, y * KEY_DRAG);
        }
        // Ctrl +/- is the zoom of the whole interface.
        if !command {
            self.camera.zoom(zoom * KEY_SCROLL);
        }
    }

    fn draw(&mut self, ui: &Ui, rect: Rect) {
        let Some(scene) = &self.scene else {
            return;
        };
        let aspect = f64::from(rect.width() / rect.height());
        if std::mem::take(&mut self.needs_fit) {
            self.camera.perspective();
            self.camera.fit(scene.info.min, scene.info.max, aspect);
        }
        // egui clamps the GPU viewport to the screen, so draw into the on-screen part only.
        let on_screen = rect.intersect(ui.ctx().viewport_rect());
        let array = |r: Rect| [r.min.x, r.min.y, r.width(), r.height()].map(f64::from);
        let mvp = camera::crop(self.camera.view_proj(aspect), array(rect), array(on_screen));
        let ppp = ui.ctx().pixels_per_point();
        let mode = ColorMode::resolve(self.mode, scene.info.has_color);
        let range = if mode == ColorMode::Intensity {
            scene.info.intensity
        } else {
            scene.info.height
        };
        let uniforms = gpu::Uniforms::new(
            mvp,
            (on_screen.size() * ppp).into(),
            2.0 * ppp,
            mode as u32,
            range,
            self.selected.map_or(gpu::ALL_SEGMENTS, |i| i as u32),
        );
        ui.painter().add(egui_wgpu::Callback::new_paint_callback(
            on_screen,
            gpu::Draw {
                pipeline: self.pipeline.clone(),
                chunks: scene.chunks.clone(),
                uniforms,
                single_pixel: self.single_pixel,
            },
        ));
    }

    /// Message in the middle: empty, loading or failed.
    fn status(&self, ui: &mut Ui, rect: Rect, lang: Lang) {
        let failed = |detail: &str| format!("{}\n{detail}", Text::ViewerError.get(lang));
        let text = if let Some(load) = &self.load {
            format!(
                "{} {:.0}%",
                Text::ViewerLoading.get(lang),
                load.progress() * 100.0
            )
        } else if let Some(error) = &self.error {
            match error {
                load::Failure::Missing => Text::ResultGone.get(lang).to_owned(),
                load::Failure::Stopped => failed(Text::ViewerStopped.get(lang)),
                load::Failure::Read(detail) => failed(detail),
            }
        } else if let Some(scene) = &self.scene {
            if scene.info.shown > 0 {
                return;
            }
            Text::ViewerNoPoints.get(lang).to_owned()
        } else {
            Text::ViewerEmpty.get(lang).to_owned()
        };
        let color = if self.error.is_some() {
            style::ERROR
        } else {
            style::MUTED
        };
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink(INSET)).layout(
            egui::Layout::centered_and_justified(egui::Direction::TopDown),
        ));
        child.set_clip_rect(rect.intersect(ui.clip_rect()));
        child.add(egui::Label::new(RichText::new(text).color(color)).wrap());
    }

    /// Returns the area the card covers.
    fn overlay(ui: &Ui, rect: Rect, id: &str, pivot: Align2, add: impl FnOnce(&mut Ui)) -> Rect {
        // An area does not inherit the disabled state of the view it floats over.
        let enabled = ui.is_enabled();
        egui::Area::new(ui.scope_id().with(id))
            .fixed_pos(pivot.pos_in_rect(&rect.shrink(INSET)))
            .pivot(pivot)
            .constrain_to(rect)
            .show(ui.ctx(), |ui| {
                ui.set_max_width(rect.width() - 2.0 * INSET);
                if !enabled {
                    ui.disable();
                }
                style::card().show(ui, add);
            })
            .response
            .rect
    }

    /// Returns the bottom edge of the bar.
    fn view_bar(&mut self, ui: &Ui, rect: Rect, lang: Lang) -> f32 {
        let Some(scene) = &self.scene else {
            return rect.top();
        };
        let (has_color, min, max) = (scene.info.has_color, scene.info.min, scene.info.max);
        let aspect = f64::from(rect.width() / rect.height());
        let bar = Self::overlay(ui, rect, "view bar", Align2::LEFT_TOP, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.button(Text::ViewTop.get(lang)).clicked() {
                    self.camera.top();
                    self.camera.fit(min, max, aspect);
                }
                if ui.button(Text::ViewPerspective.get(lang)).clicked() {
                    self.camera.perspective();
                }
                if ui.button(Text::ViewFit.get(lang)).clicked() {
                    self.camera.fit(min, max, aspect);
                }
                ui.separator();
                let current = ColorMode::resolve(self.mode, has_color);
                for (mode, name) in [
                    (ColorMode::Height, Text::ColorHeight),
                    (ColorMode::Intensity, Text::ColorIntensity),
                    (ColorMode::FlightLine, Text::ColorLine),
                    (ColorMode::ReturnNumber, Text::ColorReturn),
                    (ColorMode::Rgb, Text::ColorRgb),
                ] {
                    if (has_color || mode != ColorMode::Rgb)
                        && ui.radio(current == mode, name.get(lang)).clicked()
                    {
                        self.mode = Some(mode);
                    }
                }
                ui.separator();
                ui.radio_value(&mut self.single_pixel, false, Text::PointTwoPx.get(lang));
                ui.radio_value(&mut self.single_pixel, true, Text::PointOnePx.get(lang));
            });
        });
        bar.bottom()
    }

    fn legend(&self, ui: &Ui, rect: Rect, bar_bottom: f32, lang: Lang) {
        let Some(scene) = &self.scene else {
            return;
        };
        let info = &scene.info;
        let mode = ColorMode::resolve(self.mode, info.has_color);
        // What is left below the view bar, inside the inset and the card margins.
        let margins = f32::from(style::CARD_MARGIN.top) + f32::from(style::CARD_MARGIN.bottom);
        let height = rect.bottom() - bar_bottom - 2.0 * INSET - margins;
        if height < style::FONT_SECTION {
            return;
        }
        let contents = |ui: &mut Ui| {
            match mode {
                ColorMode::Height => {
                    ui.label(Text::ColorHeight.get(lang));
                    let z = |v: f32| format!("{:.1} m", info.origin[2] + f64::from(v));
                    gradient(ui, &HEIGHT_RAMP, z(info.height.0), z(info.height.1));
                }
                ColorMode::Intensity => {
                    ui.label(Text::ColorIntensity.get(lang));
                    let (lo, hi) = info.intensity;
                    let stops = INTENSITY_GREY.map(|v| [v; 3]);
                    gradient(ui, &stops, format!("{lo:.0}"), format!("{hi:.0}"));
                }
                ColorMode::FlightLine => {
                    ui.label(Text::ColorLine.get(lang));
                    for (i, line) in info.lines.iter().take(LEGEND_LINES).enumerate() {
                        swatch(ui, i, &line.to_string());
                    }
                    if info.lines.len() > LEGEND_LINES {
                        ui.label("...");
                    }
                }
                ColorMode::ReturnNumber => {
                    ui.label(Text::ColorReturn.get(lang));
                    for n in 1..=info.max_return {
                        swatch(ui, usize::from(n) - 1, &n.to_string());
                    }
                }
                ColorMode::Rgb => {
                    ui.label(Text::ColorRgb.get(lang));
                }
            }
            ui.label(
                RichText::new(format!(
                    "{}: {} / {}",
                    Text::PointsShown.get(lang),
                    info.shown,
                    info.total
                ))
                .small(),
            );
        };
        Self::overlay(ui, rect, "legend", Align2::LEFT_BOTTOM, |ui| {
            egui::ScrollArea::vertical()
                .max_height(height)
                .min_scrolled_height(height)
                .show(ui, contents);
        });
    }
}

fn color32([r, g, b]: [u8; 3]) -> Color32 {
    Color32::from_rgb(r, g, b)
}

fn gradient(ui: &mut Ui, stops: &[[u8; 3]], low: String, high: String) {
    let (bar, _) = ui.allocate_exact_size(style::GRADIENT, Sense::hover());
    let mut mesh = Mesh::default();
    for (i, &stop) in stops.iter().enumerate() {
        let x = bar.left() + bar.width() * i as f32 / (stops.len() - 1) as f32;
        mesh.colored_vertex(pos2(x, bar.top()), color32(stop));
        mesh.colored_vertex(pos2(x, bar.bottom()), color32(stop));
        if i > 0 {
            let v = 2 * i as u32;
            mesh.add_triangle(v - 2, v - 1, v);
            mesh.add_triangle(v - 1, v + 1, v);
        }
    }
    ui.painter().add(Shape::mesh(mesh));
    ui.label(RichText::new(format!("{low} .. {high}")).small());
}

fn swatch(ui: &mut Ui, index: usize, label: &str) {
    ui.horizontal(|ui| {
        let (square, _) = ui.allocate_exact_size(style::SWATCH, Sense::hover());
        let color = color32(CLASS_COLORS[index % CLASS_COLORS.len()]);
        ui.painter().rect_filled(square, 2.0, color);
        ui.label(RichText::new(label).small());
    });
}
