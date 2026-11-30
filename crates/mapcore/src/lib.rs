//! Pure, GPU-free core of the map engine: Earth geometry and the camera.
//!
//! Everything here is `f64` and unit-tested; the renderer only consumes
//! the camera-relative [`camera::CameraView`] this crate produces.

pub mod camera;
pub mod earth;
pub mod graticule;
pub mod projection;
