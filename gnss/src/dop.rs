//! Dilution of precision from the satellite directions at one epoch.

use nalgebra::{Matrix4, Vector4};

use crate::tolerance::DOP_MIN_EIGEN_RATIO;

/// Dilution of precision, local east-north-up, one receiver clock.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dop {
    /// Position and clock.
    pub gdop: f64,
    /// Position.
    pub pdop: f64,
    /// East and north.
    pub hdop: f64,
    /// Up.
    pub vdop: f64,
    /// Clock.
    pub tdop: f64,
}

/// DOP of the satellites at `(azimuth, elevation)` in radians, one entry per satellite (not per
/// frequency). A single receiver clock is estimated: no inter-system offsets, so with several
/// constellations the values are slightly optimistic. `None` with fewer than 4 satellites, a
/// non-finite angle or a singular geometry.
pub fn dop(azel_rad: &[(f64, f64)]) -> Option<Dop> {
    if azel_rad.len() < 4 {
        return None;
    }
    let mut n = Matrix4::<f64>::zeros();
    for &(az, el) in azel_rad {
        let row = Vector4::new(-el.cos() * az.sin(), -el.cos() * az.cos(), -el.sin(), 1.0);
        n += row * row.transpose();
    }
    if n.iter().any(|v| !v.is_finite()) {
        return None;
    }
    let eigen = n.symmetric_eigenvalues();
    if eigen.min() <= eigen.max() * DOP_MIN_EIGEN_RATIO {
        return None;
    }
    let q = n.try_inverse()?;
    let (e, n, u, t) = (q[(0, 0)], q[(1, 1)], q[(2, 2)], q[(3, 3)]);
    Some(Dop {
        gdop: (e + n + u + t).sqrt(),
        pdop: (e + n + u).sqrt(),
        hdop: (e + n).sqrt(),
        vdop: u.sqrt(),
        tdop: t.sqrt(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deg(v: &[(f64, f64)]) -> Vec<(f64, f64)> {
        v.iter()
            .map(|&(a, e)| (a.to_radians(), e.to_radians()))
            .collect()
    }

    #[test]
    fn zenith_and_three_on_the_horizon() {
        // By hand: Q = diag(2/3, 2/3) for east, north; the up-clock block [[1,-1],[-1,4]]
        // inverts to 1/3 [[4,1],[1,1]].
        let d = dop(&deg(&[(0.0, 90.0), (0.0, 0.0), (120.0, 0.0), (240.0, 0.0)])).unwrap();
        for (got, sq) in [
            (d.hdop, 4.0 / 3.0),
            (d.vdop, 4.0 / 3.0),
            (d.pdop, 8.0 / 3.0),
            (d.tdop, 1.0 / 3.0),
            (d.gdop, 3.0),
        ] {
            assert!((got - f64::sqrt(sq)).abs() < 1e-12, "{got} {sq}");
        }
    }

    #[test]
    fn no_value_without_geometry() {
        assert!(dop(&deg(&[(0.0, 90.0), (0.0, 0.0), (120.0, 0.0)])).is_none());
        // same elevation: up and clock cannot be separated
        let cone = deg(&[(0.0, 30.0), (90.0, 30.0), (180.0, 30.0), (270.0, 30.0)]);
        assert!(dop(&cone).is_none());
        assert!(dop(&deg(&[(10.0, 40.0); 6])).is_none());
        assert!(dop(&[(f64::NAN, 0.0); 4]).is_none());
    }
}
