//! CPU side of the viewer: loading, packing into the vertex format, ranges and colours.
//! No GPU and no egui context needed.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use rustation_lasio::{Cloud, LasioError, read_cloud};

/// Viridis at 10 equal steps, low to high. By S. van der Walt and N. Smith for matplotlib,
/// released as CC0 (<https://bids.github.io/colormap/>).
pub const HEIGHT_RAMP: [[u8; 3]; 10] = [
    [0x44, 0x01, 0x54],
    [0x48, 0x28, 0x78],
    [0x3e, 0x4a, 0x89],
    [0x31, 0x68, 0x8e],
    [0x26, 0x82, 0x8e],
    [0x1f, 0x9e, 0x89],
    [0x35, 0xb7, 0x79],
    [0x6d, 0xcd, 0x59],
    [0xb4, 0xde, 0x2c],
    [0xfd, 0xe7, 0x25],
];

/// Okabe and Ito colour-blind-safe set, with grey in place of black for the dark view.
/// Used for flight lines and return numbers, cycled.
pub const CLASS_COLORS: [[u8; 3]; 8] = [
    [0xe6, 0x9f, 0x00],
    [0x56, 0xb4, 0xe9],
    [0x00, 0x9e, 0x73],
    [0xf0, 0xe4, 0x42],
    [0x00, 0x72, 0xb2],
    [0xd5, 0x5e, 0x00],
    [0xcc, 0x79, 0xa7],
    [0x99, 0x99, 0x99],
];

/// Darkest and brightest grey of the intensity mode; black would vanish on the background.
pub const INTENSITY_GREY: [u8; 2] = [0x30, 0xff];

/// One GPU point, 20 bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    /// Metres from the cloud origin.
    pub pos: [f32; 3],
    /// Intensity in bits 0..16, flight line colour slot in 16..24, return number in 24..32.
    pub attr: u32,
    pub rgba: [u8; 4],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorMode {
    Height,
    Intensity,
    FlightLine,
    ReturnNumber,
    Rgb,
}

impl ColorMode {
    /// The mode to draw: the user's choice if the cloud supports it, else the default.
    pub fn resolve(chosen: Option<Self>, has_color: bool) -> Self {
        match chosen {
            Some(Self::Rgb) | None if has_color => Self::Rgb,
            Some(Self::Rgb) | None => Self::Height,
            Some(mode) => mode,
        }
    }
}

/// What the widget keeps of a cloud after the points went to the GPU.
#[derive(Clone, Debug, PartialEq)]
pub struct Info {
    pub origin: [f64; 3],
    /// Header bounds relative to `origin`.
    pub min: [f64; 3],
    pub max: [f64; 3],
    pub total: u64,
    pub shown: usize,
    pub has_color: bool,
    /// 1st and 99th percentile of z relative to `origin`.
    pub height: (f32, f32),
    pub intensity: (f32, f32),
    /// Flight line numbers, ascending; the n-th gets colour `n % 8`.
    pub lines: Vec<u16>,
    pub max_return: u8,
}

/// 1st and 99th percentile (nearest rank). Reorders `values`; `(0, 0)` when empty.
pub fn percentile_range(values: &mut [f32]) -> (f32, f32) {
    if values.is_empty() {
        return (0.0, 0.0);
    }
    let mut at = |fraction: f64| {
        let rank = (fraction * (values.len() - 1) as f64).round() as usize;
        *values.select_nth_unstable_by(rank, f32::total_cmp).1
    };
    (at(0.01), at(0.99))
}

pub fn pack(cloud: Cloud) -> (Info, Vec<Vertex>) {
    let mut present = vec![false; usize::from(u16::MAX) + 1];
    for p in &cloud.points {
        present[usize::from(p.flight_line)] = true;
    }
    let lines: Vec<u16> = (0..=u16::MAX)
        .filter(|&l| present[usize::from(l)])
        .collect();
    let mut slot = vec![0u8; present.len()];
    for (i, &l) in lines.iter().enumerate() {
        slot[usize::from(l)] = (i % CLASS_COLORS.len()) as u8;
    }

    let mut scratch: Vec<f32> = cloud.points.iter().map(|p| p.pos[2]).collect();
    let height = percentile_range(&mut scratch);
    scratch.clear();
    scratch.extend(cloud.points.iter().map(|p| f32::from(p.intensity)));
    let intensity = percentile_range(&mut scratch);
    drop(scratch);

    let info = Info {
        origin: cloud.origin,
        min: std::array::from_fn(|i| cloud.min[i] - cloud.origin[i]),
        max: std::array::from_fn(|i| cloud.max[i] - cloud.origin[i]),
        total: cloud.total,
        shown: cloud.points.len(),
        has_color: cloud.has_color,
        height,
        intensity,
        max_return: cloud
            .points
            .iter()
            .map(|p| p.return_number)
            .max()
            .unwrap_or(0),
        lines,
    };
    // Some programs store 8-bit colour in the 16-bit LAS fields.
    let wide = cloud.points.iter().any(|p| p.rgb.iter().any(|&c| c > 255));
    let shift = if wide { 8 } else { 0 };
    let vertices = cloud
        .points
        .into_iter()
        .map(|p| {
            // The screen shows the high byte of 16-bit colour.
            let [r, g, b] = p.rgb.map(|c| (c >> shift) as u8);
            Vertex {
                pos: p.pos,
                attr: u32::from(p.intensity)
                    | u32::from(slot[usize::from(p.flight_line)]) << 16
                    | u32::from(p.return_number) << 24,
                rgba: [r, g, b, 255],
            }
        })
        .collect();
    (info, vertices)
}

