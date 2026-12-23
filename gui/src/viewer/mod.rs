//! The 3D point cloud viewer widget.

mod camera;
mod cloud;
mod gpu;
mod load;
mod overlay;
mod timeline;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, Color32, Key, Mesh, PointerButton, Pos2, Rect, RichText, Role, Sense, Shape,
    Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2,
};
use eframe::egui_wgpu::{self, wgpu};

use crate::edits::{self, Grip};
use crate::style::{self, Icon};
use crate::text::{self, Lang, Text};
use crate::track::{self, Track};
use cloud::{CLASS_COLORS, HEIGHT_RAMP, INTENSITY_GREY, Info};
pub use cloud::{ColorMode, SegmentKind};
pub(crate) use load::WakeOnDrop;
use rustation_geo::SegmentKind as TrackKind;
use rustation_time::GpsTime;

pub const DEFAULT_MAX_POINTS: usize = 5_000_000;
pub const MAX_POINTS_LIMIT: usize = 20_000_000;

/// A load shorter than this shows no progress: a flash of it looks like a fault.
const LOADING_SHOWN_AFTER: Duration = Duration::from_secs(1);

/// Keyboard step in logical pixels of equivalent drag, and in scroll units.
const KEY_DRAG: f64 = 20.0;
const KEY_SCROLL: f64 = 100.0;
/// Gap between the view edge and the overlays.
const INSET: f32 = style::PANEL_GAP;
/// Below this size there is no room for the overlays.
const OVERLAY_MIN: egui::Vec2 = vec2(200.0, 150.0);
/// Flight lines listed in the legend before "...".
const LEGEND_LINES: usize = 12;
/// Room around a track that is fitted without a cloud: a share of its extent, and at least metres.
const TRACK_MARGIN: (f64, f64) = (0.05, 10.0);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum PointSize {
    #[default]
    Auto,
    One,
    Two,
}

/// The track on screen: per segment, each visible piece with its share of the segment's time.
type Pieces = Vec<Vec<(f32, [Pos2; 2])>>;

/// A change of the range of a segment, asked for on the timeline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Request {
    pub segment: usize,
    /// `None`: back to the automatic range.
    pub range: Option<(GpsTime, GpsTime)>,
    /// The change is complete: save it.
    pub done: bool,
}

/// A range being dragged.
#[derive(Clone, Copy)]
struct Drag {
    segment: usize,
    grip: Grip,
    /// The range when the drag began.
    from: (GpsTime, GpsTime),
    press_x: f32,
    /// The part of the flight on the timeline, kept for the whole drag.
    window: (f64, f64),
}

struct Scene {
    /// The flight folder it was loaded for.
    flight: Option<PathBuf>,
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
    /// When that load began.
    load_started: Instant,
    error: Option<load::Failure>,
    mode: Option<ColorMode>,
    point_size: PointSize,
    max_points: usize,
    /// The fit needs the widget's aspect ratio, known only while drawing.
    needs_fit: bool,
    /// The one segment shown: an index into the track's segments, or without a track into the
    /// cloud's ([`Info::segments`]).
    selected: Option<usize>,
    /// The flight folder that `track` and the camera belong to.
    flight: Option<PathBuf>,
    track: Option<Arc<Track>>,
    /// The user moved the camera since the flight was chosen: nothing may fit it again.
    moved: bool,
    /// The origin the camera target is relative to.
    anchor: Option<[f64; 3]>,
    /// Seconds since the start of the track.
    playhead: f64,
    grid: bool,
    /// The user's choice; unset follows the width of the view.
    info_open: Option<bool>,
    /// Label and value of each row of the info card; the first is the flight's name.
    info: Vec<(String, String)>,
    drag: Option<Drag>,
    request: Option<Request>,
    /// Whether dragged ends of a range go to the borders of the survey lines.
    snap: bool,
    /// Whether runs of this flight use strip adjustment, which decides the lines they take.
    adjust: bool,
}

