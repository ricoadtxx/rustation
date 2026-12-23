//! The dark theme: every colour, size, spacing and radius of the desktop design.
//! Screens never write their own values. Sizes are logical pixels.

use eframe::egui::{
    self, Color32, CornerRadius, FontId, Margin, Response, RichText, Role, Sense, Shape, Stroke,
    StrokeKind, TextStyle, Theme, Ui, Vec2, WidgetInfo, pos2, vec2,
};

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// 3D viewer background.
pub const VIEW: Color32 = rgb(0x00, 0x00, 0x00);
/// Icon rail, dialog navigation and footer.
pub const SIDEBAR: Color32 = rgb(0x0a, 0x0a, 0x0a);
/// Main background, panels, dialogs.
pub const SURFACE: Color32 = rgb(0x12, 0x12, 0x12);
/// Cards, buttons, inputs.
pub const RAISED: Color32 = rgb(0x1e, 0x1e, 0x1e);
/// Selected row or button.
pub const SELECTED: Color32 = rgb(0x1f, 0x35, 0x57);
/// Separators (decoration only).
pub const BORDER: Color32 = rgb(0x30, 0x30, 0x30);
/// Height of a progress bar.
pub const PROGRESS_HEIGHT: f32 = 8.0;
/// Input and button outlines.
pub const FIELD_BORDER: Color32 = rgb(0x80, 0x80, 0x80);
pub const TEXT: Color32 = rgb(0xed, 0xed, 0xed);
pub const MUTED: Color32 = rgb(0xa8, 0xa8, 0xa8);
/// Primary buttons, progress bar.
pub const ACCENT: Color32 = rgb(0x25, 0x63, 0xeb);
pub const ACCENT_HOVER: Color32 = rgb(0x1d, 0x4e, 0xd8);
/// Links, focus outline, active page.
pub const ACCENT_TEXT: Color32 = rgb(0x8a, 0xb8, 0xff);
pub const ON_ACCENT: Color32 = Color32::WHITE;
pub const OK: Color32 = rgb(0x6e, 0xe7, 0xa0);
pub const WARN: Color32 = rgb(0xfb, 0xcf, 0x5a);
pub const ERROR: Color32 = rgb(0xff, 0x9d, 0x9d);

pub const FONT_BODY: f32 = 12.0;
pub const FONT_SMALL: f32 = 10.7;
pub const FONT_CARD_TITLE: f32 = 13.3;
pub const FONT_SECTION: f32 = 14.7;
pub const FONT_DIALOG: f32 = 16.0;
pub const FONT_PAGE: f32 = 20.0;
pub const FONT_HOME: f32 = 24.0;

pub const RADIUS_BUTTON: u8 = 6;
pub const RADIUS_PANEL: u8 = 8;
pub const RADIUS_CARD: u8 = 10;
pub const RADIUS_PROGRESS_CARD: u8 = 12;
pub const FOCUS_WIDTH: f32 = 2.0;

