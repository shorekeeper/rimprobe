//! Orbit camera of the scene and the matrix it looks through.
//!
//! The scene is right handed with z up. The camera circles a target point at
//! an azimuth about the z axis and an elevation above the xy plane, and looks
//! at the target with z as its up direction. A drag stops the elevation short
//! of the poles. A standard view may stand on one: the directions of the
//! picture follow the azimuth there.
//!
//! The picture is a perspective one, or an orthographic one that shows the
//! plane through the target at the size the perspective one does.
//!
//! The matrix maps scene coordinates to Vulkan clip space: x right, y down,
//! depth from nought at the near plane to one at the far plane. It is built
//! in double precision as rows and narrowed when it is handed to the device.

use std::f64::consts::FRAC_PI_2;

/// Rows of a 4 x 4 matrix: `clip[i]` is the dot product of row `i` with the
/// homogeneous point.
pub type Matrix = [[f64; 4]; 4];

/// Vertical field of view in radians.
const FOV: f64 = 0.610_865_238_198;

/// Radians of rotation per logical pixel of pointer travel.
const ORBIT: f64 = 0.008;

/// Largest elevation in radians, just under a right angle.
const ELEVATION_LIMIT: f64 = 1.553;

/// Distance factor of one wheel notch, and the bounds of the distance. The
/// scene box has a half diagonal of the square root of three.
const ZOOM_STEP: f64 = 1.15;
const DISTANCE_RANGE: (f64, f64) = (2.4, 20.0);

/// Farthest the target may be moved from the centre along each axis.
const TARGET_LIMIT: f64 = 2.0;

/// Distance of the near and the far plane of the orthographic projection
/// from the plane through the target. The box with its labels and a moved
/// target stay between them at every azimuth and elevation.
const ORTHO_REACH: f64 = 6.0;

/// View along one axis of the scene.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standard {
    /// From above: x to the right, y up the picture.
    Top,
    /// From the side of negative y: x to the right, z up the picture.
    Front,
    /// From the side of positive x: y to the right, z up the picture.
    Side,
}

#[derive(Debug, Clone, Copy)]
pub struct Camera {
    azimuth: f64,
    elevation: f64,
    distance: f64,
    target: [f64; 3],
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

impl Camera {
    /// View from the front right, a little above the scene box, far enough
    /// to see all of it with room for the labels.
    pub fn new() -> Camera {
        Camera {
            azimuth: (-60.0f64).to_radians(),
            elevation: 25.0f64.to_radians(),
            distance: 6.5,
            target: [0.0; 3],
        }
    }

    /// Unit vectors from the target toward the eye, to the right of the view
    /// and up in the view.
    fn basis(&self) -> ([f64; 3], [f64; 3], [f64; 3]) {
        let (sa, ca) = self.azimuth.sin_cos();
        let (se, ce) = self.elevation.sin_cos();
        ([ce * ca, ce * sa, se], [-sa, ca, 0.0], [-ca * se, -sa * se, ce])
    }

    pub fn eye(&self) -> [f64; 3] {
        let (out, _, _) = self.basis();
        std::array::from_fn(|k| self.target[k] + out[k] * self.distance)
    }

    /// Turns the camera so the scene follows a pointer that travelled by
    /// `dx`, `dy` logical pixels.
    pub fn orbit(&mut self, dx: f64, dy: f64) {
        self.azimuth = (self.azimuth - dx * ORBIT) % std::f64::consts::TAU;
        self.elevation = (self.elevation + dy * ORBIT).clamp(-ELEVATION_LIMIT, ELEVATION_LIMIT);
    }

    /// Moves the target so the point under the pointer follows it. `height`
    /// is the height of the view in the pixels `dx` and `dy` are stated in.
    pub fn pan(&mut self, dx: f64, dy: f64, height: f64) {
        let (_, right, up) = self.basis();
        let per_px = 2.0 * self.distance * (FOV * 0.5).tan() / height.max(1.0);
        for k in 0..3 {
            let moved = self.target[k] + (up[k] * dy - right[k] * dx) * per_px;
            self.target[k] = moved.clamp(-TARGET_LIMIT, TARGET_LIMIT);
        }
    }

    /// Moves the eye toward the target for positive wheel notches.
    pub fn zoom(&mut self, notches: f64) {
        let distance = self.distance / ZOOM_STEP.powf(notches);
        self.distance = distance.clamp(DISTANCE_RANGE.0, DISTANCE_RANGE.1);
    }

