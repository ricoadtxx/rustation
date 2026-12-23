//! A small PDF 1.4 writer for the `sbet` and strip adjustment reports: A4 portrait, Helvetica and Helvetica-Bold
//! (WinAnsi), filled and stroked shapes, wrapped text, zebra tables, line charts, pie charts and
//! track pictures, with page breaks. No creation date and no random ID: the same input gives the same bytes.
//!
//! All drawing coordinates are in points from the top left corner of the page.

pub const PAGE_W: f64 = 595.28;
pub const PAGE_H: f64 = 841.89;
pub const MARGIN: f64 = 50.0;
pub const TEXT_W: f64 = PAGE_W - 2.0 * MARGIN;
/// Lowest baseline of the body; the footer sits below it.
const BOTTOM: f64 = PAGE_H - MARGIN - 14.0;
const SIZE: f64 = 8.0;
const LEADING: f64 = 11.0;
const PAD: f64 = 3.0;
/// Space between two columns of tables.
const GUTTER: f64 = 15.0;

pub type Rgb = [f64; 3];
/// A PDF dash pattern (array and phase).
pub type Dash = &'static str;
pub const SOLID: Dash = "[] 0";
pub const DASHED: Dash = "[4 2] 0";
pub const DOTTED: Dash = "[1 2] 0";
pub const BLACK: Rgb = [0.0; 3];
pub const WHITE: Rgb = [1.0; 3];
pub const GREY: Rgb = [0.45, 0.47, 0.49];
pub const TEAL: Rgb = [0.03, 0.31, 0.35];
pub const ACCENT: Rgb = [0.91, 0.58, 0.12];
pub const SLATE: Rgb = [0.27, 0.35, 0.45];
pub const GOOD: Rgb = [0.13, 0.55, 0.33];
pub const WARN: Rgb = [0.87, 0.55, 0.05];
const LIGHT: Rgb = [0.90, 0.90, 0.90];
pub const ZEBRA: Rgb = [0.945, 0.95, 0.955];
/// Behind the highlighted columns of a grouped table (light accent).
const SHADE: Rgb = [0.99, 0.93, 0.82];
/// A table cell that starts with one of these is drawn as a green or an amber status pill.
pub const PILL_GOOD: char = '\u{1}';
pub const PILL_WARN: char = '\u{2}';

/// Advance widths of the characters 32..=126, thousandths of the size (Adobe core font metrics).
#[rustfmt::skip]
const HELVETICA: [u16; 95] = [
    278,278,355,556,556,889,667,191,333,333,389,584,278,333,278,278,
    556,556,556,556,556,556,556,556,556,556,278,278,584,584,584,556,
    1015,667,667,722,722,667,611,778,722,278,500,667,556,833,722,778,
    667,778,722,667,611,722,667,944,667,667,611,278,278,278,469,556,
    333,556,556,500,556,556,278,556,556,222,222,500,222,833,556,556,
    556,556,333,500,278,556,500,722,500,500,500,334,260,334,584,
];
#[rustfmt::skip]
const HELVETICA_BOLD: [u16; 95] = [
    278,333,474,556,556,889,722,238,333,333,389,584,278,333,278,278,
    556,556,556,556,556,556,556,556,556,556,333,333,584,584,584,611,
    975,722,722,722,722,667,611,778,722,278,556,722,611,833,722,778,
    667,778,722,667,611,722,667,944,667,667,611,333,278,333,584,556,
    333,556,611,556,611,556,333,611,611,278,278,556,278,889,611,611,
    611,611,389,556,333,611,556,778,556,556,500,389,280,389,584,
];

fn advance(c: char, bold: bool) -> u16 {
    let table = if bold { &HELVETICA_BOLD } else { &HELVETICA };
    match c {
        '°' => 400,
        '±' => 584,
        _ => (c as usize)
            .checked_sub(32)
            .and_then(|i| table.get(i))
            .copied()
            .unwrap_or(556),
    }
}

/// Width of `s` in points.
pub fn width(s: &str, size: f64, bold: bool) -> f64 {
    let units: u32 = s.chars().map(|c| u32::from(advance(c, bold))).sum();
    f64::from(units) * size / 1000.0
}

/// The body of a PDF string: `( ) \` escaped, Latin-1 as octal, everything else `?`.
fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '(' | ')' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            ' '..='~' => out.push(c),
            '\u{a0}'..='\u{ff}' => out.push_str(&format!("\\{:03o}", c as u32)),
            _ => out.push('?'),
        }
    }
    out
}

/// Words onto lines no wider than `max`; a word wider than a line is cut.
pub fn wrap(s: &str, size: f64, bold: bool, max: f64) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in s.split_whitespace() {
        let joined = if line.is_empty() {
            word.to_string()
        } else {
            format!("{line} {word}")
        };
        if width(&joined, size, bold) <= max {
            line = joined;
            continue;
        }
        if !line.is_empty() {
            lines.push(std::mem::take(&mut line));
        }
        for c in word.chars() {
            line.push(c);
            if width(&line, size, bold) > max && line.chars().count() > 1 {
                line.pop();
                lines.push(std::mem::replace(&mut line, c.to_string()));
            }
        }
    }
    lines.push(line);
    lines
}

/// One curve of a chart; a line is broken between segments.
pub struct Curve<'a> {
    pub name: &'a str,
    pub color: Rgb,
    pub dash: Dash,
    pub segments: Vec<Vec<(f64, f64)>>,
}