pub const RAIL_WIDTH: f32 = 56.0;
pub const RAIL_MARGIN: Margin = Margin::symmetric(8, 12);
pub const RAIL_GAP: f32 = 8.0;
pub const RAIL_BUTTON: f32 = 40.0;
pub const RAIL_ICON: f32 = 22.0;
pub const PANEL_WIDTH: f32 = 230.0;
pub const PANEL_MARGIN: Margin = Margin::same(12);
pub const PANEL_GAP: f32 = 8.0;
pub const TIMELINE_HEIGHT: f32 = 150.0;
pub const TIMELINE_MIN_HEIGHT: f32 = 112.0;
/// Largest share of the workspace the timeline can take from the 3D view.
pub const TIMELINE_MAX_SHARE: f32 = 0.5;
pub const TIMELINE_BAR_MIN: f32 = 22.0;
/// Narrowest segment, so a short one can be clicked.
pub const TIMELINE_SEGMENT_MIN: f32 = 8.0;
/// Height of a turn and a transit as a share of the bar; survey lines have all of it.
pub const TIMELINE_TURN_HEIGHT: f32 = 0.6;
pub const TIMELINE_TRANSIT_HEIGHT: f32 = 0.35;
/// Room per time label of the axis.
pub const TIMELINE_TICK_SPACE: f32 = 64.0;
/// Trajectory lines of the 3D view: turns and transits, the active line from its start to its
/// end, and the playhead. The other survey lines have the class colours.
pub const TRACK_OTHER: Color32 = rgb(0x66, 0x66, 0x66);
pub const TRACK_START: Color32 = ACCENT;
pub const TRACK_END: Color32 = ACCENT_TEXT;
pub const PLAYHEAD: Color32 = rgb(0xff, 0x5c, 0x5c);
pub const GRID: Color32 = rgb(0x2a, 0x2a, 0x2a);
pub const TRACK_WIDTH: f32 = 1.5;
/// Share of its colour a survey line keeps that a run would leave out.
pub const TRACK_FAINT: f32 = 0.5;
pub const TRACK_ACTIVE_WIDTH: f32 = 3.0;
/// How near the pointer must be to a line to pick it.
pub const TRACK_PICK: f32 = 8.0;
pub const PLAYHEAD_DOT: f32 = 4.5;
/// Half the width of the playhead's handle on the timeline axis.
pub const PLAYHEAD_HANDLE: f32 = 5.0;
/// Width of the handle at each end of the range of a survey line.
pub const RANGE_HANDLE: f32 = 8.0;
/// Opacity of the region over the range of a line.
pub const RANGE_FILL: f32 = 0.22;
/// Arrow head of the dimension line above the timeline bar.
pub const DIMENSION_ARROW: f32 = 4.0;
/// A dragged end this close to a segment boundary goes there.
pub const RANGE_SNAP: f32 = 8.0;
pub const VIEW_BUTTON: f32 = 28.0;
pub const VIEW_ICON: f32 = 18.0;
/// The minus and plus button of the info card.
pub const SMALL_BUTTON: f32 = 20.0;
pub const SMALL_ICON: f32 = 14.0;
/// Width of the gradient of the colour legend.
pub const LEGEND_WIDTH: f32 = 180.0;
pub const INFO_WIDTH: f32 = 300.0;
/// Room the closed info card takes.
pub const INFO_CLOSED: f32 = 190.0;
/// A narrower view starts with the info card closed.
pub const INFO_MIN_VIEW: f32 = 600.0;
pub const INFO_HEIGHT_SHARE: f32 = 0.6;
pub const INFO_ROW_GAP: f32 = 2.0;
/// Rows of the project tree: height, space between them, indentation per level, icon, the
/// square of the status and "more" icons, and the room left for the floating scroll bar.
pub const TREE_ROW: f32 = 23.0;
pub const TREE_GAP: f32 = 1.0;
pub const TREE_INDENT: f32 = 14.0;
pub const TREE_ICON: f32 = 14.0;
pub const TREE_END: f32 = 20.0;
pub const TREE_SCROLL: f32 = 6.0;
/// A line whose range or kind was changed.
pub const EDITED: Color32 = rgb(0x5e, 0xea, 0xd4);
/// Width of the small cards (removal, output folder, paste paths).
pub const CONFIRM_WIDTH: f32 = 420.0;
/// Lines of a failed run shown under its flight.
pub const ERROR_ROWS: usize = 3;
pub const STRIP_SIZE: Vec2 = vec2(560.0, 700.0);
pub const RESULT_SIZE: Vec2 = vec2(820.0, 720.0);
/// Room for the buttons and the line that says why "Run" is off.
pub const STRIP_FOOTER_HEIGHT: f32 = 72.0;
pub const KPI_WIDTH: f32 = 200.0;
/// Least width of a column of line checkboxes in the strip dialog.
pub const LINE_COLUMN: f32 = 120.0;
pub const STATUS_MARGIN: Margin = Margin::symmetric(8, 2);
pub const TURN: Color32 = rgb(0xd8, 0xd8, 0xd8);
pub const TRANSIT: Color32 = rgb(0x80, 0x80, 0x80);
pub const HOME_MARGIN: Margin = Margin::symmetric(40, 32);
pub const HOME_GAP: f32 = 16.0;
pub const DIALOG_MARGIN: Margin = Margin::symmetric(36, 28);
pub const DIALOG_NAV_WIDTH: f32 = 230.0;
/// Height of the flight list of the colour page before it scrolls.
pub const PLAN_HEIGHT: f32 = 120.0;
pub const WIZARD_SIZE: Vec2 = vec2(1000.0, 620.0);
pub const SETTINGS_SIZE: Vec2 = vec2(1080.0, 640.0);
/// The settings grow with the window: this share of it, up to a size still read at a glance.
pub const SETTINGS_SHARE: f32 = 0.85;
pub const SETTINGS_MAX_SIZE: Vec2 = vec2(1500.0, 960.0);
pub const CARD_MARGIN: Margin = Margin::symmetric(14, 12);
pub const CARD_GAP: f32 = 8.0;
pub const PROGRESS_CARD_WIDTH: f32 = 420.0;
pub const PROGRESS_CARD_MARGIN: Margin = Margin::symmetric(24, 20);
pub const PROGRESS_CARD_GAP: f32 = 10.0;
pub const BUTTON_PADDING: Vec2 = vec2(10.0, 5.0);
pub const PRIMARY_PADDING: Vec2 = vec2(18.0, 6.0);
pub const PROCESS_PADDING: f32 = 10.0;
pub const WINDOW_SIZE: Vec2 = vec2(1400.0, 850.0);
pub const WINDOW_MIN_SIZE: Vec2 = vec2(900.0, 700.0);
pub const HOME_CARD_WIDTH: f32 = 280.0;
pub const HOME_CARD_HEIGHT: f32 = 132.0;
/// The folder tile of a project card, and the icon in it.
pub const CARD_TILE: f32 = 36.0;
/// The "..." button of a project card.
pub const CARD_MENU: Vec2 = vec2(26.0, 20.0);
/// Lines of the reason an unreadable project shows.
pub const CARD_REASON_ROWS: usize = 3;
pub const SEARCH_WIDTH: f32 = 220.0;
pub const EMPTY_ICON: f32 = 48.0;
pub const EMPTY_TOP: f32 = 80.0;
pub const BROWSE_WIDTH: f32 = 66.0;
/// Columns of the SBET wizard: label, field, and the least width of the note beside them.
pub const WIZARD_LABEL_WIDTH: f32 = 160.0;
pub const WIZARD_FIELD_WIDTH: f32 = 260.0;
pub const WIZARD_NOTE_MIN: f32 = 200.0;
/// Room kept for a "Browse..." button in the field column, padding included.
pub const WIZARD_BROWSE_SPACE: f32 = 92.0;
/// Columns of the past flights table; name and projects share what is left.
pub const PAST_CHECK_WIDTH: f32 = 24.0;
pub const PAST_DATE_WIDTH: f32 = 130.0;
pub const PAST_SIZE_WIDTH: f32 = 64.0;
pub const PAST_FLAG_WIDTH: f32 = 40.0;
pub const PAST_NAME_SHARE: f32 = 0.6;
/// Least height of the rows of the past flights table.
pub const PAST_LIST_MIN_HEIGHT: f32 = 200.0;
/// Characters of a label of the "add to project" menu.
pub const MENU_LABEL_CHARS: usize = 60;
pub const NEW_PROJECT_WIDTH: f32 = 520.0;
/// The list of calibration files in the settings, and its share of a narrow dialog.
pub const FILE_PANEL_WIDTH: f32 = 330.0;
pub const FILE_PANEL_SHARE: f32 = 0.35;
/// Between the columns of the table of beams.
pub const TABLE_GAP: f32 = 4.0;
/// Least room between a dialog or the progress card and the window edge.
pub const DIALOG_GAP: f32 = 20.0;
/// Space inside the dialog navigation and footer.
pub const DIALOG_BAR_MARGIN: Margin = Margin::same(12);
pub const DIALOG_FOOTER_HEIGHT: f32 = 52.0;
pub const NOTICE_HEIGHT: f32 = 120.0;
pub const IMPORT_ROWS: usize = 2;
pub const GRADIENT_HEIGHT: f32 = 10.0;
pub const SWATCH: Vec2 = vec2(10.0, 10.0);
/// Dims what is behind a dialog or the progress card.
pub const BACKDROP: Color32 = Color32::from_black_alpha(190);
/// Under menus, tooltips and windows.
pub const SHADOW: Color32 = Color32::from_black_alpha(200);