    /// Matrix from scene coordinates to clip space for a view of the given
    /// width over height.
    ///
    /// The near plane sits at a tenth of the distance and the far plane a
    /// fixed stretch behind the target, which keeps the whole box inside at
    /// every distance and leaves a sixteen bit depth buffer enough steps.
    pub fn matrix(&self, aspect: f64) -> Matrix {
        let (out, right, up) = self.basis();
        let eye = self.eye();
        let focal = 1.0 / (FOV * 0.5).tan();
        let (near, far) = (self.distance * 0.1, self.distance + 6.0);
        let (a, b) = (far / (near - far), near * far / (near - far));

        // View space: x right, y up, z toward the eye, so depth is -z.
        let xv = [right[0], right[1], right[2], -dot(right, eye)];
        let yv = [up[0], up[1], up[2], -dot(up, eye)];
        let zv = [out[0], out[1], out[2], -dot(out, eye)];
        [
            xv.map(|v| v * focal / aspect.max(1.0e-6)),
            yv.map(|v| -v * focal),
            [a * zv[0], a * zv[1], a * zv[2], a * zv[3] + b],
            zv.map(|v| -v),
        ]
    }

    /// Turns the camera to a standard view. The target returns to the
    /// centre of the scene; the distance stays as it is.
    pub fn look(&mut self, view: Standard) {
        (self.azimuth, self.elevation) = match view {
            Standard::Top => (-FRAC_PI_2, FRAC_PI_2),
            Standard::Front => (-FRAC_PI_2, 0.0),
            Standard::Side => (0.0, 0.0),
        };
        self.target = [0.0; 3];
    }

    /// Matrix of the orthographic projection for a view of the given width
    /// over height. The clip w is one everywhere, and depth runs linearly
    /// from nought, `ORTHO_REACH` before the plane through the target, to
    /// one as far behind it. Half the height of the picture is the distance
    /// times the tangent of half the field of view, so zooming scales the
    /// picture and the plane through the target is as large as in
    /// perspective.
    pub fn orthographic(&self, aspect: f64) -> Matrix {
        let (out, right, up) = self.basis();
        let eye = self.eye();
        let half = self.distance * (FOV * 0.5).tan();
        let near = self.distance - ORTHO_REACH;
        let depth = 1.0 / (2.0 * ORTHO_REACH);

        // View space as in `matrix`: depth along the view is -z.
        let xv = [right[0], right[1], right[2], -dot(right, eye)];
        let yv = [up[0], up[1], up[2], -dot(up, eye)];
        let zv = [out[0], out[1], out[2], -dot(out, eye)];
        [
            xv.map(|v| v / (half * aspect.max(1.0e-6))),
            yv.map(|v| -v / half),
            [-zv[0] * depth, -zv[1] * depth, -zv[2] * depth, (-zv[3] - near) * depth],
            [0.0, 0.0, 0.0, 1.0],
        ]
    }

    /// Ray through a place of the picture, for the projection `projection`
    /// gives with the same arguments. `nx` and `ny` are normalised device
    /// coordinates: -1 at the left and the top edge, 1 at the right and the
    /// bottom one. Returns the origin, the direction and the least
    /// parameter along the ray at which a place is in front of the near
    /// plane. The direction is not of unit length.
    pub fn ray(&self, nx: f64, ny: f64, aspect: f64, orthographic: bool) -> ([f64; 3], [f64; 3], f64) {
        let (out, right, up) = self.basis();
        let tan = (FOV * 0.5).tan();
        if orthographic {
            // Parallel rays that start on the near plane.
            let half = self.distance * tan;
            let (x, y) = (nx * half * aspect, -ny * half);
            let origin =
                std::array::from_fn(|k| self.target[k] + out[k] * ORTHO_REACH + right[k] * x + up[k] * y);
            (origin, out.map(|v| -v), 0.0)
        } else {
            // The direction advances one unit of depth per unit of the
            // parameter, so the parameter of the near plane is its depth.
            let (x, y) = (nx * tan * aspect, -ny * tan);
            let direction = std::array::from_fn(|k| right[k] * x + up[k] * y - out[k]);
            (self.eye(), direction, self.distance * 0.1)
        }
    }

