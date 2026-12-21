//! WGS84 UTM by the 6th-order Krueger series (Karney 2011, "Transverse Mercator with an accuracy of
//! a few nanometers"). Radians and metres inside; degrees only for zone arithmetic and WKT.
use crate::axis_map::GeoError;
use crate::wgs84::{A, E2, F, Geodetic};

const K0: f64 = 0.9996;
const FALSE_EASTING_M: f64 = 500_000.0;
const FALSE_NORTHING_SOUTH_M: f64 = 10_000_000.0;
/// Fixed Newton step count of the inverse (determinism); the tests show convergence by 2-3 steps.
const NEWTON_STEPS: usize = 5;

const N: f64 = F / (2.0 - F);
const N2: f64 = N * N;
const N3: f64 = N2 * N;
const N4: f64 = N3 * N;
const N5: f64 = N4 * N;
const N6: f64 = N5 * N;
/// Rectifying radius, metres.
const A_R: f64 = A / (1.0 + N) * (1.0 + N2 / 4.0 + N4 / 64.0 + N6 / 256.0);
const ALPHA: [f64; 6] = [
    1.0 / 2.0 * N - 2.0 / 3.0 * N2 + 5.0 / 16.0 * N3 + 41.0 / 180.0 * N4 - 127.0 / 288.0 * N5
        + 7891.0 / 37800.0 * N6,
    13.0 / 48.0 * N2 - 3.0 / 5.0 * N3 + 557.0 / 1440.0 * N4 + 281.0 / 630.0 * N5
        - 1_983_433.0 / 1_935_360.0 * N6,
    61.0 / 240.0 * N3 - 103.0 / 140.0 * N4 + 15061.0 / 26880.0 * N5 + 167_603.0 / 181_440.0 * N6,
    49561.0 / 161_280.0 * N4 - 179.0 / 168.0 * N5 + 6_601_661.0 / 7_257_600.0 * N6,
    34729.0 / 80640.0 * N5 - 3_418_889.0 / 1_995_840.0 * N6,
    212_378_941.0 / 319_334_400.0 * N6,
];
const BETA: [f64; 6] = [
    1.0 / 2.0 * N - 2.0 / 3.0 * N2 + 37.0 / 96.0 * N3 - 1.0 / 360.0 * N4 - 81.0 / 512.0 * N5
        + 96199.0 / 604_800.0 * N6,
    1.0 / 48.0 * N2 + 1.0 / 15.0 * N3 - 437.0 / 1440.0 * N4 + 46.0 / 105.0 * N5
        - 1_118_711.0 / 3_870_720.0 * N6,
    17.0 / 480.0 * N3 - 37.0 / 840.0 * N4 - 209.0 / 4480.0 * N5 + 5569.0 / 90720.0 * N6,
    4397.0 / 161_280.0 * N4 - 11.0 / 504.0 * N5 - 830_251.0 / 7_257_600.0 * N6,
    4583.0 / 161_280.0 * N5 - 108_847.0 / 3_991_680.0 * N6,
    20_648_693.0 / 638_668_800.0 * N6,
];

/// `tau' = tan(phi')` (conformal latitude) from `tau = tan(phi)`.
fn taup_of(tau: f64) -> f64 {
    let e = E2.sqrt();
    let sigma = (e * (e * tau / tau.hypot(1.0)).atanh()).sinh();
    tau * sigma.hypot(1.0) - sigma * tau.hypot(1.0)
}

/// Solve `taup_of(tau) = taup` by `steps` Newton steps (Karney 2011, eq. 19-21).
fn solve_tau(taup: f64, steps: usize) -> f64 {
    let mut tau = taup / (1.0 - E2);
    for _ in 0..steps {
        let tp = taup_of(tau);
        let d = (1.0 - E2) * tp.hypot(1.0) * tau.hypot(1.0) / (1.0 + (1.0 - E2) * tau * tau);
        tau -= (tp - taup) / d;
    }
    tau
}