/// Black or white, whichever reads better on `fill`.
pub fn text_on(fill: Color32) -> Color32 {
    let [r, g, b, _] = egui::Rgba::from(fill).to_array();
    // Relative luminance; above this black has the higher WCAG contrast.
    if 0.2126 * r + 0.7152 * g + 0.0722 * b > 0.179 {
        Color32::BLACK
    } else {
        Color32::WHITE
    }
}

pub fn focus_stroke() -> Stroke {
    Stroke::new(FOCUS_WIDTH, ACCENT_TEXT)
}

/// Sets the dark theme. There is no light theme.
pub fn apply(ctx: &egui::Context) {
    ctx.set_theme(Theme::Dark);
    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (TextStyle::Body, FontId::proportional(FONT_BODY)),
            (TextStyle::Button, FontId::proportional(FONT_BODY)),
            (TextStyle::Monospace, FontId::monospace(FONT_BODY)),
            (TextStyle::Small, FontId::proportional(FONT_SMALL)),
            (TextStyle::Heading, FontId::proportional(FONT_PAGE)),
        ]
        .into();
        style.spacing.button_padding = BUTTON_PADDING;
        style.spacing.item_spacing = Vec2::splat(PANEL_GAP);

        let v = &mut style.visuals;
        v.panel_fill = SURFACE;
        v.window_fill = SURFACE;
        v.window_stroke = Stroke::new(1.0, BORDER);
        v.window_corner_radius = CornerRadius::same(RADIUS_CARD);
        v.menu_corner_radius = CornerRadius::same(RADIUS_PANEL);
        // black surfaces are close to each other: what floats has its outline and a shadow
        v.popup_shadow.color = SHADOW;
        v.window_shadow.color = SHADOW;
        v.extreme_bg_color = SIDEBAR;
        v.faint_bg_color = SIDEBAR;
        v.text_edit_bg_color = Some(RAISED);
        v.weak_text_color = Some(MUTED);
        v.hyperlink_color = ACCENT_TEXT;
        v.warn_fg_color = WARN;
        v.error_fg_color = ERROR;
        v.selection.bg_fill = SELECTED;
        // Also the outline of a focused text field.
        v.selection.stroke = focus_stroke();
        // Without it a focused collapsing header has no outline.
        v.collapsing_header_frame = true;

        let w = &mut v.widgets;
        for (state, outline) in [
            (&mut w.noninteractive, Stroke::new(1.0, BORDER)),
            (&mut w.inactive, Stroke::new(1.0, FIELD_BORDER)),
            (&mut w.hovered, Stroke::new(1.0, ACCENT_TEXT)),
            // egui uses `active` for the widget with keyboard focus.
            (&mut w.active, focus_stroke()),
            (&mut w.open, Stroke::new(1.0, FIELD_BORDER)),
        ] {
            state.bg_fill = RAISED;
            state.weak_bg_fill = RAISED;
            state.bg_stroke = outline;
            state.fg_stroke.color = TEXT;
            state.corner_radius = CornerRadius::same(RADIUS_BUTTON);
            state.expansion = 0.0;
        }
        w.noninteractive.bg_fill = SURFACE;
        w.noninteractive.weak_bg_fill = SURFACE;
    });
}

