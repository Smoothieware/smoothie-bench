//! Part of `ipc`, split out to keep each file readable.
#![allow(clippy::wildcard_imports)] // A child of one logical module: it shares the parent's names.

use super::*;

/// Main to renderer. Kinds: Configure 1, TileStore 2, Render 3, Shutdown 9.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MainToRenderer {
    /// Renderer settings.
    Configure {
        /// Backend choice.
        settings_json: String,
    },
    /// Workpiece descriptors for the following request.
    TileStore(TileStoreAnnounce),
    /// Render request; the data is read from the attached sealed descriptor.
    Render,
    /// Orderly exit.
    Shutdown {
        /// Time the renderer has before it is killed.
        deadline_ms: u32,
    },
}

/// Renderer to main. Kinds: Hello 1, RenderReply 2, Exiting 10.
#[derive(Debug, Clone, PartialEq)]
pub enum RendererToMain {
    /// Handshake.
    Hello(RendererHello),
    /// Render outputs (one attached descriptor) or an error (no descriptor).
    RenderReply(Result<Box<RenderOutput>, String>),
    /// Sent before a clean exit.
    Exiting {
        /// Reason text.
        reason: String,
    },
}

impl Message for MainToSim {
    fn kind(&self) -> u16 {
        match self {
            Self::Configure(_) => 1,
            Self::AttachBoard { .. } => 2,
            Self::DetachBoard { .. } => 3,
            Self::Command(_) => 4,
            Self::Query(_) => 5,
            Self::CancelInspection { .. } => 7,
            Self::Quiesce => 6,
            Self::Shutdown { .. } => 9,
        }
    }
    fn body(&self) -> Result<Vec<u8>, IpcError> {
        match self {
            Self::Configure(c) => to_body(c),
            Self::AttachBoard { board_id, board_generation, boot_errors } => {
                to_body(&(board_id, board_generation, boot_errors))
            }
            Self::DetachBoard { board_id } => to_body(board_id),
            Self::Command(command) => to_body(command),
            Self::Query(query) => to_body(query),
            Self::CancelInspection { request_id } => to_body(request_id),
            Self::Quiesce => to_body(&()),
            Self::Shutdown { deadline_ms } => to_body(deadline_ms),
        }
    }
    fn from_parts(kind: u16, body: &[u8]) -> Result<Self, IpcError> {
        Ok(match kind {
            1 => Self::Configure(from_body(body)?),
            2 => {
                let (board_id, board_generation, boot_errors): (String, u32, Vec<String>) = from_body(body)?;
                Self::AttachBoard { board_id, board_generation, boot_errors }
            }
            3 => Self::DetachBoard { board_id: from_body(body)? },
            4 => Self::Command(from_body(body)?),
            5 => Self::Query(from_body(body)?),
            6 => {
                from_body::<()>(body)?;
                Self::Quiesce
            }
            7 => Self::CancelInspection { request_id: from_body(body)? },
            9 => Self::Shutdown { deadline_ms: from_body(body)? },
            other => return Err(IpcError::UnknownKind(other)),
        })
    }
}

impl Message for SimToMain {
    fn kind(&self) -> u16 {
        match self {
            Self::Hello(_) => 1,
            Self::TileStore(_) => 2,
            Self::Snapshot(_) => 4,
            Self::JournalBatch(_) => 5,
            Self::BoardTime(_) => 6,
            Self::CommandReply(_) => 7,
            Self::QueryReply(_) => 8,
            Self::Log(_) => 9,
            Self::Exiting { .. } => 10,
            Self::Metrics(_) => 11,
        }
    }
    fn body(&self) -> Result<Vec<u8>, IpcError> {
        match self {
            Self::Hello(h) => to_body(h),
            Self::Snapshot(snapshot) => to_body(snapshot),
            Self::TileStore(store) => to_body(store),
            Self::JournalBatch(batch) => to_body(batch),
            Self::BoardTime(t) => to_body(t),
            Self::Metrics(metrics) => to_body(metrics),
            Self::CommandReply(reply) => to_body(reply),
            Self::QueryReply(reply) => to_body(reply),
            Self::Log(json) => to_body(json),
            Self::Exiting { reason } => to_body(reason),
        }
    }
    fn from_parts(kind: u16, body: &[u8]) -> Result<Self, IpcError> {
        Ok(match kind {
            1 => Self::Hello(from_body(body)?),
            2 => Self::TileStore(from_body(body)?),
            4 => Self::Snapshot(Box::new(from_body(body)?)),
            5 => Self::JournalBatch(from_body(body)?),
            6 => Self::BoardTime(from_body(body)?),
            7 => Self::CommandReply(from_body(body)?),
            8 => Self::QueryReply(from_body(body)?),
            9 => Self::Log(from_body(body)?),
            10 => Self::Exiting { reason: from_body(body)? },
            11 => Self::Metrics(from_body(body)?),
            other => return Err(IpcError::UnknownKind(other)),
        })
    }
}

impl Message for MainToRenderer {
    fn kind(&self) -> u16 {
        match self {
            Self::Configure { .. } => 1,
            Self::TileStore(_) => 2,
            Self::Render => 3,
            Self::Shutdown { .. } => 9,
        }
    }
    fn body(&self) -> Result<Vec<u8>, IpcError> {
        match self {
            Self::Configure { settings_json } => to_body(settings_json),
            Self::TileStore(store) => to_body(store),
            Self::Render => to_body(&()),
            Self::Shutdown { deadline_ms } => to_body(deadline_ms),
        }
    }
    fn from_parts(kind: u16, body: &[u8]) -> Result<Self, IpcError> {
        Ok(match kind {
            1 => Self::Configure { settings_json: from_body(body)? },
            2 => Self::TileStore(from_body(body)?),
            3 => {
                from_body::<()>(body)?;
                Self::Render
            }
            9 => Self::Shutdown { deadline_ms: from_body(body)? },
            other => return Err(IpcError::UnknownKind(other)),
        })
    }
}

impl Message for RendererToMain {
    fn kind(&self) -> u16 {
        match self {
            Self::Hello(_) => 1,
            Self::RenderReply(_) => 2,
            Self::Exiting { .. } => 10,
        }
    }
    fn body(&self) -> Result<Vec<u8>, IpcError> {
        match self {
            Self::Hello(h) => to_body(h),
            Self::RenderReply(reply) => to_body(reply),
            Self::Exiting { reason } => to_body(reason),
        }
    }
    fn from_parts(kind: u16, body: &[u8]) -> Result<Self, IpcError> {
        Ok(match kind {
            1 => Self::Hello(from_body(body)?),
            2 => Self::RenderReply(from_body(body)?),
            10 => Self::Exiting { reason: from_body(body)? },
            other => return Err(IpcError::UnknownKind(other)),
        })
    }
}
