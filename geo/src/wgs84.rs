//! WGS84 ellipsoid: geodetic <-> ECEF and the NED -> ECEF rotation.
use nalgebra::{Matrix3, Vector3};

use crate::frame::{Ecef, Ned, Rot, Vec3};

/// Semi-major axis, metres.
pub const A: f64 = 6_378_137.0;
/// Flattening.
pub const F: f64 = 1.0 / 298.257_223_563;
/// Semi-minor axis, metres.
pub const B: f64 = A * (1.0 - F);
/// First eccentricity squared.
pub const E2: f64 = F * (2.0 - F);

/// Fixed iteration count of `ecef_to_geodetic`: the error shrinks by about e^2 = 0.0067 per step,
/// so 8 steps from the starting guess (error < 1e-2 rad) reach the f64 floor.
const ITERATIONS: usize = 8;

/// Geodetic position: latitude and longitude in radians, ellipsoidal height in metres.
#[derive(Debug, Clone, Copy)]
pub struct Geodetic {
    pub lat_rad: f64,
    pub lon_rad: f64,
    pub h_m: f64,
}

impl Geodetic {
    pub fn to_ecef(&self) -> Vec3<Ecef> {
        let (sin_lat, cos_lat) = self.lat_rad.sin_cos();
        let (sin_lon, cos_lon) = self.lon_rad.sin_cos();
        let n = A / (1.0 - E2 * sin_lat * sin_lat).sqrt();
        Vec3::new(
            (n + self.h_m) * cos_lat * cos_lon,
            (n + self.h_m) * cos_lat * sin_lon,
            (n * (1.0 - E2) + self.h_m) * sin_lat,
        )
    }
}

/// Fixed-count fixed-point iteration on latitude. Height uses `p/cos` near the equator and `z/sin` near the
/// poles, so the polar axis (p = 0) gives no NaN. Longitude on the polar axis is 0 by `atan2(0, 0)`.
pub fn ecef_to_geodetic(p: &Vec3<Ecef>) -> Geodetic {
    let (x, y, z) = (p.x(), p.y(), p.z());
    let rho = x.hypot(y);
    let mut lat = z.atan2(rho * (1.0 - E2));
    let mut h = 0.0;
    for _ in 0..ITERATIONS {
        let (sin_lat, cos_lat) = lat.sin_cos();
        let n = A / (1.0 - E2 * sin_lat * sin_lat).sqrt();
        h = if cos_lat.abs() > sin_lat.abs() {
            rho / cos_lat - n
        } else {
            z / sin_lat - n * (1.0 - E2)
        };
        lat = (z + E2 * n * sin_lat).atan2(rho);
    }
    Geodetic {
        lat_rad: lat,
        lon_rad: y.atan2(x),
        h_m: h,
    }
}

impl Rot<Ned, Ecef> {
    /// `R_ne` at (lat, lon) in radians: columns are the N, E, D unit vectors in ECEF.
    pub fn at(lat_rad: f64, lon_rad: f64) -> Self {
        let (sin_lat, cos_lat) = lat_rad.sin_cos();
        let (sin_lon, cos_lon) = lon_rad.sin_cos();
        let north = Vector3::new(-sin_lat * cos_lon, -sin_lat * sin_lon, cos_lat);
        let east = Vector3::new(-sin_lon, cos_lon, 0.0);
        let down = Vector3::new(-cos_lat * cos_lon, -cos_lat * sin_lon, -sin_lat);
        Self::from_matrix(Matrix3::from_columns(&[north, east, down]))
    }
}

