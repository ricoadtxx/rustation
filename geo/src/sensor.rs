//! Lidar return (range, azimuth, elevation) to sensor-frame Cartesian.
use crate::frame::{Sensor, Vec3};

/// Hesai sensor frame: Z spin axis up, azimuth 0 along +Y and positive clockwise seen from above
/// (towards +X), elevation positive up. The X direction is an assumption (right-handed), see `docs/frames.md`.
pub fn hesai_point(range_m: f64, azimuth_rad: f64, elevation_rad: f64) -> Vec3<Sensor> {
    let horizontal = range_m * elevation_rad.cos();
    Vec3::new(
        horizontal * azimuth_rad.sin(),
        horizontal * azimuth_rad.cos(),
        range_m * elevation_rad.sin(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tolerance::EXAMPLE_M;
    use std::f64::consts::FRAC_PI_2;

    fn close(v: Vec3<Sensor>, x: f64, y: f64, z: f64) {
        assert!((v.x() - x).abs() < EXAMPLE_M, "x {v:?}");
        assert!((v.y() - y).abs() < EXAMPLE_M, "y {v:?}");
        assert!((v.z() - z).abs() < EXAMPLE_M, "z {v:?}");
    }

    #[test]
    fn azimuth_zero_is_plus_y() {
        close(hesai_point(10.0, 0.0, 0.0), 0.0, 10.0, 0.0);
    }

    #[test]
    fn azimuth_90_is_plus_x() {
        close(hesai_point(10.0, FRAC_PI_2, 0.0), 10.0, 0.0, 0.0);
    }

    #[test]
    fn elevation_90_is_plus_z() {
        close(hesai_point(10.0, 0.3, FRAC_PI_2), 0.0, 0.0, 10.0);
    }
}