    /// Matrix of the chosen projection; see `matrix` and `orthographic`.
    pub fn projection(&self, aspect: f64, orthographic: bool) -> Matrix {
        if orthographic { self.orthographic(aspect) } else { self.matrix(aspect) }
    }
}

/// Clip space position of a scene point.
pub fn transform(m: &Matrix, p: [f64; 3]) -> [f64; 4] {
    std::array::from_fn(|row| m[row][0] * p[0] + m[row][1] * p[1] + m[row][2] * p[2] + m[row][3])
}

/// The matrix as sixteen floats in column major order, the layout of the
/// push constant block.
pub fn column_major(m: &Matrix) -> [f32; 16] {
    std::array::from_fn(|k| m[k % 4][k / 4] as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_target_projects_to_the_centre() {
        let camera = Camera::new();
        let m = camera.matrix(1.5);
        let centre = transform(&m, [0.0; 3]);
        assert!(centre[0].abs() < 1.0e-12 && centre[1].abs() < 1.0e-12);
        assert!((centre[3] - camera.distance).abs() < 1.0e-9);
        let depth = centre[2] / centre[3];
        assert!(depth > 0.0 && depth < 1.0);
        // Scene up is toward the top of the picture, which is negative y.
        let above = transform(&m, [0.0, 0.0, 1.0]);
        assert!(above[1] / above[3] < 0.0);
    }

    #[test]
    fn the_planes_map_to_the_ends_of_the_depth_range() {
        let camera = Camera { azimuth: -std::f64::consts::FRAC_PI_2, elevation: 0.0, distance: 5.0, target: [0.0; 3] };
        let m = camera.matrix(1.0);
        // The eye stands at y = -5 and looks along +y.
        let near = transform(&m, [0.0, -4.5, 0.0]);
        let far = transform(&m, [0.0, 6.0, 0.0]);
        assert!((near[2] / near[3]).abs() < 1.0e-12);
        assert!((far[2] / far[3] - 1.0).abs() < 1.0e-12);
        let right = transform(&m, [1.0, 0.0, 0.0]);
        assert!(right[0] / right[3] > 0.0);
    }

    #[test]
    fn matrices_are_laid_out_by_columns() {
        let mut m = [[0.0; 4]; 4];
        m[0][3] = 7.0;
        m[2][1] = 5.0;
        let floats = column_major(&m);
        assert_eq!(floats[12], 7.0);
        assert_eq!(floats[6], 5.0);
    }

    #[test]
    fn orthographic_views_keep_sizes_and_standard_views_look_along_axes() {
        let mut camera = Camera::new();
        camera.look(Standard::Top);
        let m = camera.orthographic(1.0);
        // Two points above each other fall on one place; the upper is nearer.
        let (low, high) = (transform(&m, [1.0, 0.0, -1.0]), transform(&m, [1.0, 0.0, 1.0]));
        assert!(low[3] == 1.0 && low[0] > 0.0 && (low[0] - high[0]).abs() < 1.0e-12, "{:?}", (low, high));
        assert!(0.0 < high[2] && high[2] < low[2] && low[2] < 1.0);
        // The y axis of the scene points up the picture, which is negative y.
        let ahead = transform(&m, [0.0, 1.0, 0.0]);
        assert!(ahead[1] < 0.0 && ahead[0].abs() < 1.0e-12, "{:?}", ahead);
        let centre = transform(&camera.projection(1.0, true), [0.0; 3]);
        assert!((centre[2] - 0.5).abs() < 1.0e-12 && centre[0].abs() < 1.0e-12);

        // From the front z points up and x to the right.
        camera.look(Standard::Front);
        let m = camera.projection(1.0, true);
        assert!(transform(&m, [0.0, 0.0, 1.0])[1] < 0.0 && transform(&m, [1.0, 0.0, 0.0])[0] > 0.0);
    }

    #[test]
    fn rays_pass_through_the_places_they_are_cast_at() {
        let mut camera = Camera::new();
        camera.pan(40.0, -25.0, 600.0);
        let p = [0.4, -0.7, 0.3];
        for orthographic in [false, true] {
            let c = transform(&camera.projection(1.5, orthographic), p);
            let (origin, direction, least) = camera.ray(c[0] / c[3], c[1] / c[3], 1.5, orthographic);
            let to: [f64; 3] = std::array::from_fn(|k| p[k] - origin[k]);
            let t = dot(to, direction) / dot(direction, direction);
            assert!(t > least, "{} {}", t, least);
            for k in 0..3 {
                assert!((origin[k] + direction[k] * t - p[k]).abs() < 1.0e-9, "{:?}", (origin, direction, t));
            }
        }
    }

    #[test]
    fn navigation_stays_inside_its_bounds() {
        let mut camera = Camera::new();
        camera.orbit(0.0, 1.0e6);
        assert!(camera.elevation <= ELEVATION_LIMIT);
        camera.zoom(100.0);
        assert_eq!(camera.distance, DISTANCE_RANGE.0);
        camera.pan(1.0e9, 0.0, 100.0);
        assert!(camera.target.iter().all(|v| v.abs() <= TARGET_LIMIT));
    }
}