pub struct Chart<'a> {
    pub title: &'a str,
    pub y_label: &'a str,
    pub curves: Vec<Curve<'a>>,
    /// The whole height, a legend below the graph included.
    pub height: f64,
    /// The legend wraps below the graph, with line swatches, instead of sitting beside the title.
    pub legend_below: bool,
}

/// One line of a track picture, in metres (east, north).
pub struct Track {
    pub points: Vec<(f64, f64)>,
    pub color: Rgb,
    pub width: f64,
}

/// A table without borders: zebra rows, the first column bold, every cell centred.
pub struct Table {
    /// Small bold capitals above the table; empty for none.
    pub caption: &'static str,
    /// Bold header row; empty for none.
    pub head: Vec<&'static str>,
    pub rows: Vec<Vec<String>>,
    /// Shares of the table width.
    pub widths: Vec<f64>,
}

impl Table {
    /// Key and value rows.
    pub fn pairs(caption: &'static str, rows: Vec<(&str, String)>) -> Self {
        Self {
            caption,
            head: Vec::new(),
            rows: rows
                .into_iter()
                .map(|(k, v)| vec![k.to_string(), v])
                .collect(),
            widths: vec![1.0, 1.0],
        }
    }

    fn columns(&self, w: f64) -> Vec<f64> {
        let total: f64 = self.widths.iter().sum();
        self.widths.iter().map(|v| v / total * w).collect()
    }

    fn height(&self, w: f64) -> f64 {
        let w = self.columns(w);
        let head = (!self.head.is_empty()).then(|| row_height(&self.head, &w, true));
        let rows = self.rows.iter().map(|r| {
            let cells: Vec<&str> = r.iter().map(String::as_str).collect();
            row_height(&cells, &w, false)
        });
        let caption = if self.caption.is_empty() { 0.0 } else { 14.0 };
        caption + head.unwrap_or(0.0) + rows.sum::<f64>() + 10.0
    }
}

fn row_height(cells: &[&str], widths: &[f64], head: bool) -> f64 {
    let lines = cells
        .iter()
        .zip(widths)
        .enumerate()
        .map(|(k, (c, w))| wrap(c, SIZE, head || k == 0, w - 2.0 * PAD).len())
        .max()
        .unwrap_or(1);
    lines as f64 * LEADING + 4.0
}

/// Start and end angle of each count, clockwise from the top, radians; none without any count.
pub fn slices(counts: &[usize]) -> Vec<(f64, f64)> {
    let total: usize = counts.iter().sum();
    if total == 0 {
        return Vec::new();
    }
    let angle = |n: usize| std::f64::consts::TAU * n as f64 / total as f64;
    counts
        .iter()
        .scan(0usize, |sum, &n| {
            let from = angle(*sum);
            *sum += n;
            Some((from, angle(*sum)))
        })
        .collect()
}

/// Round tick positions covering `lo..hi` (about `n` of them) and the decimals of their labels.
pub fn ticks(lo: f64, hi: f64, n: f64) -> (Vec<f64>, usize) {
    let (lo, hi) = if hi - lo > lo.abs().max(hi.abs()) * 1e-9 && hi - lo > 1e-12 {
        (lo, hi)
    } else {
        let half = (lo.abs() * 0.1).max(0.5);
        (lo - half, lo + half)
    };
    let raw = (hi - lo) / n;
    let unit = 10f64.powf(raw.log10().floor());
    let step = unit
        * [1.0, 2.0, 5.0, 10.0]
            .into_iter()
            .find(|m| m * unit >= raw)
            .unwrap_or(10.0);
    let first = (lo / step).floor();
    let count = ((hi / step).ceil() - first).clamp(1.0, 50.0) as u32;
    let out = (0..=count).map(|k| (first + f64::from(k)) * step).collect();
    let decimals = (-step.log10().floor()).clamp(0.0, 9.0) as usize;
    (out, decimals)
}

/// Width of the legend of these items.
pub fn legend_width(items: &[(Rgb, &str)]) -> f64 {
    let sum: f64 = items.iter().map(|i| 9.0 + width(i.1, SIZE, false)).sum();
    sum + 12.0 * items.len().saturating_sub(1) as f64
}

/// Swatch and name of a legend entry below a graph.
fn entry_width(name: &str) -> f64 {
    12.0 + width(name, SIZE, false)
}

/// The names onto lines no wider than `max`: how many go on each line.
pub fn legend_lines(names: &[&str], max: f64) -> Vec<usize> {
    let mut lines: Vec<usize> = Vec::new();
    let mut used = 0.0;
    for name in names {
        let w = entry_width(name);
        match lines.last_mut() {
            Some(n) if used + 10.0 + w <= max => {
                *n += 1;
                used += 10.0 + w;
            }
            _ => {
                lines.push(1);
                used = w;
            }
        }
    }
    lines
}

pub struct Pdf {
    title: String,
    /// Content stream of each page.
    pages: Vec<String>,
    /// Top of the free space on the last page.
    y: f64,
}

impl Pdf {
    pub fn new(title: &str) -> Self {
        Self {
            title: title.to_string(),
            pages: vec![String::new()],
            y: MARGIN,
        }
    }

    pub fn new_page(&mut self) {
        self.pages.push(String::new());
        self.y = MARGIN;
    }

    /// Starts a new page unless `height` still fits (or the page is empty).
    pub fn ensure(&mut self, height: f64) {
        if self.y + height > BOTTOM && self.y > MARGIN {
            self.new_page();
        }
    }