fn accent_button(ui: &mut Ui, button: egui::Button<'_>) -> Response {
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.weak_bg_fill = ACCENT;
        w.hovered.weak_bg_fill = ACCENT_HOVER;
        w.active.weak_bg_fill = ACCENT;
        w.inactive.bg_stroke = Stroke::NONE;
        w.hovered.bg_stroke = Stroke::NONE;
        for state in [&mut w.inactive, &mut w.hovered, &mut w.active] {
            state.fg_stroke.color = ON_ACCENT;
        }
        ui.add(button)
    })
    .inner
}

/// The one primary button of a screen.
pub fn primary_button(ui: &mut Ui, label: &str) -> Response {
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = PRIMARY_PADDING;
        accent_button(ui, egui::Button::new(label))
    })
    .inner
}

/// The full-width "process" button at the bottom of the project panel.
pub fn process_button(ui: &mut Ui, label: &str) -> Response {
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = Vec2::splat(PROCESS_PADDING);
        let button =
            egui::Button::new(RichText::new(label).size(FONT_SECTION)).corner_radius(RADIUS_PANEL);
        ui.vertical_centered_justified(|ui| accent_button(ui, button))
            .inner
    })
    .inner
}

/// A destructive action.
pub fn danger_button(ui: &mut Ui, label: &str) -> Response {
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.bg_stroke = Stroke::new(1.0, ERROR);
        w.hovered.bg_stroke = Stroke::new(1.0, ERROR);
        for state in [&mut w.inactive, &mut w.hovered, &mut w.active] {
            state.fg_stroke.color = ERROR;
        }
        ui.button(label)
    })
    .inner
}

