//! A small PDF 1.4 writer for the `sbet` report: A4 portrait, Helvetica and Helvetica-Bold
//! (WinAnsi), filled and stroked shapes, wrapped text, tables and line charts, with automatic page
//! breaks. No creation date and no random ID: the same input gives the same bytes.
//!
//! All drawing coordinates are in points from the top left corner of the page.

pub const PAGE_W: f64 = 595.28;
pub const PAGE_H: f64 = 841.89;
pub const MARGIN: f64 = 50.0;
pub const TEXT_W: f64 = PAGE_W - 2.0 * MARGIN;
/// Lowest baseline of the body; the footer sits below it.
const BOTTOM: f64 = PAGE_H - MARGIN - 14.0;
const SIZE: f64 = 9.0;
const LEADING: f64 = 12.0;
const PAD: f64 = 4.0;

pub type Rgb = [f64; 3];
pub const BLACK: Rgb = [0.0; 3];
pub const GREY: Rgb = [0.55, 0.55, 0.55];
const LIGHT: Rgb = [0.92, 0.92, 0.92];
const BAND: Rgb = [0.89, 0.93, 0.98];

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
pub struct Curve {
    pub name: &'static str,
    pub color: Rgb,
    pub dashed: bool,
    pub segments: Vec<Vec<(f64, f64)>>,
}