    fn op(&mut self, s: std::fmt::Arguments<'_>) {
        if let Some(page) = self.pages.last_mut() {
            let _ = std::fmt::Write::write_fmt(page, s);
            page.push('\n');
        }
    }

    pub fn text(&mut self, x: f64, y: f64, size: f64, bold: bool, c: Rgb, s: &str) {
        let font = if bold { "F2" } else { "F1" };
        let [r, g, b] = c;
        self.op(format_args!(
            "BT /{font} {size:.1} Tf {r:.3} {g:.3} {b:.3} rg {x:.2} {:.2} Td ({}) Tj ET",
            PAGE_H - y,
            escape(s)
        ));
    }

    fn text_right(&mut self, x: f64, y: f64, size: f64, bold: bool, c: Rgb, s: &str) {
        self.text(x - width(s, size, bold), y, size, bold, c, s);
    }

    pub fn text_centre(&mut self, x: f64, y: f64, size: f64, bold: bool, c: Rgb, s: &str) {
        self.text(x - width(s, size, bold) / 2.0, y, size, bold, c, s);
    }

    /// Text reading upwards, centred on `y`.
    fn text_up(&mut self, x: f64, y: f64, size: f64, s: &str) {
        self.op(format_args!(
            "BT /F1 {size:.1} Tf 0 0 0 rg 0 1 -1 0 {x:.2} {:.2} Tm ({}) Tj ET",
            PAGE_H - y - width(s, size, false) / 2.0,
            escape(s)
        ));
    }

    pub fn rect(&mut self, x: f64, y: f64, w: f64, h: f64, fill: Rgb) {
        let [r, g, b] = fill;
        self.op(format_args!(
            "{r:.3} {g:.3} {b:.3} rg {x:.2} {:.2} {w:.2} {h:.2} re f",
            PAGE_H - y - h
        ));
    }

    fn frame(&mut self, x: f64, y: f64, w: f64, h: f64, c: Rgb) {
        let [r, g, b] = c;
        self.op(format_args!(
            "{r:.3} {g:.3} {b:.3} RG 0.5 w {x:.2} {:.2} {w:.2} {h:.2} re S",
            PAGE_H - y - h
        ));
    }

    fn round_rect(&mut self, x: f64, y: f64, w: f64, h: f64, radius: f64, fill: Rgb) {
        let [r, g, b] = fill;
        let (l, rt, bt, tp) = (x, x + w, PAGE_H - y - h, PAGE_H - y);
        let c = radius * (1.0 - 0.5523);
        self.op(format_args!(
            "{r:.3} {g:.3} {b:.3} rg {:.2} {bt:.2} m {:.2} {bt:.2} l {:.2} {bt:.2} {rt:.2} {:.2} {rt:.2} {:.2} c {rt:.2} {:.2} l {rt:.2} {:.2} {:.2} {tp:.2} {:.2} {tp:.2} c {:.2} {tp:.2} l {:.2} {tp:.2} {l:.2} {:.2} {l:.2} {:.2} c {l:.2} {:.2} l {l:.2} {:.2} {:.2} {bt:.2} {:.2} {bt:.2} c f",
            l + radius,
            rt - radius,
            rt - c,
            bt + c,
            bt + radius,
            tp - radius,
            tp - c,
            rt - c,
            rt - radius,
            l + radius,
            l + c,
            tp - c,
            tp - radius,
            bt + radius,
            bt + c,
            l + c,
            l + radius,
        ));
    }

    /// A status pill centred on `x`, `y` its top; 13 points high.
    pub fn pill(&mut self, x: f64, y: f64, fill: Rgb, label: &str) {
        let w = width(label, SIZE, true) + 16.0;
        self.round_rect(x - w / 2.0, y, w, 13.0, 6.5, fill);
        self.text_centre(x, y + 9.3, SIZE, true, WHITE, label);
    }

    /// A wedge of a circle from angle `a0` to `a1` (clockwise from the top), as Bezier arcs of at
    /// most 90 degrees. A whole turn is a disc, without the lines to the centre.
    fn wedge(&mut self, cx: f64, cy: f64, radius: f64, a0: f64, a1: f64, fill: Rgb) {
        let sweep = a1 - a0;
        if sweep <= 0.0 || !sweep.is_finite() {
            return;
        }
        let cy = PAGE_H - cy;
        let at = |a: f64| (cx + radius * a.sin(), cy + radius * a.cos());
        let n = (sweep / std::f64::consts::FRAC_PI_2 - 1e-9).ceil().max(1.0);
        let step = sweep / n;
        let k = radius * 4.0 / 3.0 * (step / 4.0).tan();
        let (x, y) = at(a0);
        let mut path = if sweep < std::f64::consts::TAU - 1e-9 {
            format!("{cx:.2} {cy:.2} m {x:.2} {y:.2} l")
        } else {
            format!("{x:.2} {y:.2} m")
        };
        for i in 0..n as u32 {
            let a = a0 + f64::from(i) * step;
            let b = a + step;
            let ((x0, y0), (x1, y1)) = (at(a), at(b));
            path.push_str(&format!(
                " {:.2} {:.2} {:.2} {:.2} {x1:.2} {y1:.2} c",
                x0 + k * a.cos(),
                y0 - k * a.sin(),
                x1 - k * b.cos(),
                y1 + k * b.sin()
            ));
        }
        let [r, g, b] = fill;
        self.op(format_args!("{r:.3} {g:.3} {b:.3} rg {path} h f"));
    }