impl Viewer {
    pub fn new(rs: &egui_wgpu::RenderState) -> Self {
        Self {
            device: rs.device.clone(),
            pipeline: Arc::new(gpu::Pipeline::new(rs)),
            camera: camera::Camera::default(),
            scene: None,
            load: None,
            load_started: Instant::now(),
            error: None,
            mode: None,
            point_size: PointSize::default(),
            max_points: DEFAULT_MAX_POINTS,
            needs_fit: false,
            selected: None,
            flight: None,
            track: None,
            moved: false,
            anchor: None,
            playhead: 0.0,
            grid: true,
            info_open: None,
            info: Vec::new(),
            drag: None,
            request: None,
            snap: true,
            adjust: false,
        }
    }

    /// The flight being looked at and its track, once read. Cheap; call it every frame.
    pub fn set_flight(&mut self, flight: Option<&Path>, track: Option<Arc<Track>>) {
        if self.flight.as_deref() != flight {
            self.flight = flight.map(Path::to_path_buf);
            self.track = None;
            self.selected = None;
            self.playhead = 0.0;
            self.moved = false;
            self.anchor = None;
            self.needs_fit = true;
            self.drag = None;
            self.request = None;
        }
        let same = match (&self.track, &track) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        if !same {
            // the same track with other edits keeps its indices
            let edited = matches!((&self.track, &track),
                (Some(a), Some(b)) if Arc::ptr_eq(&a.auto, &b.auto));
            // another zone: positions before and after cannot be compared
            let moved_zone = matches!((&self.track, &track),
                (Some(a), Some(b)) if a.epsg != b.epsg);
            if moved_zone {
                self.anchor = None;
            }
            if !edited {
                // an index into the cloud's segments means nothing for the track
                self.selected = None;
                self.playhead = 0.0;
                self.drag = None;
            }
            // the fit to a cloud stays
            self.needs_fit |= !self.moved && self.scene.is_none() && (!edited || moved_zone);
            self.track = track;
            // a segment the edits left no room for
            let gone = |i: usize| {
                let s = self.track.as_ref().and_then(|t| t.segments.get(i));
                s.is_some_and(|s| s.number == 0)
            };
            if self.selected.is_some_and(gone) {
                self.selected = None;
            }
        }
    }

    /// What the timeline asked to change, once.
    pub fn take_edit(&mut self) -> Option<Request> {
        self.request.take()
    }

    /// Whether a handle or the range on the timeline is being dragged.
    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// The isolated segment of the track.
    pub fn active(&self) -> Option<usize> {
        self.track.as_ref().and(self.selected)
    }

    /// Isolates a segment of the track, or shows all if it already is. A survey line gets the
    /// playhead in its middle.
    pub fn toggle(&mut self, segment: usize) {
        self.selected = (self.selected != Some(segment)).then_some(segment);
        let line = self.selected.and(self.track.as_ref()).and_then(|t| {
            let s = t.segments.get(segment)?;
            (s.kind == TrackKind::Survey).then_some((t.start(), s.t0, s.t1))
        });
        if let Some((start, t0, t1)) = line {
            self.playhead = (track::seconds(start, t0) + track::seconds(start, t1)) / 2.0;
        }
    }

    pub fn set_adjust(&mut self, adjust: bool) {
        self.adjust = adjust;
    }

    pub fn show_all(&mut self) {
        self.selected = None;
    }

    /// Rows of the info card over the view; the first one is its title.
    pub fn set_info(&mut self, rows: Vec<(String, String)>) {
        self.info = rows;
    }

    /// Point colours of the file, as soon as a cloud has them.
    pub fn show_rgb(&mut self) {
        self.mode = Some(ColorMode::Rgb);
    }

    /// How far the running load is, `0..=1`; `None` while it is too young to be mentioned.
    pub fn cloud_progress(&self) -> Option<f32> {
        let load = self.load.as_ref()?;
        (self.load_started.elapsed() >= LOADING_SHOWN_AFTER).then(|| load.progress())
    }

    /// Points shown and in the file, of the loaded cloud.
    pub fn points(&self) -> Option<(usize, u64)> {
        self.scene.as_ref().map(|s| (s.info.shown, s.info.total))
    }

    /// Applies from the next `load`.
    pub fn set_max_points(&mut self, max_points: usize) {
        self.max_points = max_points.clamp(1, MAX_POINTS_LIMIT);
    }

