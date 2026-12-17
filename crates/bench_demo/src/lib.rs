//! The `/demo` volume of every emulated board (plan 13 addendum): ready-made G-code for every shop stock, tool
//! diameter, start position and operation, generated on first use and cached on disk.
//!
//! Layout seen by the firmware: `/demo/gcode/<tool-diameter>/<start>/<operation>/<stock>.nc`.
//! The tree is pure data ([`layout`]); the files are made by [`ops`] and stored by [`cache`]; [`service`] answers the
//! firmware's "make this path exist" requests. All demo G-code is synthetic: a demonstration of the bench, not a
//! verified cutting recipe.
#![allow(clippy::many_single_char_names)] // geometry code: x, y, z, a, b, t are the natural names
pub mod cache;
pub mod gcode;
pub mod layout;
pub mod ops;
pub mod params;
pub mod region;
pub mod service;
pub mod stocks;

/// Bumped whenever a generator changes its output, so caches of older versions are discarded on open.
pub const GENERATOR_VERSION: u32 = 1;
