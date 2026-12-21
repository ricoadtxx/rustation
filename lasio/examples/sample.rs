//! Writes small synthetic clouds for opening in third-party viewers.
//! Usage: `sample <out folder>`; writes sample6.las, sample6.laz and sample7.las.

use std::error::Error;
use std::path::Path;

use rustation_lasio::{Options, Point, Writer};
use rustation_time::GpsTime;

/// WGS 84 / UTM zone 48S (EPSG:32748), OGC WKT 1.
const WKT: &str = "PROJCS[\"WGS 84 / UTM zone 48S\",GEOGCS[\"WGS 84\",DATUM[\"WGS_1984\",SPHEROID[\"WGS 84\",6378137,298.257223563,AUTHORITY[\"EPSG\",\"7030\"]],AUTHORITY[\"EPSG\",\"6326\"]],PRIMEM[\"Greenwich\",0,AUTHORITY[\"EPSG\",\"8901\"]],UNIT[\"degree\",0.0174532925199433,AUTHORITY[\"EPSG\",\"9122\"]],AUTHORITY[\"EPSG\",\"4326\"]],PROJECTION[\"Transverse_Mercator\"],PARAMETER[\"latitude_of_origin\",0],PARAMETER[\"central_meridian\",105],PARAMETER[\"scale_factor\",0.9996],PARAMETER[\"false_easting\",500000],PARAMETER[\"false_northing\",10000000],UNIT[\"metre\",1,AUTHORITY[\"EPSG\",\"9001\"]],AXIS[\"Easting\",EAST],AXIS[\"Northing\",NORTH],AUTHORITY[\"EPSG\",\"32748\"]]";
const ORIGIN: [f64; 2] = [690_000.0, 9_300_000.0];
/// GPST ns of week 2449, second 527846 (a Wednesday in December 2026).
const T0_NS: i64 = 1_481_683_046_000_000_000;

/// A 100 m x 100 m sloping ground plane, a 10 m x 10 m x 6 m building and a 5 m tree.
fn cloud(color: bool) -> Vec<Point> {
    let mut pts = Vec::new();
    let mut add = |x: f64, y: f64, z: f64, ret: u8, nret: u8, rgb: [u16; 3]| {
        let i = pts.len() as i64;
        pts.push(Point {
            x: ORIGIN[0] + x,
            y: ORIGIN[1] + y,
            z,
            gps_time: GpsTime::from_ns(T0_NS + i * 100_000),
            intensity: 1000 + (i % 200) as u16,
            return_number: ret,
            number_of_returns: nret,
            scan_angle_rad: (x - 50.0) / 500.0,
            point_source_id: 1,
            rgb: color.then_some(rgb),
        });
    };
    for ix in 0..100 {
        for iy in 0..100 {
            let (x, y) = (f64::from(ix), f64::from(iy));
            add(x, y, 50.0 + 0.02 * x, 1, 1, [20_000, 40_000, 15_000]);
        }
    }
    for ix in 0..10 {
        for iy in 0..10 {
            let (x, y) = (20.0 + f64::from(ix), 30.0 + f64::from(iy));
            add(x, y, 56.4 + 0.02 * x, 1, 1, [50_000, 20_000, 20_000]);
        }
    }
    for k in 0..200 {
        let a = f64::from(k) * 0.7;
        let r = 0.5 + f64::from(k % 20) * 0.1;
        let z = 51.0 + f64::from(k % 50) * 0.1;
        add(
            70.0 + r * a.cos(),
            60.0 + r * a.sin(),
            z,
            1,
            2,
            [10_000, 55_000, 10_000],
        );
        add(
            70.0 + r * a.cos(),
            60.0 + r * a.sin(),
            z - 3.0,
            2,
            2,
            [10_000, 30_000, 10_000],
        );
    }
    pts
}

fn write(path: &Path, color: bool) -> Result<(), Box<dyn Error>> {
    let mut w = Writer::create(
        path,
        Options {
            color,
            offset_m: [ORIGIN[0], ORIGIN[1], 0.0],
            wkt: WKT.to_string(),
            creation_date: (2026, 355),
        },
    )?;
    for p in cloud(color) {
        w.write(&p)?;
    }
    let s = w.finish()?;
    println!("{}: {} points", path.display(), s.points);
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let dir = std::env::args()
        .nth(1)
        .ok_or("usage: sample <out folder>")?;
    let dir = Path::new(&dir);
    std::fs::create_dir_all(dir)?;
    write(&dir.join("sample6.las"), false)?;
    write(&dir.join("sample6.laz"), false)?;
    write(&dir.join("sample7.las"), true)?;
    Ok(())
}
