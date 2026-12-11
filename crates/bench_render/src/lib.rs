//! Camera coordinates, scene extraction, image encoding and headless rendering.
pub mod camera;
pub mod encode;
pub mod optics;
pub mod scene;
pub mod tiles;

#[cfg(feature = "gpu")]
pub mod gpu;
