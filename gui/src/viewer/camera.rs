//! Orbit camera. World is z-up with x east and y north, in metres from the cloud origin.
//! Everything is `f64` until the final matrix; clip depth is 0..1.

use std::f64::consts::{FRAC_PI_2, PI};

const FOV_Y: f64 = 0.8;
/// Radians per logical pixel of drag.
const ORBIT_RATE: f64 = 0.005;

/// Column-major 4 x 4 matrix.
pub type Mat4 = [[f64; 4]; 4];

#[derive(Debug, Clone, Copy)]
pub struct Camera {
    pub target: [f64; 3],
    pub yaw: f64,
    pub pitch: f64,
    pub distance: f64,
    /// Radius of the fitted bounds; scales the zoom limits and the far plane.
    radius: f64,
}

impl Default for Camera {
    fn default() -> Self {
        let mut camera = Self {
            target: [0.0; 3],
            yaw: 0.0,
            pitch: 0.0,
            distance: 100.0,
            radius: 1.0,
        };
        camera.perspective();
        camera
    }
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

impl Camera {
    /// Right, up, and back (target to eye) unit vectors.
    fn basis(&self) -> [[f64; 3]; 3] {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        [
            [-sy, cy, 0.0],
            [-sp * cy, -sp * sy, cp],
            [cp * cy, cp * sy, sp],
        ]
    }

    /// Looks straight down, north up and east right.
    pub fn top(&mut self) {
        self.yaw = -FRAC_PI_2;
        self.pitch = FRAC_PI_2;
    }

    /// Looks north-east and down.
    pub fn perspective(&mut self) {
        self.yaw = -0.7 * PI;
        self.pitch = 0.6;
    }

    /// Centres the box and backs off until its bounding sphere is inside the view.
    pub fn fit(&mut self, min: [f64; 3], max: [f64; 3], aspect: f64) {
        self.target = std::array::from_fn(|i| (min[i] + max[i]) / 2.0);
        let half: [f64; 3] = std::array::from_fn(|i| (max[i] - min[i]) / 2.0);
        self.radius = dot(half, half).sqrt().max(1.0);
        let tan_v = (FOV_Y / 2.0).tan();
        // The narrower of the vertical and horizontal half angles limits the fit.
        let half_angle = (tan_v * aspect.min(1.0)).atan();
        self.distance = self.radius / half_angle.sin();
    }

    pub fn orbit(&mut self, dx: f64, dy: f64) {
        self.yaw -= dx * ORBIT_RATE;
        self.pitch = (self.pitch + dy * ORBIT_RATE).clamp(-FRAC_PI_2, FRAC_PI_2);
    }

    /// Moves the scene with the pointer. `dx`, `dy` and `height` are in logical pixels.
    pub fn pan(&mut self, dx: f64, dy: f64, height: f64) {
        let per_pixel = 2.0 * self.distance * (FOV_Y / 2.0).tan() / height.max(1.0);
        let [r, u, _] = self.basis();
        for i in 0..3 {
            self.target[i] += (-dx * r[i] + dy * u[i]) * per_pixel;
        }
    }

    /// Positive `scroll` (wheel up) moves closer.
    pub fn zoom(&mut self, scroll: f64) {
        self.distance = (self.distance * (-scroll * 0.002).exp())
            .clamp(self.radius * 0.001, self.radius * 20.0);
    }

    /// Metres that fill the height of the view at the target's distance.
    pub fn view_height_m(&self) -> f64 {
        2.0 * self.distance * (FOV_Y / 2.0).tan()
    }