    /// A pie of the given counts around (`cx`, `cy`).
    pub fn pie(&mut self, cx: f64, cy: f64, radius: f64, parts: &[(usize, Rgb)]) {
        let counts: Vec<usize> = parts.iter().map(|p| p.0).collect();
        for ((a0, a1), part) in slices(&counts).into_iter().zip(parts) {
            self.wedge(cx, cy, radius, a0, a1, part.1);
        }
    }

    /// Coloured squares with names on one line, starting at `x` (baseline `y`).
    pub fn legend(&mut self, x: f64, y: f64, items: &[(Rgb, &str)]) {
        let mut x = x;
        for (color, name) in items {
            self.rect(x, y - 6.0, 6.0, 6.0, *color);
            self.text(x + 9.0, y, SIZE, false, BLACK, name);
            x += legend_width(&[(*color, name)]) + 12.0;
        }
    }

    pub fn polyline(&mut self, points: &[(f64, f64)], c: Rgb, w: f64, dash: Dash) {
        let Some(((x0, y0), rest)) = points.split_first() else {
            return;
        };
        let [r, g, b] = c;
        let mut path = format!("{x0:.2} {:.2} m", PAGE_H - y0);
        // a single point is a zero length line: the round cap shows it as a dot
        for (x, y) in rest.iter().chain(rest.is_empty().then_some(&(*x0, *y0))) {
            path.push_str(&format!(" {x:.2} {:.2} l", PAGE_H - y));
        }
        self.op(format_args!(
            "{r:.3} {g:.3} {b:.3} RG {w:.2} w 1 J 1 j {dash} d {path} S [] 0 d"
        ));
    }

    /// A section: title, accent rule and one intro sentence. Without `new_page` it follows what
    /// is there when the header and `keep` points still fit.
    pub fn section(&mut self, title: &str, intro: &str, new_page: bool, keep: f64) {
        if new_page && self.y > MARGIN {
            self.new_page();
        } else {
            self.ensure(52.0 + keep);
        }
        if self.y > MARGIN {
            self.y += 12.0;
        }
        self.text(MARGIN, self.y + 15.0, 15.0, true, TEAL, title);
        self.rect(MARGIN, self.y + 21.0, TEXT_W, 1.2, ACCENT);
        self.text(MARGIN, self.y + 34.0, SIZE, false, GREY, intro);
        self.y += 44.0;
    }

    /// A sub title that stays with at least `keep` points of what follows.
    pub fn subtitle(&mut self, s: &str, keep: f64, centred: bool) {
        self.ensure(22.0 + keep);
        let x = if centred {
            (PAGE_W - width(s, 11.0, true)) / 2.0
        } else {
            MARGIN
        };
        self.text(x, self.y + 13.0, 11.0, true, SLATE, s);
        self.y += 22.0;
    }

    pub fn paragraph(&mut self, s: &str) {
        for line in wrap(s, SIZE, false, TEXT_W) {
            self.ensure(LEADING);
            self.text(MARGIN, self.y + SIZE, SIZE, false, GREY, &line);
            self.y += LEADING;
        }
        self.y += 6.0;
    }

    fn row(&mut self, x: f64, cells: &[&str], widths: &[f64], head: bool, fill: Option<Rgb>) {
        let h = row_height(cells, widths, head);
        if let Some(fill) = fill {
            self.rect(x, self.y, widths.iter().sum(), h, fill);
        }
        let mut left = x;
        for (k, (cell, w)) in cells.iter().zip(widths).enumerate() {
            let centre = left + w / 2.0;
            let pill = [(PILL_GOOD, GOOD), (PILL_WARN, WARN)]
                .into_iter()
                .find_map(|(mark, color)| Some((cell.strip_prefix(mark)?, color)));
            if let Some((label, color)) = pill {
                self.pill(centre, self.y + (h - 13.0) / 2.0, color, label);
            } else {
                let bold = head || k == 0;
                let lines = wrap(cell, SIZE, bold, w - 2.0 * PAD);
                // centred vertically in a row that another cell made higher
                let top = self.y + (h - lines.len() as f64 * LEADING) / 2.0;
                for (i, line) in lines.iter().enumerate() {
                    let y = top + SIZE + i as f64 * LEADING;
                    self.text_centre(centre, y, SIZE, bold, BLACK, line);
                }
            }
            left += w;
        }
        self.y += h;
    }

    fn caption_and_head(&mut self, t: &Table, x: f64, w: f64) {
        if !t.caption.is_empty() {
            self.text(x, self.y + 9.0, SIZE, true, SLATE, t.caption);
            self.y += 14.0;
        }
        if !t.head.is_empty() {
            self.row(x, &t.head, &t.columns(w), true, None);
            self.rect(x, self.y - 0.6, w, 0.6, GREY);
        }
    }

    /// A table at `x`, `w` wide; on a new page the caption and header repeat and no row is split.
    pub fn table_at(&mut self, t: &Table, x: f64, w: f64) {
        let widths = t.columns(w);
        let start = if t.rows.len() > 8 { 60.0 } else { t.height(w) };
        self.ensure(start);
        self.caption_and_head(t, x, w);
        for (k, r) in t.rows.iter().enumerate() {
            let cells: Vec<&str> = r.iter().map(String::as_str).collect();
            let before = self.pages.len();
            self.ensure(row_height(&cells, &widths, false));
            if self.pages.len() != before {
                self.caption_and_head(t, x, w);
            }
            let fill = (k % 2 == 0).then_some(ZEBRA);
            self.row(x, &cells, &widths, false, fill);
        }
        self.y += 10.0;
    }