    /// Starts loading `path` in the background. `view` is a thinned copy to show in its place and
    /// the number of points of `path`. A cloud of the same flight stays until the new one is ready.
    pub fn load(&mut self, ctx: &egui::Context, path: PathBuf, view: Option<(PathBuf, u64)>) {
        let kept = self.scene.take().filter(|s| s.flight == self.flight);
        self.clear();
        self.scene = kept;
        self.load_started = Instant::now();
        // shows the progress on time even if the reader is silent
        ctx.request_repaint_after(LOADING_SHOWN_AFTER);
        let (ctx, device) = (ctx.clone(), self.device.clone());
        self.load = Some(load::Load::start(
            path,
            view,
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
        if self.track.is_none() {
            self.selected = None;
        }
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
                    flight: self.flight.clone(),
                    info,
                    chunks: Arc::new(chunks),
                });
                self.needs_fit |= !self.moved;
            }
            Some(Err(message)) => {
                // the cloud kept during the load is not this result
                self.scene = None;
                self.error = Some(message);
            }
        }
        self.load = None;
    }

    /// The scene's origin in map coordinates: the cloud's, else near the start of the track.
    fn origin(&self) -> Option<[f64; 3]> {
        match (&self.scene, &self.track) {
            (Some(s), _) if s.info.shown > 0 => Some(s.info.origin),
            (_, Some(t)) => t.points.first().map(|p| p.pos.map(f64::round)),
            _ => None,
        }
    }

    /// What "fit" shows, relative to the origin: the cloud, else the track with a margin.
    fn bounds(&self) -> Option<([f64; 3], [f64; 3])> {
        if let Some(s) = self.scene.as_ref().filter(|s| s.info.shown > 0) {
            return Some((s.info.min, s.info.max));
        }
        let (track, origin) = (self.track.as_ref()?, self.origin()?);
        let (min, max) = track.bounds();
        let extent = (0..3).map(|i| max[i] - min[i]).fold(0.0, f64::max);
        let margin = (extent * TRACK_MARGIN.0).max(TRACK_MARGIN.1);
        Some((
            std::array::from_fn(|i| min[i] - origin[i] - margin),
            std::array::from_fn(|i| max[i] - origin[i] + margin),
        ))
    }

    /// Height of the ground grid, relative to the origin.
    fn ground(&self) -> Option<f64> {
        if let Some(s) = self.scene.as_ref().filter(|s| s.info.shown > 0) {
            return Some(f64::from(s.info.height.0));
        }
        let (track, origin) = (self.track.as_ref()?, self.origin()?);
        Some(track.bounds().0[2] - origin[2])
    }

    /// Keeps the view in place when the origin changes, then fits if that is due.
    fn frame(&mut self, aspect: f64) {
        let Some(origin) = self.origin() else {
            return;
        };
        if let Some(old) = self.anchor.replace(origin) {
            for i in 0..3 {
                self.camera.target[i] += old[i] - origin[i];
            }
        }
        if std::mem::take(&mut self.needs_fit)
            && let Some((min, max)) = self.bounds()
        {
            self.camera.perspective();
            self.camera.fit(min, max, aspect);
        }
    }

    /// What of the cloud to draw: its segments, one bit each, and the range of point times.
    fn isolation(&self) -> ([u32; 8], [f32; 2]) {
        let all = (gpu::ALL_SEGMENTS, overlay::ALL_TIMES);
        let (Some(selected), Some(scene)) = (self.selected, &self.scene) else {
            return all;
        };
        let Some(track) = &self.track else {
            let mut bits = [0; 8];
            if let Some(word) = bits.get_mut(selected / 32) {
                *word = 1 << (selected % 32);
            }
            return (bits, overlay::ALL_TIMES);
        };
        match (track.segments.get(selected), scene.info.time_origin) {
            (Some(s), Some(origin)) => {
                (gpu::ALL_SEGMENTS, overlay::time_window(origin, s.t0, s.t1))
            }
            // a cloud without GPS time cannot be matched with the track
            _ => all,
        }
    }

    /// The J number of each segment of the cloud, as far as the track knows.
    fn line_numbers(&self) -> Vec<Option<u16>> {
        let scene = self.scene.as_ref();
        match (scene, &self.track) {
            (Some(s), Some(t)) => s.info.time_origin.map_or_else(Vec::new, |origin| {
                overlay::line_numbers(&s.info.segments, origin, &t.segments)
            }),
            _ => Vec::new(),
        }
    }

    /// Label and colour slot of each flight line of the cloud.
    fn line_legend(&self) -> Vec<(usize, String)> {
        let Some(scene) = &self.scene else {
            return Vec::new();
        };
        let (info, numbers) = (&scene.info, self.line_numbers());
        let slots = overlay::color_slots(&info.segments, &info.lines, &numbers);
        let mut out: Vec<(usize, String)> = Vec::new();
        for (place, &line) in info.lines.iter().enumerate() {
            let entry = match info.segments.iter().position(|s| s.line == Some(line)) {
                Some(i) => {
                    let slot = (slots.get(i / 8).copied().unwrap_or(0) >> (i % 8 * 4)) & 7;
                    let number = numbers.get(i).copied().flatten();
                    let label = number.map_or_else(
                        || line.to_string(),
                        |n| text::track_name(TrackKind::Survey, n),
                    );
                    (slot as usize, label)
                }
                None => (place, line.to_string()),
            };
            if !out.contains(&entry) {
                out.push(entry);
            }
        }
        out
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
        let aspect = f64::from(rect.width() / rect.height());
        self.frame(aspect);
        self.input(ui, &response, rect);
        let projector = overlay::Projector {
            mvp: self.camera.view_proj(aspect),
            rect,
        };
        let pieces = self.pieces(&projector);
        let hovered = response.hover_pos().and_then(|p| pick(&pieces, p));
        if response.clicked()
            && let Some(i) = hovered
            && self.track.as_ref().is_some_and(|t| i < t.segments.len())
        {
            self.toggle(i);
            // the playhead goes where the line was clicked
            if let (Some(t), Some(at)) = (&self.track, response.interact_pointer_pos())
                && self.selected == Some(i)
                && let Some(s) = t.segments.get(i)
                && let Some(share) = share_at(&pieces[i], at)
            {
                let since = |t_| track::seconds(t.start(), t_);
                self.playhead = since(s.t0) + f64::from(share) * track::seconds(s.t0, s.t1);
            }
        }
        self.draw_grid(ui, &projector);
        self.draw(ui, rect);
        self.draw_track(ui, &projector, &pieces, hovered);
        if let Some(tip) = hovered.and_then(|i| self.segment_tip(i)) {
            response.clone().on_hover_text_at_pointer(tip);
        }
        if response.has_focus() {
            ui.painter().rect_stroke(
                rect,
                0.0,
                Stroke::new(style::FOCUS_WIDTH, style::ACCENT_TEXT),
                StrokeKind::Inside,
            );
        }
        self.status(ui, rect, lang);
        let content = self.scene.is_some() || self.track.is_some();
        if rect.width() >= OVERLAY_MIN.x && rect.height() >= OVERLAY_MIN.y && content {
            let bar = self.view_bar(ui, rect, lang);
            if self.track.is_some()
                && let Some(progress) = self.cloud_progress()
            {
                let below = Rect::from_min_max(pos2(rect.left(), bar.bottom()), rect.max);
                Self::overlay(ui, below, "loading", Align2::CENTER_TOP, |ui| {
                    ui.label(text::loading_cloud(lang, progress));
                });
            }
            self.info_card(ui, rect, bar, lang);
            self.active_card(ui, rect, lang);
            self.legend(ui, rect, bar.bottom(), lang);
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
            self.moved = true;
        } else if response.dragged_by(PointerButton::Secondary)
            || response.dragged_by(PointerButton::Middle)
        {
            self.camera.pan(dx, dy, height);
            self.moved = true;
        }
        if response.hovered() {
            let scroll = ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta.y));
            self.camera.zoom(f64::from(scroll));
            self.moved |= scroll != 0.0;
        }
        if !response.has_focus() {
            return;
        }
        // Otherwise egui moves the focus with the arrow keys, and Escape leaves the view.
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                response.id,
                egui::EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: self.selected.is_some(),
                    ..Default::default()
                },
            );
        });
        let (keys, shift, command, escape) = ui.input(|i| {
            let n = |key| i.num_presses(key) as f64;
            (
                [
                    n(Key::ArrowRight) - n(Key::ArrowLeft),
                    n(Key::ArrowDown) - n(Key::ArrowUp),
                    n(Key::Plus) + n(Key::Equals) - n(Key::Minus),
                ],
                i.modifiers.shift,
                i.modifiers.command,
                i.key_pressed(Key::Escape),
            )
        });
        if escape {
            self.selected = None;
        }
        let [x, y, zoom] = keys;
        // Ctrl +/- zooms the interface, not the camera
        self.moved |= x != 0.0 || y != 0.0 || (!command && zoom != 0.0);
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
        let (shown, window) = self.isolation();
        let numbers = self.line_numbers();
        let Some(scene) = &self.scene else {
            return;
        };
        let aspect = f64::from(rect.width() / rect.height());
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
        let size = match self.point_size {
            PointSize::Two => 2.0,
            PointSize::One => 1.0,
            PointSize::Auto => {
                let info = &scene.info;
                // the box of the points, so a little wider than the mean spacing
                let area = (info.max[0] - info.min[0]) * (info.max[1] - info.min[1]);
                let spacing = (area / info.shown.max(1) as f64).sqrt();
                let ppm = f64::from(rect.height()) / self.camera.view_height_m();
                overlay::auto_point_size(ppm, spacing)
            }
        };
        let mut uniforms = gpu::Uniforms::new(
            mvp,
            (on_screen.size() * ppp).into(),
            size * ppp,
            mode as u32,
            range,
            shown,
        )
        .window(window);
        if !scene.info.segments.is_empty() {
            let info = &scene.info;
            let slots = overlay::color_slots(&info.segments, &info.lines, &numbers);
            uniforms = uniforms.slots(slots);
        }
        ui.painter().add(egui_wgpu::Callback::new_paint_callback(
            on_screen,
            gpu::Draw {
                pipeline: self.pipeline.clone(),
                chunks: scene.chunks.clone(),
                uniforms,
                single_pixel: self.point_size == PointSize::One,
            },
        ));
    }

    fn draw_grid(&self, ui: &Ui, projector: &overlay::Projector) {
        let (Some(origin), Some(bounds), Some(z)) = (self.origin(), self.bounds(), self.ground())
        else {
            return;
        };
        if !self.grid {
            return;
        }
        let aspect = f64::from(projector.rect.width() / projector.rect.height());
        let width = self.camera.view_height_m() * aspect;
        let painter = ui.painter().with_clip_rect(projector.rect);
        for [a, b] in overlay::grid(origin, bounds, self.camera.target, width, z) {
            if let Some(line) = projector.line(a, b) {
                painter.line_segment(line, Stroke::new(1.0, style::GRID));
            }
        }
    }

    /// The track on screen, one list per segment (all in one without segments).
    fn pieces(&self, projector: &overlay::Projector) -> Pieces {
        let (Some(track), Some(origin)) = (&self.track, self.origin()) else {
            return Vec::new();
        };
        let local = |p: [f64; 3]| std::array::from_fn(|i| p[i] - origin[i]);
        let project = |t0, t1| {
            let length = track::seconds(t0, t1).max(f64::MIN_POSITIVE);
            track
                .polyline(t0, t1)
                .windows(2)
                .filter_map(|w| {
                    let share = (track::seconds(t0, w[0].t) / length) as f32;
                    let line = projector.line(local(w[0].pos), local(w[1].pos))?;
                    Some((share, line))
                })
                .collect()
        };
        if track.segments.is_empty() {
            return vec![project(track.start(), track.end())];
        }
        track.segments.iter().map(|s| project(s.t0, s.t1)).collect()
    }

    fn draw_track(
        &self,
        ui: &Ui,
        projector: &overlay::Projector,
        pieces: &Pieces,
        hovered: Option<usize>,
    ) {
        let Some(track) = &self.track else {
            return;
        };
        let painter = ui.painter().with_clip_rect(projector.rect);
        // what no segment covers is still track
        if let Some(origin) = self.origin() {
            let local = |p: [f64; 3]| std::array::from_fn(|i| p[i] - origin[i]);
            for (t0, t1) in track.uncovered() {
                for w in track.polyline(t0, t1).windows(2) {
                    if let Some(line) = projector.line(local(w[0].pos), local(w[1].pos)) {
                        painter.line_segment(line, Stroke::new(1.0, style::TRACK_OTHER));
                    }
                }
            }
        }
        let active = self.selected;
        // the lines a run would take stand out
        let processed: Vec<usize> = edits::processed(track, self.adjust)
            .into_iter()
            .map(|l| l.0)
            .collect();
        let survey = |i: usize| processed.contains(&i);
        // turns below lines, the hovered and the active one on top
        let mut order: Vec<usize> = (0..pieces.len()).collect();
        order.sort_by_key(|&i| (active == Some(i), hovered == Some(i), survey(i)));
        for i in order {
            for &(share, line) in &pieces[i] {
                let stroke = if active == Some(i) {
                    let color = style::TRACK_START.lerp_to_gamma(style::TRACK_END, share);
                    Stroke::new(style::TRACK_ACTIVE_WIDTH, color)
                } else if hovered == Some(i) {
                    Stroke::new(style::TRACK_ACTIVE_WIDTH, style::TEXT)
                } else if survey(i) {
                    Stroke::new(style::TRACK_WIDTH, style::TRACK_LINE)
                } else {
                    Stroke::new(1.0, style::TRACK_OTHER)
                };
                painter.line_segment(line, stroke);
            }
        }
        // the playhead: a dot with a stick down to the ground
        let t = track.start().as_ns() + (self.playhead * 1e9) as i64;
        let (Some(p), Some(origin), Some(ground)) = (
            track.position(rustation_time::GpsTime::from_ns(t)),
            self.origin(),
            self.ground(),
        ) else {
            return;
        };
        let at: [f64; 3] = std::array::from_fn(|i| p[i] - origin[i]);
        if let Some(stick) = projector.line(at, [at[0], at[1], ground]) {
            painter.line_segment(stick, Stroke::new(1.0, style::PLAYHEAD));
        }
        if let Some(dot) = projector.point(at) {
            painter.circle_filled(dot, style::PLAYHEAD_DOT, style::PLAYHEAD);
        }
    }

    fn segment_tip(&self, i: usize) -> Option<String> {
        let s = self.track.as_ref()?.segments.get(i)?;
        Some(text::track_tip(s))
    }

    /// Message in the middle: empty, loading or failed.
    fn status(&self, ui: &mut Ui, rect: Rect, lang: Lang) {
        let failed = |detail: &str| format!("{}\n{detail}", Text::ViewerError.get(lang));
        // over a track the progress is a card, see `ui`
        if self.load.is_some() && self.track.is_some() {
            return;
        }
        // a cloud kept while its successor loads stays clear of the message
        if self.load.is_some() && self.scene.is_some() {
            return;
        }
        let text = if self.load.is_some() {
            let Some(progress) = self.cloud_progress() else {
                return;
            };
            format!("{} {:.0}%", Text::ViewerLoading.get(lang), progress * 100.0)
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
        } else if self.track.is_some() {
            return;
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

    /// Returns the area the bar covers.
    fn view_bar(&mut self, ui: &Ui, rect: Rect, lang: Lang) -> Rect {
        let has_color = self.scene.as_ref().map(|s| s.info.has_color);
        let bounds = self.bounds();
        let aspect = f64::from(rect.width() / rect.height());
        Self::overlay(ui, rect, "view bar", Align2::CENTER_TOP, |ui| {
            ui.horizontal_wrapped(|ui| {
                let button = |ui: &mut Ui, icon, name: Text, active| {
                    style::view_button(ui, icon, name.get(lang), active).clicked()
                };
                let top = button(ui, Icon::TopView, Text::ViewTop, false);
                if top {
                    self.camera.top();
                }
                let tilt = button(ui, Icon::Perspective, Text::ViewPerspective, false);
                if tilt {
                    self.camera.perspective();
                }
                let fit = button(ui, Icon::Fit, Text::ViewFit, false);
                if (top || fit)
                    && let Some((min, max)) = bounds
                {
                    self.camera.fit(min, max, aspect);
                }
                self.moved |= top || tilt;
                // back to the automatic view
                if fit {
                    self.moved = false;
                }
                if button(ui, Icon::Grid, Text::ViewGrid, self.grid) {
                    self.grid = !self.grid;
                }
                let Some(has_color) = has_color else {
                    return;
                };
                let modes = [
                    (ColorMode::Height, Text::ColorHeight),
                    (ColorMode::Intensity, Text::ColorIntensity),
                    (ColorMode::FlightLine, Text::ColorLine),
                    (ColorMode::ReturnNumber, Text::ColorReturn),
                    (ColorMode::Rgb, Text::ColorRgb),
                ];
                let current = ColorMode::resolve(self.mode, has_color);
                let name = modes.iter().find(|m| m.0 == current).map(|m| m.1);
                let name = name.map_or("", |n| n.get(lang));
                menu_button(ui, Icon::Palette, Text::ColorBy.get(lang), name, |ui| {
                    for (mode, name) in modes {
                        if (has_color || mode != ColorMode::Rgb)
                            && ui
                                .selectable_label(current == mode, name.get(lang))
                                .clicked()
                        {
                            self.mode = Some(mode);
                        }
                    }
                });
                let sizes = [
                    (PointSize::Auto, Text::PointAuto),
                    (PointSize::One, Text::PointOnePx),
                    (PointSize::Two, Text::PointTwoPx),
                ];
                let name = sizes.iter().find(|s| s.0 == self.point_size).map(|s| s.1);
                let name = name.map_or("", |n| n.get(lang));
                let title = Text::PointSizeName.get(lang);
                menu_button(ui, Icon::PointSize, title, name, |ui| {
                    for (size, name) in sizes {
                        ui.selectable_value(&mut self.point_size, size, name.get(lang));
                    }
                });
            });
        })
    }

    /// Top right, below the view bar where the two would meet.
    fn info_card(&mut self, ui: &Ui, rect: Rect, bar: Rect, lang: Lang) {
        let Some(((_, title), rows)) = self.info.split_first() else {
            return;
        };
        let open = self
            .info_open
            .unwrap_or(rect.width() >= style::INFO_MIN_VIEW);
        let width = if open { style::INFO_WIDTH } else { 0.0 };
        let mut area = rect;
        if bar.right() + INSET > rect.right() - INSET - width.max(style::INFO_CLOSED) {
            area.min.y = bar.bottom();
        }
        let mut toggle = false;
        Self::overlay(ui, area, "info", Align2::RIGHT_TOP, |ui| {
            let margins = style::CARD_MARGIN.sum().x;
            if open {
                ui.set_width(style::INFO_WIDTH.min(area.width() - 2.0 * INSET) - margins);
            }
            ui.horizontal(|ui| {
                style::card_title(ui, Text::InfoTitle.get(lang));
                let (icon, name) = if open {
                    (Icon::Minus, Text::InfoClose)
                } else {
                    (Icon::Plus, Text::InfoOpen)
                };
                let button = |ui: &mut Ui| style::small_button(ui, icon, name.get(lang)).clicked();
                toggle = if open {
                    let end = egui::Layout::right_to_left(egui::Align::Center);
                    ui.with_layout(end, button).inner
                } else {
                    button(ui)
                };
            });
            if !open {
                return;
            }
            ui.add(egui::Label::new(RichText::new(title).strong()).truncate());
            let height = (area.height() * style::INFO_HEIGHT_SHARE).max(style::FONT_HOME);
            egui::ScrollArea::vertical()
                .id_salt("info rows")
                .max_height(height)
                // else the card keeps the height it had with fewer rows
                .min_scrolled_height(height)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = style::INFO_ROW_GAP;
                    ui.spacing_mut().interact_size.y = 0.0;
                    for (label, value) in rows {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(label).small().color(style::MUTED));
                            ui.label(RichText::new(value).small());
                        });
                    }
                });
        });
        if toggle {
            self.info_open = Some(!open);
        }
    }

    /// Bottom left: the isolated segment of the track.
    fn active_card(&self, ui: &Ui, rect: Rect, lang: Lang) {
        let Some((track, i)) = self.track.as_ref().zip(self.selected) else {
            return;
        };
        let Some(s) = track.segments.get(i) else {
            return;
        };
        Self::overlay(ui, rect, "active line", Align2::LEFT_BOTTOM, |ui| {
            style::card_title(ui, Text::ActiveTitle.get(lang));
            ui.label(RichText::new(text::track_name(s.kind, s.number)).strong());
            for line in text::track_facts(lang, s, track::seconds(track.start(), s.t0)) {
                ui.label(RichText::new(line).small());
            }
            if s.edited {
                let mark = RichText::new(Text::Edited.get(lang)).small();
                ui.label(mark.color(style::EDITED));
            }
            let mut lines = edits::processed(track, self.adjust).into_iter();
            if s.kind == TrackKind::Survey && !lines.any(|l| l.0 == i) {
                let mark = RichText::new(Text::NotTaken.get(lang)).small();
                ui.label(mark.color(style::WARN));
            }
        });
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
        let lines = self.line_legend();
        let title = |ui: &mut Ui, name: Text| {
            style::card_title(ui, &name.get(lang).to_uppercase());
        };
        let contents = |ui: &mut Ui| match mode {
            ColorMode::Height => {
                ui.set_width(style::LEGEND_WIDTH);
                title(ui, Text::ColorHeight);
                let z = |v: f32| format!("{:.1} m", info.origin[2] + f64::from(v));
                gradient(ui, &HEIGHT_RAMP, z(info.height.0), z(info.height.1));
            }
            ColorMode::Intensity => {
                ui.set_width(style::LEGEND_WIDTH);
                title(ui, Text::ColorIntensity);
                let (lo, hi) = info.intensity;
                let stops = INTENSITY_GREY.map(|v| [v; 3]);
                gradient(ui, &stops, format!("{lo:.0}"), format!("{hi:.0}"));
            }
            ColorMode::FlightLine => {
                title(ui, Text::ColorLine);
                for (slot, label) in lines.iter().take(LEGEND_LINES) {
                    swatch(ui, *slot, label);
                }
                if lines.len() > LEGEND_LINES {
                    ui.label("...");
                }
            }
            ColorMode::ReturnNumber => {
                title(ui, Text::ColorReturn);
                for n in 1..=info.max_return {
                    swatch(ui, usize::from(n) - 1, &n.to_string());
                }
            }
            ColorMode::Rgb => title(ui, Text::ColorRgb),
        };
        Self::overlay(ui, rect, "legend", Align2::RIGHT_BOTTOM, |ui| {
            egui::ScrollArea::vertical()
                .max_height(height)
                .min_scrolled_height(height)
                .min_scrolled_height(height)
                .show(ui, contents);
        });
    }
}

