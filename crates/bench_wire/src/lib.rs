//! Record codec shared with the firmware (`firmware/host/bench_wire.h`): records between one firmware
//! process and the bench, one `SOCK_SEQPACKET` packet per batch. No framing, checksum or resend layer exists.
#![allow(clippy::module_name_repetitions)]

pub mod body;
pub mod bytes;
pub mod channel;
pub mod declare;
pub mod decoder;
pub mod event;
pub mod hash;
pub mod ipc;
pub mod memfd;
pub mod moves;
pub mod packet;
pub mod record;
pub mod replay;
pub mod request;
pub mod sbrec;
pub mod state;

pub use record::{
    parse_records, put_record, record_kind, Record, HOMING_READY_INDEX, RECORD_HEADER_SIZE, ROUTE_BENCH,
    ROUTE_LOG,
};

/// Record-channel format version announced in `HELLO` (format 1 bodies are still decoded).
pub const FORMAT_VERSION: u16 = 2;