pub struct Chart<'a> {
    pub title: &'a str,
    pub x_label: &'a str,
    pub y_label: &'a str,
    pub curves: Vec<Curve>,
    /// Shaded x intervals.
    pub bands: &'a [(f64, f64)],
    /// The same scale on both axes.
    pub equal: bool,
    pub height: f64,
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

    fn text_right(&mut self, x: f64, y: f64, size: f64, bold: bool, s: &str) {
        self.text(x - width(s, size, bold), y, size, bold, BLACK, s);
    }

    fn text_centre(&mut self, x: f64, y: f64, size: f64, s: &str) {
        self.text(x - width(s, size, false) / 2.0, y, size, false, BLACK, s);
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

    pub fn polyline(&mut self, points: &[(f64, f64)], c: Rgb, w: f64, dashed: bool) {
        let Some(((x0, y0), rest)) = points.split_first() else {
            return;
        };
        let [r, g, b] = c;
        let dash = if dashed { "[4 2] 0" } else { "[] 0" };
        let mut path = format!("{x0:.2} {:.2} m", PAGE_H - y0);
        // a single point is a zero length line: the round cap shows it as a dot
        for (x, y) in rest.iter().chain(rest.is_empty().then_some(&(*x0, *y0))) {
            path.push_str(&format!(" {x:.2} {:.2} l", PAGE_H - y));
        }
        self.op(format_args!(
            "{r:.3} {g:.3} {b:.3} RG {w:.2} w 1 J 1 j {dash} d {path} S [] 0 d"
        ));
    }

    /// A line of large text.
    pub fn title(&mut self, s: &str, size: f64) {
        self.ensure(size * 2.0);
        self.text(MARGIN, self.y + size, size, true, BLACK, s);
        self.y += size * 2.0;
    }

    /// A section or subsection heading that stays with at least `keep` points of what follows.
    pub fn heading(&mut self, s: &str, level: u8, keep: f64) {
        let size = if level == 1 { 14.0 } else { 11.0 };
        self.ensure(size * 2.5 + keep);
        self.y += size * 0.6;
        self.text(MARGIN, self.y + size, size, true, BLACK, s);
        self.y += size * 1.4;
        if level == 1 {
            self.rect(MARGIN, self.y, TEXT_W, 0.8, GREY);
            self.y += 6.0;
        }
    }

    pub fn paragraph(&mut self, s: &str) {
        for line in wrap(s, SIZE, false, TEXT_W) {
            self.ensure(LEADING);
            self.text(MARGIN, self.y + SIZE, SIZE, false, BLACK, &line);
            self.y += LEADING;
        }
        self.y += 4.0;
    }

    fn row(&mut self, cells: &[&str], widths: &[f64], head: bool, right: bool) {
        let wrapped: Vec<Vec<String>> = cells
            .iter()
            .zip(widths)
            .map(|(c, w)| wrap(c, SIZE, head, w - 2.0 * PAD))
            .collect();
        let lines = wrapped.iter().map(Vec::len).max().unwrap_or(1);
        let h = lines as f64 * LEADING + 3.0;
        let mut x = MARGIN;
        if head {
            self.rect(x, self.y, widths.iter().sum(), h, LIGHT);
        }
        for (k, (cell, w)) in wrapped.iter().zip(widths).enumerate() {
            for (i, line) in cell.iter().enumerate() {
                let y = self.y + SIZE + 1.0 + i as f64 * LEADING;
                if right && k > 0 {
                    self.text_right(x + w - PAD, y, SIZE, head, line);
                } else {
                    self.text(x + PAD, y, SIZE, head, BLACK, line);
                }
            }
            self.frame(x, self.y, *w, h, GREY);
            x += w;
        }
        self.y += h;
    }

    fn row_height(cells: &[&str], widths: &[f64], bold: bool) -> f64 {
        let lines = cells
            .iter()
            .zip(widths)
            .map(|(c, w)| wrap(c, SIZE, bold, w - 2.0 * PAD).len())
            .max()
            .unwrap_or(1);
        lines as f64 * LEADING + 3.0
    }

    /// A table whose columns after the first are right aligned; the header row repeats on a new
    /// page and no row is split. `widths` are shares of the text width.
    pub fn table(&mut self, head: &[&str], rows: &[Vec<String>], widths: &[f64]) {
        let total: f64 = widths.iter().sum();
        let w: Vec<f64> = widths.iter().map(|v| v / total * TEXT_W).collect();
        let head_h = Self::row_height(head, &w, true);
        for (k, r) in rows.iter().enumerate() {
            let cells: Vec<&str> = r.iter().map(String::as_str).collect();
            let h = Self::row_height(&cells, &w, false);
            let before = self.pages.len();
            self.ensure(if k == 0 { head_h + h } else { h });
            if k == 0 || self.pages.len() != before {
                self.row(head, &w, true, true);
            }
            self.row(&cells, &w, false, true);
        }
        self.y += 8.0;
    }

    /// Key and value rows, both left aligned.
    pub fn pairs(&mut self, rows: &[(&str, String)]) {
        let w = [TEXT_W * 0.42, TEXT_W * 0.58];
        for (k, v) in rows {
            let cells = [*k, v.as_str()];
            self.ensure(Self::row_height(&cells, &w, false));
            self.row(&cells, &w, false, false);
        }
        self.y += 8.0;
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
        self.text(MARGIN, top + 11.0, 10.0, true, BLACK, c.title);
        let (left, right) = (MARGIN + 48.0, PAGE_W - MARGIN);
        let (y0, y1) = (top + 30.0, top + c.height - 30.0);
        let (pw, ph) = (right - left, y1 - y0);
        let mut x = left;
        for curve in c.curves.iter().filter(|c| !c.name.is_empty()) {
            self.polyline(
                &[(x, top + 21.0), (x + 16.0, top + 21.0)],
                curve.color,
                1.2,
                curve.dashed,
            );
            self.text(x + 20.0, top + 24.0, 8.0, false, BLACK, curve.name);
            x += 34.0 + width(curve.name, 8.0, false);
        }
        let all = c.curves.iter().flat_map(|c| c.segments.iter().flatten());
        let inf = f64::INFINITY;
        let (mut lx, mut hx, mut ly, mut hy) = (inf, -inf, inf, -inf);
        let mut whole = true;
        for &(x, y) in all.filter(|p| p.0.is_finite() && p.1.is_finite()) {
            (lx, hx, ly, hy) = (lx.min(x), hx.max(x), ly.min(y), hy.max(y));
            whole &= y.fract().abs() < f64::EPSILON;
        }
        self.frame(left, y0, pw, ph, GREY);
        if !lx.is_finite() {
            self.text_centre(left + pw / 2.0, y0 + ph / 2.0, SIZE, "No data");
            return;
        }
        if c.equal {
            let scale = ((hx - lx) / pw).max((hy - ly) / ph).max(1.0 / pw);
            let (mx, my) = ((lx + hx) / 2.0, (ly + hy) / 2.0);
            (lx, hx) = (mx - scale * pw / 2.0, mx + scale * pw / 2.0);
            (ly, hy) = (my - scale * ph / 2.0, my + scale * ph / 2.0);
        }
        let (mut xt, xd) = ticks(lx, hx, 6.0);
        // counts and codes get no ticks between whole numbers
        let n = if whole {
            (hy - ly).clamp(1.0, 5.0)
        } else {
            5.0
        };
        let (mut yt, yd) = ticks(ly, hy, n);
        if c.equal {
            // keep the scale: only the ticks inside the window
            xt.retain(|v| (lx..=hx).contains(v));
            yt.retain(|v| (ly..=hy).contains(v));
        } else {
            if hx <= lx {
                hx = xt.last().copied().unwrap_or(hx);
            }
            (ly, hy) = (
                yt.first().copied().unwrap_or(ly),
                yt.last().copied().unwrap_or(hy),
            );
            xt.retain(|v| (lx..=hx).contains(v));
        }
        let span = |a: f64, b: f64| if b > a { b - a } else { 1.0 };
        let px = |v: f64| left + (v - lx) / span(lx, hx) * pw;
        let py = |v: f64| y1 - (v - ly) / span(ly, hy) * ph;
        for &(a, b) in c.bands {
            let (a, b) = (px(a.max(lx)), px(b.min(hx)));
            if b > a {
                self.rect(a, y0, b - a, ph, BAND);
            }
        }
        for v in xt {
            self.polyline(&[(px(v), y0), (px(v), y1)], LIGHT, 0.5, false);
            self.text_centre(px(v), y1 + 10.0, 8.0, &format!("{v:.xd$}"));
        }
        for v in yt {
            self.polyline(&[(left, py(v)), (right, py(v))], LIGHT, 0.5, false);
            self.text_right(left - 4.0, py(v) + 3.0, 8.0, false, &format!("{v:.yd$}"));
        }
        self.frame(left, y0, pw, ph, GREY);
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
                self.polyline(&points, curve.color, 0.8, curve.dashed);
            }
        }
        self.op(format_args!("Q"));
        self.text_centre(left + pw / 2.0, y1 + 22.0, 8.0, c.x_label);
        self.text_up(MARGIN + 8.0, y0 + ph / 2.0, 8.0, c.y_label);
    }

    /// The file: catalog, page tree, two fonts, information, then a page and its content per page.
    pub fn finish(mut self) -> Vec<u8> {
        let n = self.pages.len();
        for (k, page) in self.pages.iter_mut().enumerate() {
            let s = format!("page {} of {n}", k + 1);
            page.push_str(&format!(
                "BT /F1 8.0 Tf 0 0 0 rg {:.2} {:.2} Td ({s}) Tj ET\n",
                PAGE_W - MARGIN - width(&s, 8.0, false),
                MARGIN - 20.0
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
        p.title("Title", 18.0);
        let rows: Vec<Vec<String>> = (0..120)
            .map(|i| vec![format!("row{i}"), "1.0".into()])
            .collect();
        p.table(&["name", "value"], &rows, &[1.0, 1.0]);
        p.chart(&Chart {
            title: "c",
            x_label: "x",
            y_label: "y",
            curves: vec![Curve {
                name: "a",
                color: BLACK,
                dashed: true,
                segments: vec![vec![(0.0, f64::NAN), (1.0, f64::INFINITY)]],
            }],
            bands: &[(0.0, 1.0)],
            equal: false,
            height: 200.0,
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