/// The segment nearest to the pointer, within reach.
fn pick(pieces: &Pieces, at: Pos2) -> Option<usize> {
    pieces
        .iter()
        .enumerate()
        .flat_map(|(i, p)| {
            p.iter()
                .map(move |&(_, line)| (i, overlay::distance(at, line)))
        })
        .filter(|&(_, d)| d <= style::TRACK_PICK)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

/// The share of its segment's time of the piece nearest to `at`.
fn share_at(pieces: &[(f32, [Pos2; 2])], at: Pos2) -> Option<f32> {
    pieces
        .iter()
        .min_by(|a, b| overlay::distance(at, a.1).total_cmp(&overlay::distance(at, b.1)))
        .map(|p| p.0)
}

/// An icon button of the view bar that opens a menu of choices. Its tooltip and accessible name
/// hold the current one.
fn menu_button(ui: &mut Ui, icon: Icon, name: &str, current: &str, add: impl FnOnce(&mut Ui)) {
    let label = format!("{name}: {current}");
    let response = style::view_button(ui, icon, &label, false);
    egui::Popup::menu(&response).show(add);
}

fn color32([r, g, b]: [u8; 3]) -> Color32 {
    Color32::from_rgb(r, g, b)
}

fn gradient(ui: &mut Ui, stops: &[[u8; 3]], low: String, high: String) {
    let size = vec2(ui.available_width(), style::GRADIENT_HEIGHT);
    let (bar, _) = ui.allocate_exact_size(size, Sense::hover());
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
    ui.horizontal(|ui| {
        ui.label(RichText::new(low).small());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(high).small());
        });
    });
}

fn swatch(ui: &mut Ui, index: usize, label: &str) {
    ui.horizontal(|ui| {
        let (square, _) = ui.allocate_exact_size(style::SWATCH, Sense::hover());
        let color = color32(CLASS_COLORS[index % CLASS_COLORS.len()]);
        ui.painter().rect_filled(square, 2.0, color);
        ui.label(RichText::new(label).small());
    });
}