/// Left and right end, as shares of the width, of the part that slides through a bar without a
/// known progress, `time` in seconds. It enters at the left and leaves at the right.
fn sweep(time: f64) -> (f32, f32) {
    const PART: f64 = 0.3;
    const PERIOD_S: f64 = 1.6;
    let left = (time / PERIOD_S).rem_euclid(1.0) * (1.0 + PART) - PART;
    (left.max(0.0) as f32, (left + PART).min(1.0) as f32)
}

/// A thin progress bar with its state below it: the percentage, or `working` while the bar slides
/// because the progress (0 to 100) is not known.
pub fn progress(ui: &mut Ui, percent: Option<f32>, working: &str) {
    let size = vec2(ui.available_width(), PROGRESS_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| {
        let mut info = WidgetInfo::labeled(Role::ProgressIndicator, true, working);
        info.value = percent.map(|p| f64::from(p.floor()));
        info
    });
    let (from, to) = match percent {
        Some(p) => (0.0, (p / 100.0).clamp(0.0, 1.0)),
        None => {
            ui.request_repaint();
            sweep(ui.input(|i| i.time))
        }
    };
    let part = egui::Rect::from_x_y_ranges(
        rect.left() + from * rect.width()..=rect.left() + to * rect.width(),
        rect.y_range(),
    );
    let radius = PROGRESS_HEIGHT / 2.0;
    ui.painter().rect_filled(rect, radius, BORDER);
    ui.painter().rect_filled(part, radius, ACCENT);
    match percent {
        Some(p) => ui.label(format!("{p:.0}%")),
        None => ui.label(working),
    };
}

/// The frame of a dialog or of the progress card.
pub fn dialog_frame(radius: u8, margin: Margin) -> egui::Frame {
    egui::Frame::new()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(radius)
        .inner_margin(margin)
}

/// A card: raised background with the card margin and radius.
pub fn card() -> egui::Frame {
    egui::Frame::new()
        .fill(RAISED)
        .stroke(Stroke::new(1.0, BORDER))
        .inner_margin(CARD_MARGIN)
        .corner_radius(RADIUS_CARD)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Home,
    Import,
    Trajectory,
    Strips,
    Palette,
    Gear,
    Folder,
    TopView,
    Perspective,
    Fit,
    Grid,
    Export,
    PointSize,
    More,
    ChevronRight,
    ChevronDown,
    Refresh,
    Undo,
    Report,
    Chart,
    Plus,
    Minus,
    NotStarted,
    Running,
    Done,
    Failed,
    Cancelled,
    Interrupted,
    Line,
    Snap,
    Satellite,
}

/// Draws `icon` to fill the square `area`.
pub fn paint_icon(ui: &Ui, icon: Icon, area: egui::Rect, color: Color32) {
    ui.painter().extend(icon_shapes(icon, area, color));
}

/// An icon button of the rail. `name` is both the tooltip and the screen reader name.
pub fn rail_button(ui: &mut Ui, icon: Icon, name: &str, active: bool) -> Response {
    icon_button(ui, icon, name, active, RAIL_BUTTON, RAIL_ICON)
}

/// The small icon button of a card title.
pub fn small_button(ui: &mut Ui, icon: Icon, name: &str) -> Response {
    icon_button(ui, icon, name, false, SMALL_BUTTON, SMALL_ICON)
}

/// The small muted title of a card over the view.
pub fn card_title(ui: &mut Ui, title: &str) -> Response {
    ui.label(RichText::new(title).small().color(MUTED))
}

/// The smaller icon button of the view bar.
pub fn view_button(ui: &mut Ui, icon: Icon, name: &str, active: bool) -> Response {
    icon_button(ui, icon, name, active, VIEW_BUTTON, VIEW_ICON)
}

fn icon_button(
    ui: &mut Ui,
    icon: Icon,
    name: &str,
    active: bool,
    side: f32,
    drawing: f32,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(side), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Button, ui.is_enabled(), active, name));
    let fill = if active {
        SELECTED
    } else if response.hovered() {
        RAISED
    } else {
        Color32::TRANSPARENT
    };
    let focus = if response.has_focus() {
        focus_stroke()
    } else {
        Stroke::NONE
    };
    ui.painter()
        .rect(rect, RADIUS_BUTTON, fill, focus, StrokeKind::Inside);
    let area = egui::Rect::from_center_size(rect.center(), Vec2::splat(drawing));
    let color = if active { ACCENT_TEXT } else { TEXT };
    ui.painter().extend(icon_shapes(icon, area, color));
    response.on_hover_text(name).on_disabled_hover_text(name)
}

