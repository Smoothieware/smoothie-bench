//! Shared tile surfaces between the simulator and main (spec 04 4.23): the `SBTL` tile record codec, the
//! heightfield and mesh extraction, and the memfd tile store (writer in the simulator, reader in main).
pub mod contour;
pub mod dose_record;
pub mod layout;
pub mod map;
pub mod record;
pub mod store_reader;
#[cfg(feature = "engine")]
pub mod store_writer;
pub mod surface;
pub mod turning;