/// Angle wrapped to [-pi, pi).
fn wrap_pi(a: f64) -> f64 {
    (a + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI
}

/// Transverse Mercator forward on WGS84 about `lon0_rad`: (easting from the meridian, northing from the equator), metres.
pub(crate) fn tm_forward(lat_rad: f64, lon_rad: f64, lon0_rad: f64, k0: f64) -> (f64, f64) {
    let lam = wrap_pi(lon_rad - lon0_rad);
    let tp = taup_of(lat_rad.tan());
    let (sl, cl) = lam.sin_cos();
    let xip = tp.atan2(cl);
    let etap = (sl / tp.hypot(cl)).asinh();
    let (mut xi, mut eta) = (xip, etap);
    for (j, a) in ALPHA.iter().enumerate() {
        let m = 2.0 * (j + 1) as f64;
        xi += a * (m * xip).sin() * (m * etap).cosh();
        eta += a * (m * xip).cos() * (m * etap).sinh();
    }
    (k0 * A_R * eta, k0 * A_R * xi)
}

/// Inverse of `tm_forward`: returns (lat, lon) radians.
pub(crate) fn tm_inverse(x_m: f64, y_m: f64, lon0_rad: f64, k0: f64) -> (f64, f64) {
    let (xi, eta) = (y_m / (k0 * A_R), x_m / (k0 * A_R));
    let (mut xip, mut etap) = (xi, eta);
    for (j, b) in BETA.iter().enumerate() {
        let m = 2.0 * (j + 1) as f64;
        xip -= b * (m * xi).sin() * (m * eta).cosh();
        etap -= b * (m * xi).cos() * (m * eta).sinh();
    }
    let lam = etap.sinh().atan2(xip.cos());
    let taup = xip.sin() / etap.sinh().hypot(xip.cos());
    (
        solve_tau(taup, NEWTON_STEPS).atan(),
        wrap_pi(lon0_rad + lam),
    )
}

/// A WGS84 UTM zone and hemisphere.
// shortcut: no Norway/Svalbard zone exceptions, add them if flights there are needed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Utm {
    zone: u8,
    south: bool,
}

/// A UTM coordinate. `h_m` is the ellipsoidal height, passed through unchanged by `Utm`.
#[derive(Debug, Clone, Copy)]
pub struct UtmPoint {
    pub easting_m: f64,
    pub northing_m: f64,
    pub h_m: f64,
}

impl Utm {
    pub fn new(zone: u8, south: bool) -> Result<Utm, GeoError> {
        if (1..=60).contains(&zone) {
            Ok(Utm { zone, south })
        } else {
            Err(GeoError::BadUtmZone(zone))
        }
    }

    /// Zone from the longitude wrapped to [-180, 180) deg (so +180 is zone 1), hemisphere from the
    /// latitude sign (-0.0 is north). A NaN longitude gives zone 1; callers pass finite poses.
    pub fn for_geodetic(p: &Geodetic) -> Utm {
        let zone = ((wrap_pi(p.lon_rad).to_degrees() + 180.0) / 6.0).floor() as i64 + 1;
        Utm {
            zone: zone.clamp(1, 60) as u8,
            south: p.lat_rad < 0.0,
        }
    }

    pub fn zone(&self) -> u8 {
        self.zone
    }

    pub fn south(&self) -> bool {
        self.south
    }

    /// Central meridian, whole degrees.
    fn lon0_deg(&self) -> i32 {
        i32::from(self.zone) * 6 - 183
    }

    fn false_northing_m(&self) -> f64 {
        if self.south {
            FALSE_NORTHING_SOUTH_M
        } else {
            0.0
        }
    }

    pub fn forward(&self, p: &Geodetic) -> UtmPoint {
        let lon0 = f64::from(self.lon0_deg()).to_radians();
        let (x, y) = tm_forward(p.lat_rad, p.lon_rad, lon0, K0);
        UtmPoint {
            easting_m: FALSE_EASTING_M + x,
            northing_m: self.false_northing_m() + y,
            h_m: p.h_m,
        }
    }

    pub fn inverse(&self, p: &UtmPoint) -> Geodetic {
        let lon0 = f64::from(self.lon0_deg()).to_radians();
        let (lat, lon) = tm_inverse(
            p.easting_m - FALSE_EASTING_M,
            p.northing_m - self.false_northing_m(),
            lon0,
            K0,
        );
        Geodetic {
            lat_rad: lat,
            lon_rad: lon,
            h_m: p.h_m,
        }
    }

    pub fn epsg(&self) -> u32 {
        u32::from(self.zone) + if self.south { 32700 } else { 32600 }
    }

