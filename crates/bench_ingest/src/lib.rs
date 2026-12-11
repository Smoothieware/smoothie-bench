#![allow(unsafe_code)]
//! Ingest layer: turns firmware record streams into bench events (plan 02).
pub mod channel;
pub mod contract;
pub mod pipeline;
pub mod rawrec;
pub mod recorder;
mod recording_control;
pub mod return_writer;

// The pure codec lives in `bench_wire`, which the main process may use to read recordings.
pub use bench_wire::{declare, decoder, event, hash, packet, replay, sbrec};

pub use decoder::{DecodeOutput, Decoder};
pub use event::{BenchEvent, BenchEventKind};