    /// A table over the whole text width.
    pub fn table(&mut self, t: &Table) {
        self.table_at(t, MARGIN, TEXT_W);
    }

    /// The band at the top of the first page: word mark, what the report is, the project name and
    /// an optional status pill.
    pub fn header(&mut self, kind: &str, name: &str, pill: Option<(Rgb, &str)>) {
        self.rect(0.0, 0.0, PAGE_W, 82.0, TEAL);
        self.text(MARGIN, 45.0, 17.0, true, WHITE, "RUSTATION");
        self.text(MARGIN, 60.0, 9.0, false, WHITE, kind);
        // the name shrinks to the room between the word mark and the pill, then is cut
        let room = 255.0;
        let mut size = 20.0;
        while size > 10.0 && width(name, size, true) > room {
            size -= 1.0;
        }
        let mut name = name.to_string();
        if width(&name, size, true) > room {
            while !name.is_empty() && width(&name, size, true) > room - 12.0 {
                name.pop();
            }
            name.push_str("...");
        }
        self.text_centre(PAGE_W / 2.0, 41.0 + size / 3.0, size, true, WHITE, &name);
        if let Some((color, label)) = pill {
            self.pill(PAGE_W - MARGIN - 24.0, 35.0, color, label);
        }
        self.space(56.0);
    }

    /// A table with two header rows: the `lead` columns, then each of `groups` over an "Initial"
    /// and a "Final" column, the final ones highlighted. The header repeats on a new page.
    pub fn grouped_table(&mut self, lead: &[&str], groups: &[&str], rows: &[Vec<String>]) {
        let mut widths = vec![1.0; lead.len() + 2 * groups.len()];
        if let Some(first) = widths.first_mut() {
            *first = 1.4;
        }
        let total: f64 = widths.iter().sum();
        widths.iter_mut().for_each(|w| *w *= TEXT_W / total);
        let finals: Vec<(f64, f64)> = widths
            .iter()
            .enumerate()
            .scan(MARGIN, |x, (k, &w)| {
                let left = *x;
                *x += w;
                Some((k, left, w))
            })
            .filter(|&(k, _, _)| k >= lead.len() && (k - lead.len()) % 2 == 1)
            .map(|(_, left, w)| (left, w))
            .collect();
        const HEAD: f64 = 2.0 * LEADING + 4.0;
        let head = |p: &mut Self| {
            let top = p.y;
            for &(x, w) in &finals {
                p.rect(x, top + LEADING + 2.0, w, LEADING + 2.0, SHADE);
            }
            let mut left = MARGIN;
            let (first, sub) = (top + 2.0 + SIZE, top + 2.0 + SIZE + LEADING);
            for (name, w) in lead.iter().zip(&widths) {
                p.text_centre(left + w / 2.0, sub, SIZE, true, BLACK, name);
                left += w;
            }
            for (name, pair) in groups.iter().zip(widths[lead.len()..].chunks(2)) {
                let w: f64 = pair.iter().sum();
                p.text_centre(left + w / 2.0, first, SIZE, true, BLACK, name);
                p.rect(left + 4.0, top + LEADING + 1.5, w - 8.0, 0.4, GREY);
                for (label, w) in ["Initial", "Final"].iter().zip(pair) {
                    p.text_centre(left + w / 2.0, sub, SIZE, true, BLACK, label);
                    left += w;
                }
            }
            p.y += HEAD;
            p.rect(MARGIN, p.y - 0.6, TEXT_W, 0.6, GREY);
        };
        self.ensure(HEAD + rows.len().min(4) as f64 * (LEADING + 4.0));
        head(self);
        for (k, r) in rows.iter().enumerate() {
            let cells: Vec<&str> = r.iter().map(String::as_str).collect();
            let h = row_height(&cells, &widths, false);
            let before = self.pages.len();
            self.ensure(h);
            if self.pages.len() != before {
                head(self);
            }
            if k % 2 == 0 {
                self.rect(MARGIN, self.y, TEXT_W, h, ZEBRA);
            }
            for &(x, w) in &finals {
                self.rect(x, self.y, w, h, SHADE);
            }
            self.row(MARGIN, &cells, &widths, false, None);
        }
        self.y += 10.0;
    }

    /// Short tables in two columns; both start on the same page.
    pub fn columns(&mut self, left: &[Table], right: &[Table]) {
        let w = (TEXT_W - GUTTER) / 2.0;
        let height = |c: &[Table]| c.iter().map(|t| t.height(w)).sum::<f64>();
        self.ensure(height(left).max(height(right)));
        let (top, page) = (self.y, self.pages.len());
        for t in left {
            self.table_at(t, MARGIN, w);
        }
        let end = self.y;
        // shortcut: a column taller than a page is not balanced; the report has none
        if self.pages.len() == page {
            self.y = top;
        }
        for t in right {
            self.table_at(t, MARGIN + w + GUTTER, w);
        }
        self.y = self.y.max(end);
    }

    pub fn space(&mut self, h: f64) {
        self.y += h;
    }

    /// Top of the free space, for drawing by hand (call `ensure` first).
    pub fn top(&self) -> f64 {
        self.y
    }