    /// OGC WKT 1 for the LAS header.
    pub fn wkt(&self) -> String {
        let hemi = if self.south { 'S' } else { 'N' };
        format!(
            "PROJCS[\"WGS 84 / UTM zone {zone}{hemi}\",GEOGCS[\"WGS 84\",DATUM[\"WGS_1984\",SPHEROID[\"WGS 84\",6378137,298.257223563,AUTHORITY[\"EPSG\",\"7030\"]],AUTHORITY[\"EPSG\",\"6326\"]],PRIMEM[\"Greenwich\",0,AUTHORITY[\"EPSG\",\"8901\"]],UNIT[\"degree\",0.0174532925199433,AUTHORITY[\"EPSG\",\"9122\"]],AUTHORITY[\"EPSG\",\"4326\"]],PROJECTION[\"Transverse_Mercator\"],PARAMETER[\"latitude_of_origin\",0],PARAMETER[\"central_meridian\",{cm}],PARAMETER[\"scale_factor\",0.9996],PARAMETER[\"false_easting\",500000],PARAMETER[\"false_northing\",{fn_}],UNIT[\"metre\",1,AUTHORITY[\"EPSG\",\"9001\"]],AXIS[\"Easting\",EAST],AXIS[\"Northing\",NORTH],AUTHORITY[\"EPSG\",\"{epsg}\"]]",
            zone = self.zone,
            cm = self.lon0_deg(),
            fn_ = if self.south { "10000000" } else { "0" },
            epsg = self.epsg(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tolerance::{EXAMPLE_M, NEWTON_REL, PUBLISHED_MM, TM_M, TM_SCALE_REL};
    use proptest::prelude::*;

    fn geo(lat_deg: f64, lon_deg: f64) -> Geodetic {
        Geodetic {
            lat_rad: lat_deg.to_radians(),
            lon_rad: lon_deg.to_radians(),
            h_m: 7.5,
        }
    }

    #[test]
    fn reference_subset_within_tolerance() {
        let text = include_str!("../../tests/fixtures/tmcoords-subset.txt");
        let (mut rows, mut fx, mut fy, mut ila, mut ilo) = (0, 0.0_f64, 0.0_f64, 0.0_f64, 0.0_f64);
        for line in text.lines().filter(|l| !l.starts_with('#')) {
            let v: Vec<f64> = line
                .split_whitespace()
                .map(|s| s.parse().unwrap())
                .collect();
            let (lat, lon) = (v[0].to_radians(), v[1].to_radians());
            let (x, y) = tm_forward(lat, lon, 0.0, K0);
            fx = fx.max((x - v[2]).abs());
            fy = fy.max((y - v[3]).abs());
            let (la, lo) = tm_inverse(v[2], v[3], 0.0, K0);
            ila = ila.max((la - lat).abs() * A);
            ilo = ilo.max((lo - lon).abs() * A * lat.cos());
            // TM is odd in latitude: the mirrored row is a southern-hemisphere reference.
            let (xs, ys) = tm_forward(-lat, lon, 0.0, K0);
            fx = fx.max((xs - v[2]).abs());
            fy = fy.max((ys + v[3]).abs());
            rows += 1;
        }
        println!("max forward dx {fx:e} dy {fy:e} m; inverse dlat {ila:e} dlon {ilo:e} m");
        assert_eq!(rows, 303);
        assert!(fx <= TM_M && fy <= TM_M && ila <= TM_M && ilo <= TM_M);
    }

    #[test]
    fn newton_converges_within_fixed_steps() {
        let mut worst = [0.0_f64; 3];
        for lat_deg in (-89..=89).step_by(2) {
            let tp = taup_of(f64::from(lat_deg).to_radians().tan());
            let t8 = solve_tau(tp, 8);
            for (w, steps) in worst.iter_mut().zip([1, 2, NEWTON_STEPS]) {
                *w = w.max(((solve_tau(tp, steps) - t8) / t8.hypot(1.0)).abs());
            }
        }
        println!(
            "newton worst relative diff to 8 steps: 1 {:e}, 2 {:e}, 5 {:e}",
            worst[0], worst[1], worst[2]
        );
        assert!(worst[2] < NEWTON_REL);
    }

    #[test]
    fn central_meridian_and_hemisphere_offsets() {
        let u = Utm::new(48, false).unwrap();
        let p = u.forward(&geo(0.0, 105.0));
        assert!((p.easting_m - 500_000.0).abs() < TM_M && p.northing_m.abs() < TM_M);
        assert!((p.h_m - 7.5).abs() < EXAMPLE_M);
        let s = Utm::new(48, true).unwrap().forward(&geo(0.0, 105.0));
        assert!((s.northing_m - 10_000_000.0).abs() < TM_M);
        let q = u.forward(&geo(30.0, 105.0));
        assert!((q.easting_m - 500_000.0).abs() < TM_M);
    }

    #[test]
    fn scale_on_equator_is_k0() {
        let d = 1e-6_f64.to_radians();
        let (x0, _) = tm_forward(0.0, 0.0, 0.0, K0);
        let (x1, _) = tm_forward(0.0, d, 0.0, K0);
        assert!(((x1 - x0) / (A * d) / K0 - 1.0).abs() < TM_SCALE_REL);
    }

    #[test]
    fn zone_selection() {
        let z = |lat: f64, lon: f64| Utm::for_geodetic(&geo(lat, lon));
        assert_eq!(z(0.0, -180.0).zone(), 1);
        assert_eq!(z(0.0, 0.0).zone(), 31);
        assert_eq!(z(0.0, 179.999).zone(), 60);
        assert_eq!(z(0.0, 180.0).zone(), 1);
        assert_eq!(z(0.0, 186.5).zone(), 2);
        assert_eq!(z(0.0, f64::NAN).zone(), 1);
        assert_eq!(z(-6.2, 106.8).zone(), 48);
        assert!(!z(-0.0, 0.0).south());
        assert!(z(-1e-12, 0.0).south());
    }

    #[test]
    fn epsg_and_zone_validation() {
        assert_eq!(Utm::new(48, true).unwrap().epsg(), 32748);
        assert_eq!(Utm::new(48, false).unwrap().epsg(), 32648);
        assert_eq!(Utm::new(0, false), Err(GeoError::BadUtmZone(0)));
        assert_eq!(Utm::new(61, true), Err(GeoError::BadUtmZone(61)));
    }

    #[test]
    fn wkt_matches_lasio_sample() {
        let src = include_str!("../../lasio/examples/sample.rs");
        let line = src
            .lines()
            .find(|l| l.starts_with("const WKT: &str = \""))
            .unwrap();
        let lit = &line["const WKT: &str = \"".len()..line.len() - 2];
        assert_eq!(Utm::new(48, true).unwrap().wkt(), lit.replace("\\\"", "\""));
        assert!(
            Utm::new(31, false)
                .unwrap()
                .wkt()
                .contains("\"false_northing\",0],")
        );
    }

    #[test]
    fn poles_have_no_nan() {
        for lat in [90.0_f64, -90.0] {
            for lon in [0.0_f64, 3.0, -9.0] {
                let p = tm_forward(lat.to_radians(), lon.to_radians(), 0.0, K0);
                assert!(p.0.is_finite() && p.1.is_finite(), "{lat} {lon}");
                let g = tm_inverse(p.0, p.1, 0.0, K0);
                assert!(g.0.is_finite() && g.1.is_finite());
            }
        }
        // Pole northing = k0 x WGS84 quarter meridian (10 001 965.729 m) = 9 997 964.943 m.
        let n = tm_forward(std::f64::consts::FRAC_PI_2, 0.0, 0.0, K0);
        assert!(n.0.abs() < TM_M && (n.1 - 9_997_964.943).abs() < PUBLISHED_MM);
    }

    #[test]
    fn inverse_longitude_stays_in_range() {
        let u = Utm::new(60, false).unwrap();
        let g = u.inverse(&u.forward(&geo(10.0, -179.0)));
        assert!(g.lon_rad.abs() <= std::f64::consts::PI);
        assert!((g.lon_rad - (-179.0_f64).to_radians()).abs() * A < TM_M);
    }

    proptest! {
        #[test]
        fn roundtrip(zone in 1u8..=60, dlon in -10.0f64..=10.0, lat in -84.0f64..=84.0) {
            let u = Utm::new(zone, lat < 0.0).unwrap();
            let g0 = geo(lat, f64::from(zone) * 6.0 - 183.0 + dlon);
            let g = u.inverse(&u.forward(&g0));
            prop_assert!((g.lat_rad - g0.lat_rad).abs() * A <= TM_M);
            prop_assert!(wrap_pi(g.lon_rad - g0.lon_rad).abs() * A * g0.lat_rad.cos() <= TM_M);
            prop_assert!((g.h_m - g0.h_m).abs() < EXAMPLE_M);
        }
    }
}
