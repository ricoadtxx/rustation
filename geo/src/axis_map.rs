//! The 24 proper signed axis permutations (`R_nominal` of the lidar mounting) and the mounting rotation.
use nalgebra::Matrix3;

use crate::frame::{Body, Rot, Sensor, rpy_quaternion};

/// Error of the `geo` crate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GeoError {
    /// Not a signed permutation matrix (entries in {-1, 0, 1}, one nonzero per row and column).
    NotSignedPermutation,
    /// A signed permutation with determinant -1 (a mirror, not a rotation).
    Mirror,
    /// UTM zone outside 1..=60.
    BadUtmZone(u8),
}

impl std::fmt::Display for GeoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NotSignedPermutation => "matrix is not a signed permutation matrix",
            Self::Mirror => "signed permutation has determinant -1 (not a rotation)",
            Self::BadUtmZone(z) => return write!(f, "UTM zone {z} is outside 1..=60"),
        })
    }
}
impl std::error::Error for GeoError {}

/// A signed permutation matrix with determinant +1: `v_body = M * v_sensor`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AxisMap([[i8; 3]; 3]);

const fn det(m: &[[i8; 3]; 3]) -> i32 {
    let m = [
        [m[0][0] as i32, m[0][1] as i32, m[0][2] as i32],
        [m[1][0] as i32, m[1][1] as i32, m[1][2] as i32],
        [m[2][0] as i32, m[2][1] as i32, m[2][2] as i32],
    ];
    m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
        - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
        + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
}

const fn build_all() -> [AxisMap; 24] {
    let perms = [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ];
    let mut out = [AxisMap([[0; 3]; 3]); 24];
    let mut n = 0;
    let mut p = 0;
    while p < 6 {
        let mut s = 0;
        while s < 8 {
            let mut m = [[0i8; 3]; 3];
            let mut i = 0;
            while i < 3 {
                m[i][perms[p][i]] = if (s >> i) & 1 == 1 { -1 } else { 1 };
                i += 1;
            }
            if det(&m) == 1 {
                out[n] = AxisMap(m);
                n += 1;
            }
            s += 1;
        }
        p += 1;
    }
    out
}

impl AxisMap {
    /// All 24 maps. Order: row permutation (lexicographic over the column index of each row's nonzero entry),
    /// then sign bits (bit i set = row i negative) counting up; mirrors skipped. `ALL[0]` is the identity.
    pub const ALL: [AxisMap; 24] = build_all();

    pub fn from_matrix(m: [[i8; 3]; 3]) -> Result<Self, GeoError> {
        let abs = |i: usize, j: usize| i32::from(m[i][j].unsigned_abs());
        let ok_entries = m.iter().flatten().all(|v| matches!(v, -1..=1));
        let rows = (0..3).all(|i| (0..3).map(|j| abs(i, j)).sum::<i32>() == 1);
        let cols = (0..3).all(|j| (0..3).map(|i| abs(i, j)).sum::<i32>() == 1);
        if !(ok_entries && rows && cols) {
            return Err(GeoError::NotSignedPermutation);
        }
        if det(&m) != 1 {
            return Err(GeoError::Mirror);
        }
        Ok(Self(m))
    }

    pub fn to_rot(&self) -> Rot<Sensor, Body> {
        self.to_rot_from()
    }

    /// The same permutation read as `F` to body, for a sensor frame defined outside this crate
    /// (e.g. the camera).
    pub fn to_rot_from<F>(&self) -> Rot<F, Body> {
        Rot::from_matrix(Matrix3::from_fn(|i, j| f64::from(self.0[i][j])))
    }
}

impl Rot<Sensor, Body> {
    /// Mounting `R_bs = Rz(heading) * Ry(pitch) * Rx(roll) * R_nominal`, boresight `[roll, pitch, heading]` in radians.
    pub fn mounting(boresight_rad: [f64; 3], nominal: AxisMap) -> Self {
        let [roll, pitch, heading] = boresight_rad;
        Rot::from_unit_quaternion(rpy_quaternion(roll, pitch, heading)) * nominal.to_rot()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tolerance::ROTATION;
    use std::collections::HashSet;

    #[test]
    fn all_24_distinct_proper_and_orthonormal() {
        let set: HashSet<_> = AxisMap::ALL.iter().map(|m| m.0).collect();
        assert_eq!(set.len(), 24);
        assert_eq!(AxisMap::ALL[0].0, [[1, 0, 0], [0, 1, 0], [0, 0, 1]]);
        for m in AxisMap::ALL {
            let r = m.to_rot().matrix();
            assert!((r.determinant() - 1.0).abs() < ROTATION);
            assert!((r * r.transpose() - Matrix3::identity()).amax() < ROTATION);
            assert_eq!(AxisMap::from_matrix(m.0), Ok(m));
        }
    }

    #[test]
    fn rejects_mirror_and_non_permutation() {
        assert_eq!(
            AxisMap::from_matrix([[-1, 0, 0], [0, 1, 0], [0, 0, 1]]),
            Err(GeoError::Mirror)
        );
        assert_eq!(
            AxisMap::from_matrix([[0, 1, 0], [1, 0, 0], [0, 0, 1]]),
            Err(GeoError::Mirror)
        );
        assert_eq!(
            AxisMap::from_matrix([[1, 1, 0], [0, 1, 0], [0, 0, 1]]),
            Err(GeoError::NotSignedPermutation)
        );
        assert_eq!(
            AxisMap::from_matrix([[1, 0, 0], [1, 0, 0], [0, 0, 1]]),
            Err(GeoError::NotSignedPermutation)
        );
        assert_eq!(
            AxisMap::from_matrix([[2, 0, 0], [0, 1, 0], [0, 0, 1]]),
            Err(GeoError::NotSignedPermutation)
        );
        assert_eq!(
            AxisMap::from_matrix([[0; 3]; 3]),
            Err(GeoError::NotSignedPermutation)
        );
    }

    #[test]
    fn mounting_with_zero_boresight_is_the_axis_map() {
        for m in AxisMap::ALL {
            let r = Rot::<Sensor, Body>::mounting([0.0; 3], m).matrix();
            assert!((r - m.to_rot().matrix()).amax() < ROTATION);
        }
    }

    #[test]
    fn mounting_applies_boresight_after_the_axis_map() {
        // Nominal: sensor x -> body y, sensor y -> body -x (rotation of -90 deg about z... det +1).
        let nominal = AxisMap::from_matrix([[0, -1, 0], [1, 0, 0], [0, 0, 1]]).unwrap();
        // Boresight heading +90 deg: Rz(90) maps body x -> body y.
        let r = Rot::<Sensor, Body>::mounting([0.0, 0.0, std::f64::consts::FRAC_PI_2], nominal);
        // Sensor +Y -> nominal gives body (-1, 0, 0) -> Rz(90) gives (0, -1, 0).
        let v = r * crate::Vec3::<Sensor>::new(0.0, 1.0, 0.0);
        assert!(v.x().abs() < ROTATION && (v.y() + 1.0).abs() < ROTATION && v.z().abs() < ROTATION);
    }
}
