//! Writes N synthetic points to a LAZ file to measure time and memory.
//! Usage: `stress [N] <out.laz>`; prints elapsed seconds and the point count only.

use std::error::Error;
use std::time::Instant;

use rustation_lasio::{Options, Point, Writer};
use rustation_time::GpsTime;

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (n, path) = match args.as_slice() {
        [path] => (50_000_000u64, path),
        [n, path] => (n.parse()?, path),
        _ => return Err("usage: stress [N] <out.laz>".into()),
    };
    let mut w = Writer::create(
        path,
        Options {
            color: false,
            offset_m: [500_000.0, 9_000_000.0, 0.0],
            wkt: "LOCAL_CS[\"stress\"]".to_string(),
            creation_date: (2026, 355),
        },
    )?;
    let start = Instant::now();
    for i in 0..n {
        let h = i
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        w.write(&Point {
            x: 500_000.0 + (h & 0xFFFF) as f64 * 0.01,
            y: 9_000_000.0 + ((h >> 16) & 0xFFFF) as f64 * 0.01,
            z: ((h >> 32) & 0x3FF) as f64 * 0.05,
            gps_time: GpsTime::from_ns(1_481_683_046_389_659_000 + i as i64 * 25_000),
            intensity: (h >> 48) as u16,
            return_number: 1,
            number_of_returns: 1,
            scan_angle_rad: 0.0,
            point_source_id: 1,
            rgb: None,
        })?;
    }
    let summary = w.finish()?;
    println!(
        "{:.1} s, {} points",
        start.elapsed().as_secs_f64(),
        summary.points
    );
    Ok(())
}