/// Ellipsoidal height from the SBG EKF altitude (MSL) and the geoid undulation, metres.
pub fn ellipsoid_height(alt_msl_m: f64, undulation_m: f64) -> f64 {
    alt_msl_m + undulation_m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tolerance::{
        EXAMPLE_M, ROTATION, ROUNDTRIP_ANGLE_RAD, ROUNDTRIP_LON_RAD, ROUNDTRIP_M,
    };
    use proptest::prelude::*;
    use std::f64::consts::{FRAC_PI_2, PI};

    fn geo(lat_deg: f64, lon_deg: f64, h_m: f64) -> Geodetic {
        Geodetic {
            lat_rad: lat_deg.to_radians(),
            lon_rad: lon_deg.to_radians(),
            h_m,
        }
    }

    fn dist(a: &Vec3<Ecef>, b: &Vec3<Ecef>) -> f64 {
        (*a - *b).norm()
    }

    #[test]
    fn origin_is_semi_major_axis() {
        let p = geo(0.0, 0.0, 0.0).to_ecef();
        assert!(
            (p.x() - A).abs() < EXAMPLE_M && p.y().abs() < EXAMPLE_M && p.z().abs() < EXAMPLE_M
        );
    }

    #[test]
    fn north_pole_is_semi_minor_axis() {
        let p = geo(90.0, 0.0, 0.0).to_ecef();
        assert!(
            p.x().abs() < EXAMPLE_M && p.y().abs() < EXAMPLE_M && (p.z() - B).abs() < EXAMPLE_M
        );
    }

    #[test]
    fn jakarta_point_matches_textbook_formula() {
        let (lat, lon, h) = (-6.2_f64.to_radians(), 106.8_f64.to_radians(), 50.0);
        // Independent form: N from the prime-vertical radius with b/a ratio instead of e^2.
        let ba = B / A;
        let n = A * A / (A * A * lat.cos().powi(2) + B * B * lat.sin().powi(2)).sqrt();
        let want = [
            (n + h) * lat.cos() * lon.cos(),
            (n + h) * lat.cos() * lon.sin(),
            (n * ba * ba + h) * lat.sin(),
        ];
        let p = Geodetic {
            lat_rad: lat,
            lon_rad: lon,
            h_m: h,
        }
        .to_ecef();
        assert!((p.x() - want[0]).abs() < EXAMPLE_M);
        assert!((p.y() - want[1]).abs() < EXAMPLE_M);
        assert!((p.z() - want[2]).abs() < EXAMPLE_M);
    }

    #[test]
    fn edge_cases_roundtrip() {
        for &(lat, lon, h) in &[
            (90.0, 0.0, 0.0),
            (-90.0, 0.0, 100.0),
            (90.0, 123.0, -500.0),
            (0.0, 180.0, 0.0),
            (0.0, -180.0, 0.0),
            (0.0, 0.0, 0.0),
            (-6.2, 106.8, 50.0),
            (-33.9, -70.6, -400.0),
            (45.0, -179.999, 20_000.0),
        ] {
            let p = geo(lat, lon, h).to_ecef();
            let g = ecef_to_geodetic(&p);
            assert!(g.h_m.is_finite() && g.lat_rad.is_finite() && g.lon_rad.is_finite());
            assert!(dist(&g.to_ecef(), &p) < ROUNDTRIP_M, "{lat} {lon} {h}");
            assert!(
                (g.h_m - h).abs() < ROUNDTRIP_M,
                "{lat} {lon} {h}: h {}",
                g.h_m
            );
        }
    }

    #[test]
    fn polar_axis_has_no_nan() {
        for z in [B + 10.0, -B - 10.0, B, -B] {
            let g = ecef_to_geodetic(&Vec3::new(0.0, 0.0, z));
            assert!((g.lat_rad.abs() - FRAC_PI_2).abs() < ROUNDTRIP_ANGLE_RAD);
            assert!((g.h_m - (z.abs() - B)).abs() < ROUNDTRIP_M);
        }
    }

    #[test]
    fn ellipsoid_height_adds_undulation() {
        assert!((ellipsoid_height(100.0, -25.5) - 74.5).abs() < EXAMPLE_M);
    }

    #[test]
    fn r_ne_columns_at_a_known_point() {
        // At (0, 0): N = +Z, E = +Y, D = -X.
        let m = Rot::<Ned, Ecef>::at(0.0, 0.0).matrix();
        let want = Matrix3::new(0.0, 0.0, -1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0);
        assert!((m - want).amax() < ROTATION);
    }

    proptest! {
        #[test]
        fn geodetic_ecef_roundtrip(lat in -90.0f64..=90.0, lon in -180.0f64..=180.0, h in -500.0f64..=20_000.0) {
            let g0 = geo(lat, lon, h);
            let p = g0.to_ecef();
            let g = ecef_to_geodetic(&p);
            prop_assert!(dist(&g.to_ecef(), &p) < ROUNDTRIP_M);
            prop_assert!((g.lat_rad - g0.lat_rad).abs() < ROUNDTRIP_ANGLE_RAD);
            prop_assert!((g.h_m - h).abs() < ROUNDTRIP_M);
            if lat.abs() < 89.9 {
                let dlon = (g.lon_rad - g0.lon_rad).rem_euclid(2.0 * PI);
                prop_assert!(dlon.min(2.0 * PI - dlon) < ROUNDTRIP_LON_RAD);
            }
        }

        #[test]
        fn r_ne_is_orthonormal_with_down_direction(lat in -90.0f64..=90.0, lon in -180.0f64..=180.0) {
            let (lat, lon) = (lat.to_radians(), lon.to_radians());
            let r = Rot::<Ned, Ecef>::at(lat, lon);
            let m = r.matrix();
            prop_assert!((m.transpose() * m - Matrix3::identity()).amax() < ROTATION);
            prop_assert!((m.determinant() - 1.0).abs() < ROTATION);
            let down = r * Vec3::<Ned>::new(0.0, 0.0, 1.0);
            prop_assert!((down.x() + lat.cos() * lon.cos()).abs() < ROTATION);
            prop_assert!((down.y() + lat.cos() * lon.sin()).abs() < ROTATION);
            prop_assert!((down.z() + lat.sin()).abs() < ROTATION);
        }
    }
}