/// Line drawings on a 22 x 22 grid.
fn icon_shapes(icon: Icon, area: egui::Rect, color: Color32) -> Vec<Shape> {
    let stroke = Stroke::new(1.6, color);
    let at = |x: f32, y: f32| area.min + vec2(x, y) * (area.width() / 22.0);
    let line = |points: &[(f32, f32)]| {
        Shape::line(points.iter().map(|&(x, y)| at(x, y)).collect(), stroke)
    };
    let dot = |x, y, r| Shape::circle_stroke(at(x, y), r, stroke);
    let full = |x, y, r: f32| Shape::circle_filled(at(x, y), r * area.width() / 22.0, color);
    match icon {
        Icon::PointSize => vec![
            full(4.0, 17.0, 1.8),
            full(9.5, 12.0, 2.8),
            full(16.0, 6.0, 4.0),
        ],
        Icon::More => vec![
            full(11.0, 4.0, 2.0),
            full(11.0, 11.0, 2.0),
            full(11.0, 18.0, 2.0),
        ],
        Icon::ChevronRight => vec![line(&[(8.0, 5.0), (14.0, 11.0), (8.0, 17.0)])],
        Icon::ChevronDown => vec![line(&[(5.0, 8.0), (11.0, 14.0), (17.0, 8.0)])],
        // three quarters of a circle, clockwise, with its arrow head
        Icon::Refresh => vec![
            line(&[
                (17.9, 7.0),
                (15.7, 4.6),
                (12.4, 3.1),
                (8.8, 3.3),
                (5.7, 5.0),
                (3.6, 7.9),
                (3.0, 11.0),
                (3.6, 14.1),
                (5.7, 17.0),
                (8.8, 18.7),
                (12.4, 18.9),
                (15.7, 17.4),
                (17.9, 15.0),
            ]),
            line(&[(18.5, 2.5), (18.2, 7.4), (13.3, 7.6)]),
        ],
        Icon::Undo => vec![
            line(&[(8.0, 3.0), (4.0, 8.0), (8.0, 13.0)]),
            line(&[
                (4.0, 8.0),
                (14.0, 8.0),
                (17.5, 10.0),
                (19.0, 13.5),
                (17.5, 17.0),
                (14.0, 19.0),
                (8.0, 19.0),
            ]),
        ],
        Icon::Report => vec![
            line(&[
                (4.0, 2.0),
                (18.0, 2.0),
                (18.0, 20.0),
                (4.0, 20.0),
                (4.0, 2.0),
            ]),
            line(&[(7.5, 7.0), (14.5, 7.0)]),
            line(&[(7.5, 11.0), (14.5, 11.0)]),
            line(&[(7.5, 15.0), (12.0, 15.0)]),
        ],
        Icon::Chart => vec![
            line(&[(3.0, 3.0), (3.0, 19.0), (20.0, 19.0)]),
            line(&[(7.5, 19.0), (7.5, 12.0)]),
            line(&[(12.0, 19.0), (12.0, 6.0)]),
            line(&[(16.5, 19.0), (16.5, 10.0)]),
        ],
        Icon::Line => vec![line(&[(4.0, 18.0), (18.0, 4.0)])],
        // a magnet
        Icon::Snap => vec![
            line(&[
                (4.0, 3.0),
                (4.0, 12.0),
                (6.0, 17.0),
                (11.0, 19.0),
                (16.0, 17.0),
                (18.0, 12.0),
                (18.0, 3.0),
                (14.0, 3.0),
                (14.0, 12.0),
                (13.0, 14.0),
                (11.0, 15.0),
                (9.0, 14.0),
                (8.0, 12.0),
                (8.0, 3.0),
                (4.0, 3.0),
            ]),
            line(&[(4.0, 7.0), (8.0, 7.0)]),
            line(&[(14.0, 7.0), (18.0, 7.0)]),
        ],
        Icon::Plus => vec![
            line(&[(4.0, 11.0), (18.0, 11.0)]),
            line(&[(11.0, 4.0), (11.0, 18.0)]),
        ],
        Icon::Minus => vec![line(&[(4.0, 11.0), (18.0, 11.0)])],
        Icon::NotStarted => vec![dot(11.0, 11.0, 7.0 * area.width() / 22.0)],
        Icon::Running => vec![
            dot(11.0, 11.0, 8.5 * area.width() / 22.0),
            Shape::convex_polygon(
                vec![at(8.5, 6.5), at(16.0, 11.0), at(8.5, 15.5)],
                color,
                Stroke::NONE,
            ),
        ],
        Icon::Done => vec![line(&[(3.0, 11.5), (8.5, 17.0), (19.0, 6.0)])],
        Icon::Failed => vec![
            line(&[(5.0, 5.0), (17.0, 17.0)]),
            line(&[(17.0, 5.0), (5.0, 17.0)]),
        ],
        Icon::Cancelled => vec![
            dot(11.0, 11.0, 8.5 * area.width() / 22.0),
            line(&[(6.5, 11.0), (15.5, 11.0)]),
        ],
        Icon::Interrupted => vec![
            line(&[(11.0, 2.0), (21.0, 19.0), (1.0, 19.0), (11.0, 2.0)]),
            line(&[(11.0, 8.0), (11.0, 13.0)]),
            full(11.0, 16.0, 1.3),
        ],
        Icon::Folder => vec![line(&[
            (2.0, 7.0),
            (2.0, 4.0),
            (9.0, 4.0),
            (11.0, 7.0),
            (20.0, 7.0),
            (20.0, 19.0),
            (2.0, 19.0),
            (2.0, 7.0),
        ])],
        // a square seen from above, with its centre
        Icon::TopView => vec![
            line(&[
                (4.0, 4.0),
                (18.0, 4.0),
                (18.0, 18.0),
                (4.0, 18.0),
                (4.0, 4.0),
            ]),
            dot(11.0, 11.0, 2.0),
        ],
        Icon::Perspective => vec![
            line(&[
                (3.0, 8.0),
                (13.0, 8.0),
                (13.0, 19.0),
                (3.0, 19.0),
                (3.0, 8.0),
            ]),
            line(&[(3.0, 8.0), (9.0, 3.0), (19.0, 3.0), (13.0, 8.0)]),
            line(&[(19.0, 3.0), (19.0, 14.0), (13.0, 19.0)]),
        ],
        Icon::Fit => vec![
            line(&[(3.0, 8.0), (3.0, 3.0), (8.0, 3.0)]),
            line(&[(14.0, 3.0), (19.0, 3.0), (19.0, 8.0)]),
            line(&[(19.0, 14.0), (19.0, 19.0), (14.0, 19.0)]),
            line(&[(8.0, 19.0), (3.0, 19.0), (3.0, 14.0)]),
        ],
        Icon::Grid => vec![
            line(&[(3.0, 8.0), (19.0, 8.0)]),
            line(&[(3.0, 14.0), (19.0, 14.0)]),
            line(&[(8.0, 3.0), (8.0, 19.0)]),
            line(&[(14.0, 3.0), (14.0, 19.0)]),
        ],
        Icon::Home => vec![
            line(&[(2.0, 11.0), (11.0, 3.0), (20.0, 11.0)]),
            line(&[(5.0, 9.0), (5.0, 19.0), (17.0, 19.0), (17.0, 9.0)]),
        ],
        Icon::Import => vec![
            line(&[
                (2.0, 7.0),
                (2.0, 4.0),
                (9.0, 4.0),
                (11.0, 7.0),
                (20.0, 7.0),
                (20.0, 19.0),
                (2.0, 19.0),
                (2.0, 7.0),
            ]),
            line(&[(11.0, 9.0), (11.0, 16.0)]),
            line(&[(8.0, 13.0), (11.0, 16.0), (14.0, 13.0)]),
        ],
        // an arrow leaving a tray
        Icon::Export => vec![
            line(&[(3.0, 13.0), (3.0, 19.0), (19.0, 19.0), (19.0, 13.0)]),
            line(&[(11.0, 14.0), (11.0, 3.0)]),
            line(&[(7.0, 7.0), (11.0, 3.0), (15.0, 7.0)]),
        ],
        // a satellite: its body and two panels, and the signal below
        Icon::Satellite => vec![
            line(&[
                (8.5, 8.0),
                (11.0, 5.5),
                (15.5, 10.0),
                (13.0, 12.5),
                (8.5, 8.0),
            ]),
            line(&[(9.0, 7.5), (5.5, 4.0), (2.5, 7.0), (6.0, 10.5), (8.5, 8.0)]),
            line(&[
                (15.0, 10.5),
                (19.5, 15.0),
                (16.5, 18.0),
                (13.0, 14.5),
                (13.0, 12.5),
            ]),
            line(&[(3.0, 14.5), (4.5, 17.5), (7.5, 19.0)]),
            line(&[(6.0, 13.5), (6.8, 15.2), (8.5, 16.0)]),
        ],
        Icon::Trajectory => vec![
            line(&[(5.0, 17.0), (9.0, 8.0), (13.0, 14.0), (17.0, 5.0)]),
            dot(4.0, 18.0, 2.0),
            dot(18.0, 4.0, 2.0),
        ],
        Icon::Strips => vec![
            line(&[(4.0, 3.0), (4.0, 19.0)]),
            line(&[(11.0, 3.0), (11.0, 19.0)]),
            line(&[(18.0, 3.0), (18.0, 19.0)]),
            line(&[(4.0, 8.0), (11.0, 8.0)]),
            line(&[(11.0, 14.0), (18.0, 14.0)]),
        ],
        Icon::Palette => vec![
            dot(11.0, 11.0, 9.0),
            dot(7.5, 8.5, 1.3),
            dot(13.5, 7.5, 1.3),
            dot(15.0, 13.0, 1.3),
        ],
        Icon::Gear => {
            let c = pos2(11.0, 11.0);
            let mut shapes = vec![dot(c.x, c.y, 5.5), dot(c.x, c.y, 2.0)];
            for i in 0..8 {
                let (s, co) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
                shapes.push(line(&[
                    (c.x + 5.5 * co, c.y + 5.5 * s),
                    (c.x + 9.0 * co, c.y + 9.0 * s),
                ]));
            }
            shapes
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WCAG 2 relative luminance.
    fn luminance(c: Color32) -> f64 {
        let lin = |v: u8| {
            let v = f64::from(v) / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
    }

    fn contrast(a: Color32, b: Color32) -> f64 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn the_sliding_part_stays_inside_and_moves() {
        let parts: Vec<_> = (0..200).map(|i| sweep(f64::from(i) * 0.05)).collect();
        assert!(
            parts
                .iter()
                .all(|(a, b)| (0.0..=1.0).contains(a) && a <= b && *b <= 1.0)
        );
        assert!(parts.iter().any(|p| p.1 < 0.2) && parts.iter().any(|p| p.0 > 0.8));
    }

    #[test]
    fn text_contrast_is_at_least_wcag_aa() {
        for bg in [VIEW, SIDEBAR, SURFACE, RAISED, SELECTED] {
            for fg in [TEXT, MUTED, EDITED] {
                assert!(contrast(fg, bg) >= 4.5, "{fg:?} on {bg:?}");
            }
        }
        for bg in [SURFACE, RAISED] {
            assert!(contrast(FIELD_BORDER, bg) >= 3.0, "{bg:?}");
        }
        assert!(contrast(ON_ACCENT, ACCENT) >= 4.5);
        // the figures of docs/design/gui.md
        for (name, fg, bg) in [
            ("muted/selected", MUTED, SELECTED),
            ("muted/raised", MUTED, RAISED),
            ("text/selected", TEXT, SELECTED),
            ("field/raised", FIELD_BORDER, RAISED),
            ("field/surface", FIELD_BORDER, SURFACE),
            ("white/accent", ON_ACCENT, ACCENT),
        ] {
            println!("{name} {:.2}", contrast(fg, bg));
        }
        assert!((contrast(Color32::WHITE, Color32::BLACK) - 21.0).abs() < 1e-9);
    }

    #[test]
    fn text_on_any_fill_is_readable() {
        for v in 0..=255u8 {
            for c in [
                Color32::from_gray(v),
                rgb(v, 0, 0),
                rgb(0, v, 0),
                rgb(0, 0, v),
            ] {
                assert!(contrast(text_on(c), c) >= 4.5, "{c:?}");
            }
        }
        // turns and transits stand out from the panel
        assert!(contrast(TURN, SURFACE) >= 3.0 && contrast(TRANSIT, SURFACE) >= 3.0);
    }

    #[test]
    fn apply_sets_the_documented_sizes() {
        let ctx = egui::Context::default();
        apply(&ctx);
        let style = ctx.global_style();
        assert_eq!(style.text_styles[&TextStyle::Body].size, FONT_BODY);
        assert_eq!(style.visuals.widgets.active.bg_stroke, focus_stroke());
        assert!(style.visuals.dark_mode);
    }
}