    pub fn chart(&mut self, c: &Chart<'_>) {
        self.ensure(c.height);
        let top = self.y;
        self.y += c.height;
        self.text(MARGIN, top + 9.0, 9.0, true, BLACK, c.title);
        let (left, right) = (MARGIN + 48.0, PAGE_W - MARGIN);
        let named: Vec<&Curve<'_>> = c.curves.iter().filter(|c| !c.name.is_empty()).collect();
        let lines = if c.legend_below {
            let names: Vec<&str> = named.iter().map(|c| c.name).collect();
            legend_lines(&names, right - left)
        } else {
            let items: Vec<(Rgb, &str)> = named.iter().map(|c| (c.color, c.name)).collect();
            self.legend(right - legend_width(&items), top + 9.0, &items);
            Vec::new()
        };
        let below = lines.len() as f64 * LEADING;
        let (y0, y1) = (top + 16.0, top + c.height - 34.0 - below);
        let (pw, ph) = (right - left, y1 - y0);
        let mut rest = named.iter();
        for (k, &n) in lines.iter().enumerate() {
            let y = y1 + 33.0 + k as f64 * LEADING;
            let mut x = left;
            for curve in rest.by_ref().take(n) {
                let swatch = [(x, y - 3.0), (x + 9.0, y - 3.0)];
                self.polyline(&swatch, curve.color, 1.6, curve.dash);
                self.text(x + 12.0, y, SIZE, false, BLACK, curve.name);
                x += entry_width(curve.name) + 10.0;
            }
        }
        let all = c.curves.iter().flat_map(|c| c.segments.iter().flatten());
        let inf = f64::INFINITY;
        let (mut lx, mut hx, mut ly, mut hy) = (inf, -inf, inf, -inf);
        let mut whole = true;
        for &(x, y) in all.filter(|p| p.0.is_finite() && p.1.is_finite()) {
            (lx, hx, ly, hy) = (lx.min(x), hx.max(x), ly.min(y), hy.max(y));
            whole &= y.fract().abs() < f64::EPSILON;
        }
        if !lx.is_finite() {
            self.frame(left, y0, pw, ph, LIGHT);
            self.text_centre(
                left + pw / 2.0,
                y0 + ph / 2.0,
                SIZE,
                false,
                BLACK,
                "No data",
            );
            return;
        }
        let (mut xt, xd) = ticks(lx, hx, 8.0);
        // counts get no ticks between whole numbers
        let n = if whole {
            (hy - ly).clamp(1.0, 5.0)
        } else {
            5.0
        };
        let (yt, yd) = ticks(ly, hy, n);
        if hx <= lx {
            hx = xt.last().copied().unwrap_or(hx);
        }
        (ly, hy) = (
            yt.first().copied().unwrap_or(ly),
            yt.last().copied().unwrap_or(hy),
        );
        xt.retain(|v| (lx..=hx).contains(v));
        let span = |a: f64, b: f64| if b > a { b - a } else { 1.0 };
        let px = |v: f64| left + (v - lx) / span(lx, hx) * pw;
        let py = |v: f64| y1 - (v - ly) / span(ly, hy) * ph;
        for v in xt {
            self.polyline(&[(px(v), y0), (px(v), y1)], LIGHT, 0.5, SOLID);
            self.text_centre(px(v), y1 + 10.0, 7.0, false, BLACK, &format!("{v:.xd$}"));
        }
        for v in yt {
            self.polyline(&[(left, py(v)), (right, py(v))], LIGHT, 0.5, SOLID);
            let label = format!("{v:.yd$}");
            self.text_right(left - 4.0, py(v) + 2.5, 7.0, false, BLACK, &label);
        }
        self.frame(left, y0, pw, ph, LIGHT);
        self.op(format_args!(
            "q {left:.2} {:.2} {pw:.2} {ph:.2} re W n",
            PAGE_H - y1
        ));
        for curve in &c.curves {
            for s in &curve.segments {
                let points: Vec<(f64, f64)> = s
                    .iter()
                    .filter(|p| p.0.is_finite() && p.1.is_finite())
                    .map(|&(x, y)| (px(x), py(y)))
                    .collect();
                self.polyline(&points, curve.color, 0.6, curve.dash);
            }
        }
        self.op(format_args!("Q"));
        let x_label = "Time since start (s)";
        self.text_centre(left + pw / 2.0, y1 + 21.0, 7.0, false, BLACK, x_label);
        self.text_up(MARGIN + 8.0, y0 + ph / 2.0, 7.0, c.y_label);
    }