    /// View-projection for a viewport of `aspect` = width / height.
    pub fn view_proj(&self, aspect: f64) -> Mat4 {
        let [r, u, b] = self.basis();
        let eye: [f64; 3] = std::array::from_fn(|i| self.target[i] + b[i] * self.distance);
        let t = [-dot(r, eye), -dot(u, eye), -dot(b, eye)];
        let f = 1.0 / (FOV_Y / 2.0).tan();
        let near = self.distance * 0.01;
        let far = self.distance * 2.0 + self.radius * 20.0;
        let a = far / (near - far);
        std::array::from_fn(|c| {
            let v = if c < 3 {
                [r[c], u[c], b[c], 0.0]
            } else {
                [t[0], t[1], t[2], 1.0]
            };
            [
                f / aspect * v[0],
                f * v[1],
                a * v[2] + a * near * v[3],
                -v[2],
            ]
        })
    }
}

/// `m` for points relative to another origin, at `by` from the one `m` is about.
pub fn translate(mut m: Mat4, by: [f64; 3]) -> Mat4 {
    m[3] = std::array::from_fn(|r| m[0][r] * by[0] + m[1][r] * by[1] + m[2][r] * by[2] + m[3][r]);
    m
}

/// Re-maps the matrix of a widget to the part of it that is on screen, because the GPU
/// viewport cannot extend beyond the screen. Rectangles are `[left, top, width, height]`.
pub fn crop(m: Mat4, full: [f64; 4], visible: [f64; 4]) -> [[f32; 4]; 4] {
    let [fx, fy, fw, fh] = full;
    let [vx, vy, vw, vh] = visible;
    let (sx, sy) = (fw / vw, fh / vh);
    let ox = (2.0 * (fx - vx) + fw) / vw - 1.0;
    // NDC y points up, screen y down.
    let oy = 1.0 - (2.0 * (fy - vy) + fh) / vh;
    m.map(|c| {
        [
            (sx * c[0] + ox * c[3]) as f32,
            (sy * c[1] + oy * c[3]) as f32,
            c[2] as f32,
            c[3] as f32,
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Normalised device coordinates of a world point.
    fn project(m: Mat4, p: [f64; 3]) -> [f64; 3] {
        let c: [f64; 4] =
            std::array::from_fn(|r| m[0][r] * p[0] + m[1][r] * p[1] + m[2][r] * p[2] + m[3][r]);
        assert!(c[3] > 0.0, "behind the eye");
        [c[0] / c[3], c[1] / c[3], c[2] / c[3]]
    }

    #[test]
    fn target_projects_to_the_centre() {
        let mut cam = Camera::default();
        cam.fit([-90.0, -40.0, -5.0], [110.0, 60.0, 15.0], 1.6);
        cam.orbit(123.0, -40.0);
        let p = project(cam.view_proj(1.6), cam.target);
        assert!(p[0].abs() < 1e-9 && p[1].abs() < 1e-9);
        assert!(p[2] > 0.0 && p[2] < 1.0);
    }

    #[test]
    fn top_view_has_north_up_and_east_right() {
        let mut cam = Camera::default();
        cam.fit([-50.0; 3], [50.0; 3], 1.0);
        cam.top();
        let m = cam.view_proj(1.0);
        let east = project(m, [10.0, 0.0, 0.0]);
        let north = project(m, [0.0, 10.0, 0.0]);
        assert!(east[0] > 0.01 && east[1].abs() < 1e-9, "{east:?}");
        assert!(north[1] > 0.01 && north[0].abs() < 1e-9, "{north:?}");
        // Higher is nearer to the eye.
        assert!(project(m, [0.0, 0.0, 10.0])[2] < project(m, [0.0; 3])[2]);
    }

    #[test]
    fn side_view_is_not_mirrored() {
        // Looking north: east is right, up is up.
        let mut cam = Camera {
            yaw: -FRAC_PI_2,
            pitch: 0.0,
            ..Camera::default()
        };
        cam.fit([-50.0; 3], [50.0; 3], 1.0);
        let m = cam.view_proj(1.0);
        assert!(project(m, [10.0, 0.0, 0.0])[0] > 0.01);
        assert!(project(m, [0.0, 0.0, 10.0])[1] > 0.01);
    }

    #[test]
    fn fit_contains_the_bounds() {
        let (min, max) = ([-300.0, -20.0, -10.0], [500.0, 80.0, 40.0]);
        for aspect in [0.2, 1.0, 3.0] {
            for top in [false, true] {
                let mut cam = Camera::default();
                if top {
                    cam.top();
                }
                cam.fit(min, max, aspect);
                let m = cam.view_proj(aspect);
                for i in 0..8 {
                    let corner =
                        std::array::from_fn(|k| if i >> k & 1 == 0 { min[k] } else { max[k] });
                    let p = project(m, corner);
                    assert!(p[0].abs() <= 1.0 && p[1].abs() <= 1.0, "{aspect} {p:?}");
                    assert!(p[2] > 0.0 && p[2] < 1.0);
                }
            }
        }
    }

    #[test]
    fn clouds_of_different_origins_meet_on_screen() {
        let mut cam = Camera::default();
        cam.fit([-200.0; 3], [200.0; 3], 1.5);
        let scene = [500_000.0, 1_000_000.0, 100.0];
        let world = [500_040.0, 1_000_070.0, 112.0];
        let through = |origin: [f64; 3]| {
            let by = std::array::from_fn(|i| origin[i] - scene[i]);
            let local = std::array::from_fn(|i| world[i] - origin[i]);
            project(translate(cam.view_proj(1.5), by), local)
        };
        let direct = project(cam.view_proj(1.5), [40.0, 70.0, 12.0]);
        for origin in [scene, [500_150.0, 999_900.0, 130.0]] {
            let p = through(origin);
            assert!((0..3).all(|i| (p[i] - direct[i]).abs() < 1e-9), "{p:?}");
        }
    }

    #[test]
    fn crop_keeps_points_at_the_same_screen_position() {
        let mut cam = Camera::default();
        cam.fit([-10.0; 3], [10.0; 3], 2.0);
        let (full, visible) = ([-100.0, 50.0, 800.0, 400.0], [0.0, 50.0, 600.0, 300.0]);
        let screen = |ndc: [f64; 2], r: [f64; 4]| {
            [
                r[0] + (ndc[0] + 1.0) / 2.0 * r[2],
                r[1] + (1.0 - ndc[1]) / 2.0 * r[3],
            ]
        };
        let p = [3.0, -2.0, 1.0];
        let a = project(cam.view_proj(2.0), p);
        let cropped = crop(cam.view_proj(2.0), full, visible).map(|c| c.map(f64::from));
        let b = project(cropped, p);
        let (a, b) = (screen([a[0], a[1]], full), screen([b[0], b[1]], visible));
        assert!((a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3);
    }
}