/// Reads and packs a file. `progress` gets 0..=1000; setting `cancel` stops the read.
pub fn load_points(
    path: &Path,
    max_points: usize,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u32),
) -> Result<(Info, Vec<Vertex>), LasioError> {
    let cloud = read_cloud(path, max_points, &mut |done, total| {
        let permille = u128::from(done) * 1000 / u128::from(total.max(1));
        progress(permille.min(1000) as u32);
        !cancel.load(Ordering::Relaxed)
    })?;
    Ok(pack(cloud))
}

#[cfg(test)]
mod tests {
    use rustation_lasio::CloudPoint;

    use super::*;

    #[test]
    fn percentiles() {
        let mut values: Vec<f32> = (0..=1000).rev().map(|v| v as f32).collect();
        assert_eq!(percentile_range(&mut values), (10.0, 990.0));
        assert_eq!(percentile_range(&mut [5.0; 40]), (5.0, 5.0));
        assert_eq!(percentile_range(&mut [-3.0]), (-3.0, -3.0));
        assert_eq!(percentile_range(&mut []), (0.0, 0.0));
    }

    #[test]
    fn color_mode_fallback() {
        use ColorMode::*;
        assert_eq!(ColorMode::resolve(None, true), Rgb);
        assert_eq!(ColorMode::resolve(None, false), Height);
        assert_eq!(ColorMode::resolve(Some(Rgb), false), Height);
        assert_eq!(ColorMode::resolve(Some(Intensity), true), Intensity);
        assert_eq!(ColorMode::resolve(Some(Rgb), true), Rgb);
    }

    #[test]
    fn eight_bit_colour_uses_the_low_byte() {
        let cloud = |rgb| Cloud {
            origin: [0.0; 3],
            min: [0.0; 3],
            max: [0.0; 3],
            total: 1,
            has_color: true,
            time_origin: None,
            points: vec![CloudPoint {
                pos: [0.0; 3],
                time_s: 0.0,
                intensity: 0,
                return_number: 1,
                flight_line: 1,
                rgb,
            }],
        };
        assert_eq!(pack(cloud([255, 100, 1])).1[0].rgba, [255, 100, 1, 255]);
        assert_eq!(pack(cloud([256, 100, 1])).1[0].rgba, [1, 0, 0, 255]);
    }

    #[test]
    fn pack_keeps_attributes() {
        let point = |line, z| CloudPoint {
            pos: [1.0, 2.0, z],
            time_s: 0.0,
            intensity: 700,
            return_number: 2,
            flight_line: line,
            rgb: [0xff00, 0x1234, 0],
        };
        let (info, vertices) = pack(Cloud {
            origin: [10.0, 20.0, 30.0],
            min: [9.0, 19.0, 29.0],
            max: [11.0, 21.0, 31.0],
            total: 9,
            has_color: true,
            time_origin: None,
            points: vec![point(40, -1.0), point(7, 1.0)],
        });
        assert_eq!(info.lines, [7, 40]);
        assert_eq!((info.min, info.max), ([-1.0; 3], [1.0; 3]));
        assert_eq!((info.shown, info.total, info.max_return), (2, 9, 2));
        assert_eq!(info.height, (-1.0, 1.0));
        assert_eq!(vertices[0].attr, 700 | 1 << 16 | 2 << 24);
        assert_eq!(vertices[1].attr, 700 | 2 << 24);
        assert_eq!(vertices[0].rgba, [0xff, 0x12, 0, 255]);
        assert_eq!(size_of::<Vertex>(), 20);
    }
}