    /// A track picture in the given box: the same scale east and north, no coordinates, a scale
    /// bar of round length and a north arrow. The caller reserves the space.
    pub fn track(&mut self, x: f64, y: f64, w: f64, h: f64, tracks: &[Track]) {
        self.frame(x, y, w, h, LIGHT);
        let all = tracks.iter().flat_map(|t| &t.points);
        let inf = f64::INFINITY;
        let (mut lx, mut hx, mut ly, mut hy) = (inf, -inf, inf, -inf);
        for &(a, b) in all.filter(|p| p.0.is_finite() && p.1.is_finite()) {
            (lx, hx, ly, hy) = (lx.min(a), hx.max(a), ly.min(b), hy.max(b));
        }
        if !lx.is_finite() {
            self.text_centre(x + w / 2.0, y + h / 2.0, SIZE, false, BLACK, "No data");
            return;
        }
        // the scale bar and the arrow have their own margins, so the track never crosses them
        let (pw, ph) = (w - 34.0, h - 34.0);
        let mut scale = ((hx - lx) / pw).max((hy - ly) / ph);
        if scale <= 0.0 {
            scale = 0.1;
        }
        let (mx, my) = ((lx + hx) / 2.0, (ly + hy) / 2.0);
        let (cx, cy) = (x + 8.0 + pw / 2.0, y + 8.0 + ph / 2.0);
        for t in tracks {
            let points: Vec<(f64, f64)> = t
                .points
                .iter()
                .filter(|p| p.0.is_finite() && p.1.is_finite())
                .map(|&(a, b)| (cx + (a - mx) / scale, cy - (b - my) / scale))
                .collect();
            self.polyline(&points, t.color, t.width, SOLID);
        }
        // the largest 1, 2 or 5 times a power of ten within a quarter of the width
        let room = scale * pw / 4.0;
        let unit = 10f64.powf(room.log10().floor());
        let length = unit
            * [5.0, 2.0, 1.0]
                .into_iter()
                .find(|m| m * unit <= room)
                .unwrap_or(1.0);
        let (bx, by) = (x + 8.0, y + h - 9.0);
        let end = bx + length / scale;
        for line in [
            [(bx, by), (end, by)],
            [(bx, by - 3.0), (bx, by + 3.0)],
            [(end, by - 3.0), (end, by + 3.0)],
        ] {
            self.polyline(&line, BLACK, 0.8, SOLID);
        }
        let decimals = (-length.log10().floor()).clamp(0.0, 9.0) as usize;
        let label = format!("{length:.decimals$} m");
        self.text(end + 5.0, by + 2.5, 7.0, false, BLACK, &label);
        let (ax, ay) = (x + w - 12.0, y + 16.0);
        self.polyline(
            &[(ax, ay + 14.0), (ax, ay), (ax - 3.0, ay + 5.0)],
            BLACK,
            0.8,
            SOLID,
        );
        self.polyline(&[(ax, ay), (ax + 3.0, ay + 5.0)], BLACK, 0.8, SOLID);
        self.text_centre(ax, ay - 3.0, 8.0, true, BLACK, "N");
    }

