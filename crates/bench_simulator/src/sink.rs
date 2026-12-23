//! Writes from the simulator loop to the boards' record channels (plan 03 step 3.11): input overrides, grants
//! and hello requests, queued per board and flushed in order.
use bench_ingest::{event::EventPosition, pipeline::Pipeline, return_writer::ReturnWriter};
use bench_types::PinIndex;

/// One write to a board's record channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum ReturnOp {
    /// Drive an input.
    SetInput {
        /// Pin.
        pin: PinIndex,
        /// Electrical level.
        level: bool,
        /// Effective simulation time of the model output.
        at_us: u64,
        /// Decoder event consumed when the model generated the answer.
        source_event: Option<EventPosition>,
    },
    /// Drive an endstop after consuming the held report for its target ceiling.
    SetHeldInput {
        /// Pin.
        pin: PinIndex,
        /// Electrical level.
        level: bool,
        /// Effective switch time in microseconds.
        at_us: u64,
        /// Motion event consumed when the model generated this edge.
        source_event: Option<EventPosition>,
        /// Held report consumed before the writer could release it.
        held_event: Option<EventPosition>,
    },
    /// Return the electrical level to the firmware.
    ReleaseInput {
        /// Pin.
        pin: PinIndex,
        /// Effective simulated time of the release.
        at_us: u64,
        /// Decoder event consumed when the release was requested.
        source_event: Option<EventPosition>,
    },
    /// Release an armed probe command once the board has reached its prior ceiling.
    ProbeReady {
        /// Probe pin.
        pin: PinIndex,
        /// Firmware probe cycle identifier.
        token: u32,
    },
    /// Grant simulated time up to this limit, µs.
    Grant(u64),
    /// Ask the firmware for a new `Hello` (and its declarations).
    RequestHello,
    /// Index pin, quadrature count and complete turns.
    Encoder(u8, u32, u32),
}

/// Where queued writes go.
pub trait ReturnSink {
    /// Writes `ops` to the board in `slot`, in order.
    fn write(&mut self, slot: u8, ops: &[ReturnOp]);

    /// Writes for a specific firmware generation if the sink can validate the destination.
    fn write_generation(&mut self, slot: u8, _generation: u32, ops: &[ReturnOp]) {
        self.write(slot, ops);
    }

    /// Whether writes to the board in `slot` can no longer arrive.
    fn is_closed(&self, _slot: u8) -> bool {
        false
    }
}

/// The live sink: the pipeline's return writers (each call flushes; the writer sends inputs before the grant).
pub struct PipelineSink<'a>(pub &'a Pipeline);

impl ReturnSink for PipelineSink<'_> {
    fn write(&mut self, slot: u8, ops: &[ReturnOp]) {
        self.0.with_return(slot, |writer| write_ops(writer, ops));
    }

    fn write_generation(&mut self, slot: u8, generation: u32, ops: &[ReturnOp]) {
        self.0.with_generation_return(slot, generation, |writer| write_ops(writer, ops));
    }

    fn is_closed(&self, slot: u8) -> bool {
        self.0.return_closed(slot)
    }
}

fn write_ops(writer: &mut ReturnWriter, ops: &[ReturnOp]) {
    for op in ops {
        match *op {
            ReturnOp::SetInput { pin, level, at_us, source_event } => {
                writer.set_positioned_input(pin, level, at_us, source_event);
            }
            ReturnOp::SetHeldInput { pin, level, at_us, source_event, held_event } => {
                writer.set_held_input(pin, level, at_us, source_event, held_event);
            }
            ReturnOp::ReleaseInput { pin, at_us, source_event } => {
                writer.release_positioned_input(pin, at_us, source_event);
            }
            ReturnOp::ProbeReady { pin, token } => writer.probe_ready(pin, token),
            ReturnOp::Encoder(pin, count, turn) => writer.encoder(pin, count, turn),
            ReturnOp::Grant(limit) => writer.grant(limit),
            ReturnOp::RequestHello => writer.request_hello(),
        }
    }
}