    /// The file: catalog, page tree, two fonts, information, then a page and its content per page.
    pub fn finish(mut self) -> Vec<u8> {
        let n = self.pages.len();
        let [r, g, b] = GREY;
        let y = MARGIN - 20.0;
        for (k, page) in self.pages.iter_mut().enumerate() {
            let s = format!("page {} of {n}", k + 1);
            page.push_str(&format!(
                "BT /F1 7.0 Tf {r:.3} {g:.3} {b:.3} rg {:.2} {y:.2} Td ({s}) Tj ET\nBT /F1 7.0 Tf {r:.3} {g:.3} {b:.3} rg {MARGIN:.2} {y:.2} Td (rustation {}) Tj ET\n",
                PAGE_W - MARGIN - width(&s, 7.0, false),
                env!("CARGO_PKG_VERSION")
            ));
        }
        const FIRST_PAGE: usize = 6;
        let kids: Vec<String> = (0..n)
            .map(|k| format!("{} 0 R", FIRST_PAGE + 2 * k))
            .collect();
        let font = |base: &str| {
            format!(
                "<< /Type /Font /Subtype /Type1 /BaseFont /{base} /Encoding /WinAnsiEncoding >>"
            )
        };
        let mut objects = vec![
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            format!("<< /Type /Pages /Kids [{}] /Count {n} >>", kids.join(" ")),
            font("Helvetica"),
            font("Helvetica-Bold"),
            format!("<< /Title ({}) >>", escape(&self.title)),
        ];
        for (k, page) in self.pages.iter().enumerate() {
            objects.push(format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {PAGE_W} {PAGE_H}] /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents {} 0 R >>",
                FIRST_PAGE + 2 * k + 1
            ));
            objects.push(format!(
                "<< /Length {} >>\nstream\n{page}endstream",
                page.len()
            ));
        }
        // the second line marks the file as binary for transfer tools
        let mut out = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
        let mut offsets = Vec::with_capacity(objects.len());
        for (k, body) in objects.iter().enumerate() {
            offsets.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n{body}\nendobj\n", k + 1).as_bytes());
        }
        let xref = out.len();
        let size = objects.len() + 1;
        out.extend_from_slice(format!("xref\n0 {size}\n0000000000 65535 f \n").as_bytes());
        for o in offsets {
            out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
        }
        out.extend_from_slice(
            format!(
                "trailer\n<< /Size {size} /Root 1 0 R /Info 5 0 R >>\nstartxref\n{xref}\n%%EOF"
            )
            .as_bytes(),
        );
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<u8> {
        let mut p = Pdf::new("t (1)");
        p.section("Title", "intro", false, 0.0);
        let rows: Vec<Vec<String>> = (0..120)
            .map(|i| vec![format!("row{i}"), "1.0".into()])
            .collect();
        p.table(&Table {
            caption: "",
            head: vec!["name", "value"],
            rows,
            widths: vec![1.0, 1.0],
        });
        let pair = |v: String| Table::pairs("C", vec![("k", v)]);
        p.columns(
            &[pair(format!("{PILL_GOOD}Good"))],
            &[pair(format!("{PILL_WARN}Check"))],
        );
        p.pie(200.0, 200.0, 50.0, &[(1, GOOD), (0, WARN)]);
        p.track(50.0, 300.0, 200.0, 200.0, &[]);
        p.track(
            50.0,
            500.0,
            200.0,
            200.0,
            &[Track {
                points: vec![(0.0, 0.0), (f64::NAN, 1.0)],
                color: BLACK,
                width: 1.0,
            }],
        );
        p.chart(&Chart {
            title: "c",
            y_label: "y",
            curves: vec![Curve {
                name: "a",
                color: BLACK,
                dash: DASHED,
                segments: vec![vec![(0.0, f64::NAN), (1.0, f64::INFINITY)]],
            }],
            height: 200.0,
            legend_below: false,
        });
        p.finish()
    }

    #[test]
    fn xref_offsets_pages_and_determinism() {
        let bytes = sample();
        assert!(bytes == sample());
        assert!(bytes.starts_with(b"%PDF-1.4") && bytes.ends_with(b"%%EOF"));
        // the header holds 4 non-ASCII bytes; a lossy copy would shift the offsets
        let at = |i: usize, want: &str| bytes[i..].starts_with(want.as_bytes());
        let text = String::from_utf8_lossy(&bytes);
        let xref: usize = text
            .rsplit("startxref\n")
            .next()
            .and_then(|s| s.lines().next())
            .and_then(|s| s.parse().ok())
            .unwrap();
        assert!(at(xref, "xref\n0 "));
        let table = std::str::from_utf8(&bytes[xref..]).unwrap();
        let offsets: Vec<usize> = table
            .lines()
            .filter_map(|l| l.strip_suffix(" 00000 n ")?.parse().ok())
            .collect();
        assert!(offsets.len() > 7);
        for (k, o) in offsets.iter().enumerate() {
            assert!(at(*o, &format!("{} 0 obj", k + 1)), "object {}", k + 1);
        }
        // 120 rows do not fit one page; the header row repeats and no row is lost
        let pages = text.matches("/Type /Page /Parent").count();
        assert!(pages >= 3);
        assert_eq!(text.matches("(name) Tj").count(), pages);
        assert_eq!(text.matches("(row").count(), 120);
        assert!(text.contains(&format!("(page {pages} of {pages})")));
        assert!(text.contains("(No data) Tj") && !text.contains("NaN") && !text.contains("inf "));
        assert!(text.contains("/Title (t \\(1\\))") && !text.contains("/CreationDate"));
    }

    #[test]
    fn a_long_legend_wraps_below_the_graph() {
        let names: Vec<String> = (1..=30).map(|i| format!("G{i:02}")).collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let lines = legend_lines(&refs, 200.0);
        assert_eq!(lines.iter().sum::<usize>(), 30);
        assert!(lines.len() > 1);
        let per_line = |n: usize| n as f64 * (entry_width("G01") + 10.0) - 10.0;
        assert!(lines.iter().all(|&n| per_line(n) <= 200.0));
        assert!(per_line(lines[0] + 1) > 200.0);
        assert!(legend_lines(&[], 200.0).is_empty());
        assert_eq!(legend_lines(&["wider than the line"], 1.0), [1]);
    }

    #[test]
    fn pie_slices_make_a_full_circle() {
        let tau = std::f64::consts::TAU;
        let s = slices(&[9724, 276, 0, 1]);
        assert_eq!(s.len(), 4);
        assert!(s.first().is_some_and(|p| p.0 == 0.0) && s.windows(2).all(|w| w[0].1 == w[1].0));
        assert!(s.last().is_some_and(|p| (p.1 - tau).abs() < 1e-12));
        assert_eq!(slices(&[7]), [(0.0, tau)]);
        assert!(slices(&[]).is_empty() && slices(&[0, 0]).is_empty());
        // one type: a disc of four arcs without a line to the centre
        let mut p = Pdf::new("t");
        p.pie(100.0, 100.0, 50.0, &[(5, GOOD)]);
        let page = p.pages.concat();
        assert_eq!(page.matches(" c").count(), 4);
        assert!(!page.contains(" l") && page.contains("h f"));
        let mut p = Pdf::new("t");
        p.pie(100.0, 100.0, 50.0, &[(0, GOOD)]);
        assert!(p.pages.concat().is_empty());
    }

    #[test]
    fn escaping_widths_wrapping_and_ticks() {
        assert_eq!(escape("a(b)\\ °±σ\n"), "a\\(b\\)\\\\ \\260\\261??");
        // AFM: "A" 667, "i" 222, "W" bold 944
        assert!((width("Ai", 10.0, false) - 8.89).abs() < 1e-9);
        assert!((width("W", 1000.0, true) - 944.0).abs() < 1e-9);
        let lines = wrap(&format!("aa bb {}", "x".repeat(60)), 10.0, false, 60.0);
        assert!(lines.len() > 2 && lines.iter().all(|l| width(l, 10.0, false) <= 60.0));
        assert_eq!(lines.concat().matches('x').count(), 60);
        let (t, d) = ticks(0.0, 0.93, 5.0);
        assert_eq!((t.len(), d), (6, 1));
        assert!(t.first() == Some(&0.0) && t.last().is_some_and(|v| *v >= 0.93));
        for (lo, hi) in [(5.0, 5.0), (0.0, 0.0), (-1e9, 1e9)] {
            let (t, _) = ticks(lo, hi, 5.0);
            assert!(t.len() > 1 && t.iter().all(|v| v.is_finite()));
        }
    }
}
